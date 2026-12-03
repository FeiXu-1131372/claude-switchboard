//! Loopback HTTP surface Claude Code talks to.
//!
//! Requests are authenticated by the per-provider client key, rewritten to
//! the upstream model id, forwarded with a freshly minted GitLab token, and
//! the response `model` is rewritten back to the namespaced one. Nothing on
//! the request path touches SQLite.

use super::auth::{BridgeRoute, TokenCache};
use super::forward::{self, SseRewriter};
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures::{Stream, StreamExt};
use serde_json::json;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

/// The largest request or buffered response the bridge will hold in memory.
pub const MAX_BODY: usize = 32 * 1024 * 1024;

const ANTHROPIC_VERSION: &str = "2023-06-01";

#[derive(Clone)]
pub struct ServerState {
    pub routes: Arc<parking_lot::RwLock<HashMap<Arc<str>, Arc<BridgeRoute>>>>,
    pub tokens: Arc<TokenCache>,
    pub http: reqwest::Client,
    pub port: u16,
    pub active: Arc<AtomicUsize>,
}

pub fn router(state: ServerState) -> Router {
    Router::new()
        .route(
            "/v1/messages",
            post(messages)
                .head(method_not_allowed)
                .options(method_not_allowed),
        )
        .route("/v1/messages/count_tokens", post(count_tokens))
        .route("/healthz", get(healthz))
        .fallback(fallback)
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state)
}

async fn guard(State(state): State<ServerState>, request: Request<Body>, next: Next) -> Response {
    if request.headers().contains_key(header::ORIGIN) {
        return error(
            StatusCode::FORBIDDEN,
            "permission_error",
            "Browser origins are not allowed.",
        );
    }
    let loopback = format!("127.0.0.1:{}", state.port);
    let localhost = format!("localhost:{}", state.port);
    let host_ok = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|host| {
            host.eq_ignore_ascii_case(&loopback) || host.eq_ignore_ascii_case(&localhost)
        });
    if !host_ok {
        return error(
            StatusCode::FORBIDDEN,
            "permission_error",
            "Invalid Host header.",
        );
    }
    next.run(request).await
}

async fn healthz() -> Response {
    Json(json!({ "status": "ok" })).into_response()
}

async fn fallback() -> Response {
    error(
        StatusCode::NOT_FOUND,
        "not_found_error",
        "Not found.",
    )
}

async fn method_not_allowed() -> Response {
    let mut response = error(
        StatusCode::METHOD_NOT_ALLOWED,
        "invalid_request_error",
        "Method not allowed.",
    );
    if let Ok(value) = HeaderValue::from_str("POST") {
        response.headers_mut().insert(header::ALLOW, value);
    }
    response
}

async fn count_tokens() -> Response {
    error(
        StatusCode::NOT_FOUND,
        "not_found_error",
        "The GitLab gateway does not implement /v1/messages/count_tokens.",
    )
}

fn lookup(state: &ServerState, key: &str) -> Option<Arc<BridgeRoute>> {
    state.routes.read().get(key).cloned()
}

fn authorize(state: &ServerState, headers: &HeaderMap) -> Option<Arc<BridgeRoute>> {
    // The scheme is case-insensitive (RFC 9110) and a valid `x-api-key` must
    // still work when an unrelated Authorization header is present.
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            let (scheme, rest) = value.split_once(' ')?;
            scheme
                .eq_ignore_ascii_case("bearer")
                .then_some(rest.trim())
                .filter(|key| !key.is_empty())
        });
    let api_key = headers
        .get("x-api-key")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty());
    bearer
        .and_then(|key| lookup(state, key))
        .or_else(|| api_key.and_then(|key| lookup(state, key)))
}

async fn messages(
    State(state): State<ServerState>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let Some(route) = authorize(&state, &headers) else {
        return error(
            StatusCode::UNAUTHORIZED,
            "authentication_error",
            "Invalid API key.",
        );
    };

    let bytes = match axum::body::to_bytes(body, MAX_BODY).await {
        Ok(bytes) => bytes,
        Err(err) => {
            let too_large = err.to_string().to_ascii_lowercase().contains("length limit");
            return if too_large {
                error(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "invalid_request_error",
                    "Request body is too large.",
                )
            } else {
                error(
                    StatusCode::BAD_REQUEST,
                    "invalid_request_error",
                    "Could not read the request body.",
                )
            };
        }
    };

    let rewritten = match forward::rewrite_request_body(&bytes) {
        Ok(rewritten) => rewritten,
        Err(err) => {
            return error(
                StatusCode::BAD_REQUEST,
                "invalid_request_error",
                err.to_string(),
            );
        }
    };
    if !rewritten.mapped {
        tracing::warn!(
            provider = %route.provider_id,
            requested = %rewritten.requested,
            upstream = rewritten.upstream,
            "GitLab bridge mapped an unknown requested model"
        );
    }

    let token = match state.tokens.token_for(&route, &state.http).await {
        Ok(token) => token,
        Err(err) => {
            tracing::warn!(provider = %route.provider_id, error = %err, "GitLab token mint failed");
            let message = format!("{err:#}");
            return error(StatusCode::BAD_GATEWAY, "api_error", message);
        }
    };

    let guard = ActiveGuard::new(state.active.clone());
    let started = Instant::now();
    let url = format!(
        "{}/v1/messages",
        route.gateway_url.trim_end_matches('/')
    );

    let mut upstream_headers =
        build_upstream_headers(&headers, &token.headers, &token.token);
    let mut response = match state
        .http
        .post(&url)
        .headers(upstream_headers.clone())
        .body(rewritten.body.clone())
        .send()
        .await
    {
        Ok(response) => response,
        Err(err) => {
            tracing::warn!(provider = %route.provider_id, error = %err, "GitLab gateway request failed");
            return error(
                StatusCode::BAD_GATEWAY,
                "api_error",
                format!("Switchboard could not reach the GitLab AI Gateway: {err}"),
            );
        }
    };

    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        state.tokens.invalidate(&route.provider_id, &token);
        match state.tokens.token_for(&route, &state.http).await {
            Ok(token) => {
                upstream_headers =
                    build_upstream_headers(&headers, &token.headers, &token.token);
                response = match state
                    .http
                    .post(&url)
                    .headers(upstream_headers)
                    .body(rewritten.body.clone())
                    .send()
                    .await
                {
                    Ok(response) => response,
                    Err(err) => {
                        return error(
                            StatusCode::BAD_GATEWAY,
                            "api_error",
                            format!("Switchboard could not reach the GitLab AI Gateway: {err}"),
                        );
                    }
                };
            }
            Err(err) => {
                return error(StatusCode::BAD_GATEWAY, "api_error", format!("{err:#}"));
            }
        }
    }

    let status = StatusCode::from_u16(response.status().as_u16())
        .unwrap_or(StatusCode::BAD_GATEWAY);
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let encoded = response.headers().contains_key(header::CONTENT_ENCODING);
    let streamed = content_type.starts_with("text/event-stream");
    let log_result = |bytes: usize| {
        tracing::info!(
            provider = %route.provider_id,
            requested = %rewritten.requested,
            upstream = rewritten.upstream,
            status = status.as_u16(),
            streamed,
            bytes,
            ms = started.elapsed().as_millis(),
            "GitLab bridge relayed"
        );
    };

    let mut out_headers = HeaderMap::new();
    for (name, value) in response.headers().iter() {
        let lower = name.as_str().to_ascii_lowercase();
        if forward::is_hop_by_hop(&lower)
            || lower == "content-length"
            || lower == "connection"
        {
            continue;
        }
        out_headers.append(name.clone(), value.clone());
    }

    if status.is_success() && streamed && !encoded {
        let rewriter = SseRewriter::new();
        let body_stream = rewrite_sse(response, rewriter, guard);
        log_result(0);
        let mut response = Response::new(Body::from_stream(body_stream));
        *response.status_mut() = status;
        *response.headers_mut() = out_headers;
        return response;
    }

    if status.is_success() && content_type.starts_with("application/json") && !encoded {
        match read_capped(response).await {
            Ok(bytes) => {
                log_result(bytes.len());
                let body = forward::rewrite_json_body(&bytes).unwrap_or_else(|| bytes.to_vec());
                let mut response = Response::new(Body::from(body));
                *response.status_mut() = status;
                *response.headers_mut() = out_headers;
                return response;
            }
            Err(err) => {
                return error(StatusCode::BAD_GATEWAY, "api_error", err);
            }
        }
    }

    log_result(0);
    let body_stream = relay(response, guard);
    let mut response = Response::new(Body::from_stream(body_stream));
    *response.status_mut() = status;
    *response.headers_mut() = out_headers;
    response
}

fn build_upstream_headers(
    client: &HeaderMap,
    token_headers: &std::collections::BTreeMap<String, String>,
    token: &super::secret::Secret,
) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in client.iter() {
        let lower = name.as_str().to_ascii_lowercase();
        if forward::is_hop_by_hop(&lower)
            || lower.starts_with("x-gitlab-")
            || matches!(lower.as_str(), "host" | "content-length" | "accept-encoding" | "authorization" | "x-api-key")
        {
            continue;
        }
        headers.append(name.clone(), value.clone());
    }
    if let Ok(value) = HeaderValue::from_str(&format!("Bearer {}", token.expose())) {
        headers.insert(header::AUTHORIZATION, value);
    }
    if !headers.contains_key("anthropic-version") {
        if let Ok(value) = HeaderValue::from_str(ANTHROPIC_VERSION) {
            headers.insert("anthropic-version", value);
        }
    }
    if let Ok(value) = HeaderValue::from_str("identity") {
        headers.insert(header::ACCEPT_ENCODING, value);
    }
    if let Ok(value) = HeaderValue::from_str(super::USER_AGENT) {
        headers.insert(header::USER_AGENT, value);
    }
    if !headers.contains_key(header::CONTENT_TYPE) {
        if let Ok(value) = HeaderValue::from_str("application/json") {
            headers.insert(header::CONTENT_TYPE, value);
        }
    }
    for (name, value) in token_headers {
        let Ok(name) = HeaderName::from_bytes(name.as_bytes()) else {
            continue;
        };
        let Ok(value) = HeaderValue::from_str(value) else {
            continue;
        };
        headers.insert(name, value);
    }
    headers
}

async fn read_capped(mut response: reqwest::Response) -> Result<Bytes, String> {
    let mut out: Vec<u8> = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        if out.len() + chunk.len() > MAX_BODY {
            return Err("The upstream response is too large.".to_string());
        }
        out.extend_from_slice(&chunk);
    }
    Ok(Bytes::from(out))
}

fn rewrite_sse(
    response: reqwest::Response,
    rewriter: SseRewriter,
    guard: ActiveGuard,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    let inner = response.bytes_stream();
    let rewriter = Arc::new(parking_lot::Mutex::new(rewriter));
    let finished = Arc::new(std::sync::atomic::AtomicBool::new(false));
    futures::stream::unfold(
        (Box::pin(inner), rewriter, finished, guard),
        |(mut inner, rewriter, finished, guard)| async move {
            if finished.load(Ordering::Relaxed) {
                return None;
            }
            match inner.next().await {
                Some(Ok(chunk)) => {
                    let out = rewriter.lock().push(&chunk);
                    Some((Ok(out), (inner, rewriter, finished, guard)))
                }
                Some(Err(err)) => {
                    finished.store(true, Ordering::Relaxed);
                    Some((
                        Err(std::io::Error::other(err)),
                        (inner, rewriter, finished, guard),
                    ))
                }
                None => {
                    finished.store(true, Ordering::Relaxed);
                    let out = rewriter.lock().finish();
                    Some((Ok(out), (inner, rewriter, finished, guard)))
                }
            }
        },
    )
}

fn relay(
    response: reqwest::Response,
    guard: ActiveGuard,
) -> impl Stream<Item = Result<Bytes, reqwest::Error>> + Send {
    futures::stream::unfold(
        (Box::pin(response.bytes_stream()), guard),
        |(mut inner, guard)| async move {
            inner.next().await.map(|item| (item, (inner, guard)))
        },
    )
}

struct ActiveGuard {
    active: Arc<AtomicUsize>,
}

impl ActiveGuard {
    fn new(active: Arc<AtomicUsize>) -> Self {
        active.fetch_add(1, Ordering::Relaxed);
        Self { active }
    }
}

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.active.fetch_sub(1, Ordering::Relaxed);
    }
}

fn error(status: StatusCode, kind: &str, message: impl Into<String>) -> Response {
    (
        status,
        Json(json!({
            "type": "error",
            "error": { "type": kind, "message": message.into() }
        })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::gitlab_bridge::secret::Secret;
    use axum::http::Request;
    use tower::ServiceExt;

    fn state() -> ServerState {
        let mut routes = HashMap::new();
        routes.insert(
            Arc::from("sb-gl-test"),
            Arc::new(BridgeRoute {
                provider_id: "p1".into(),
                gitlab_url: "http://127.0.0.1:1".into(),
                gateway_url: "http://127.0.0.1:1".into(),
                pat: Some(Secret::new("pat")),
            }),
        );
        ServerState {
            routes: Arc::new(parking_lot::RwLock::new(routes)),
            tokens: Arc::new(TokenCache::default()),
            http: reqwest::Client::new(),
            port: 12345,
            active: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn request(uri: &str, host: &str) -> Request<Body> {
        Request::builder()
            .uri(uri)
            .header("host", host)
            .body(Body::empty())
            .unwrap()
    }

    #[tokio::test]
    async fn a_foreign_host_is_refused() {
        let response = router(state())
            .oneshot(request("/healthz", "evil.example"))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn an_origin_header_is_refused() {
        let request = Request::builder()
            .uri("/healthz")
            .header("host", "127.0.0.1:12345")
            .header("origin", "https://evil.example")
            .body(Body::empty())
            .unwrap();
        let response = router(state()).oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn healthz_answers_without_a_key() {
        let response = router(state())
            .oneshot(request("/healthz", "127.0.0.1:12345"))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn messages_requires_a_known_client_key() {
        let request = Request::builder()
            .method("POST")
            .uri("/v1/messages")
            .header("host", "127.0.0.1:12345")
            .header("authorization", "Bearer nope")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"model":"gitlab-opus-5"}"#))
            .unwrap();
        let response = router(state()).oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn count_tokens_is_an_anthropic_shaped_404() {
        let request = Request::builder()
            .method("POST")
            .uri("/v1/messages/count_tokens")
            .header("host", "127.0.0.1:12345")
            .body(Body::empty())
            .unwrap();
        let response = router(state()).oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let body = axum::body::to_bytes(response.into_body(), 1024).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["type"], "error");
        assert_eq!(json["error"]["type"], "not_found_error");
    }

    fn state_for(server: &mockito::ServerGuard) -> ServerState {
        let mut routes = HashMap::new();
        routes.insert(
            Arc::from("sb-gl-test"),
            Arc::new(BridgeRoute {
                provider_id: "p1".into(),
                gitlab_url: server.url(),
                gateway_url: format!("{}/anthropic", server.url()),
                pat: Some(Secret::new("pat")),
            }),
        );
        ServerState {
            routes: Arc::new(parking_lot::RwLock::new(routes)),
            tokens: Arc::new(TokenCache::default()),
            http: reqwest::Client::new(),
            port: 12345,
            active: Arc::new(AtomicUsize::new(0)),
        }
    }

    async fn mint_mock(server: &mut mockito::ServerGuard) -> mockito::Mock {
        server
            .mock("POST", "/api/v4/ai/third_party_agents/direct_access")
            .with_status(201)
            .with_header("content-type", "application/json")
            .with_body(
                r#"{"token":"oidc-1","headers":{"x-gitlab-realm":"saas"},"expires_at":9999999999}"#,
            )
            .create_async()
            .await
    }

    fn messages_request() -> Request<Body> {
        Request::builder()
            .method("POST")
            .uri("/v1/messages")
            .header("host", "127.0.0.1:12345")
            .header("authorization", "Bearer sb-gl-test")
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"model":"gitlab-sonnet-5-5","max_tokens":8,"messages":[{"role":"user","content":"hi"}]}"#,
            ))
            .unwrap()
    }

    #[tokio::test]
    async fn a_json_response_is_forwarded_and_its_model_namespaced() {
        let mut server = mockito::Server::new_async().await;
        let mint = mint_mock(&mut server).await;
        let messages = server
            .mock("POST", "/anthropic/v1/messages")
            .match_header("authorization", "Bearer oidc-1")
            .match_header("x-gitlab-realm", "saas")
            .match_body(mockito::Matcher::Regex(
                r#""model":"claude-sonnet-5-5""#.to_string(),
            ))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(r#"{"id":"m","model":"claude-sonnet-5-5","content":[]}"#)
            .expect(1)
            .create_async()
            .await;

        let response = router(state_for(&server))
            .oneshot(messages_request())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), MAX_BODY).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["model"], "gitlab-sonnet-5-5");
        mint.assert_async().await;
        messages.assert_async().await;
    }

    #[tokio::test]
    async fn a_streaming_response_is_rewritten_without_touching_other_events() {
        let mut server = mockito::Server::new_async().await;
        let _mint = mint_mock(&mut server).await;
        let _messages = server
            .mock("POST", "/anthropic/v1/messages")
            .with_status(200)
            .with_header("content-type", "text/event-stream")
            .with_body(concat!(
                "event: message_start\n",
                "data: {\"type\":\"message_start\",\"message\":{\"model\":\"claude-opus-4-7\"}}\n\n",
                "event: ping\ndata: {\"type\":\"ping\"}\n\n",
            ))
            .create_async()
            .await;

        let response = router(state_for(&server))
            .oneshot(messages_request())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), MAX_BODY).await.unwrap();
        let text = String::from_utf8(body.to_vec()).unwrap();
        assert!(text.contains("\"model\":\"gitlab-opus-4-7\""));
        assert!(text.contains("event: ping\ndata: {\"type\":\"ping\"}\n\n"));
    }

    #[tokio::test]
    async fn a_401_from_the_gateway_mints_again_and_retries_once() {
        let mut server = mockito::Server::new_async().await;
        let mint = server
            .mock("POST", "/api/v4/ai/third_party_agents/direct_access")
            .with_status(201)
            .with_header("content-type", "application/json")
            .with_body(r#"{"token":"oidc-1","expires_at":9999999999}"#)
            .expect(2)
            .create_async()
            .await;
        let unauthorized = server
            .mock("POST", "/anthropic/v1/messages")
            .with_status(401)
            .with_header("content-type", "application/json")
            .with_body(r#"{"error":{"message":"expired"}}"#)
            .create_async()
            .await;
        let ok = server
            .mock("POST", "/anthropic/v1/messages")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(r#"{"model":"claude-sonnet-5-5"}"#)
            .create_async()
            .await;

        let response = router(state_for(&server))
            .oneshot(messages_request())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        mint.assert_async().await;
        unauthorized.assert_async().await;
        ok.assert_async().await;
    }

    #[tokio::test]
    async fn options_and_head_are_405() {
        for method in ["OPTIONS", "HEAD"] {
            let request = Request::builder()
                .method(method)
                .uri("/v1/messages")
                .header("host", "127.0.0.1:12345")
                .body(Body::empty())
                .unwrap();
            let response = router(state()).oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED, "{method}");
            assert_eq!(response.headers().get("allow").unwrap(), "POST");
        }
    }
}
