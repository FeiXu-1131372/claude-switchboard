//! Request mapping and response rewriting for the bridge.
//!
//! The gateway always answers with the real Anthropic id, so every response
//! `model` is rewritten to its `gitlab-` form — JSON and SSE alike. SSE is
//! handled byte-for-byte so arbitrary chunk boundaries cannot corrupt a
//! stream, and only a `message_start` data line is ever decoded.

use crate::providers::models;
use anyhow::{anyhow, Result};
use axum::body::Bytes;
use serde_json::value::RawValue;
use std::collections::HashMap;

pub struct RewrittenRequest {
    pub body: Bytes,
    pub requested: String,
    pub upstream: &'static str,
    /// False when the requested id was not in the catalogue and a family
    /// fallback was used.
    pub mapped: bool,
}

/// Borrowed top-level rewrite: every other value is copied as raw text, so
/// nothing is re-encoded as a tree.
pub fn rewrite_request_body(bytes: &[u8]) -> Result<RewrittenRequest> {
    let mut map: HashMap<&str, &RawValue> = serde_json::from_slice(bytes)
        .map_err(|_| anyhow!("request body must be a JSON object"))?;
    let requested: String = map
        .get("model")
        .and_then(|value| serde_json::from_str(value.get()).ok())
        .ok_or_else(|| anyhow!("request body must carry a string model"))?;
    let (upstream, mapped) = models::resolve_requested(&requested);
    let raw = RawValue::from_string(serde_json::to_string(upstream)?)
        .map_err(|e| anyhow!("serialize upstream model: {e}"))?;
    map.insert("model", raw.as_ref());
    let body = serde_json::to_vec(&map)?;
    Ok(RewrittenRequest {
        body: Bytes::from(body),
        requested,
        upstream,
        mapped,
    })
}

/// Rewrite a non-streaming response body. Returns `None` when the body is not
/// a JSON object with a string `model`, in which case the caller relays it
/// unchanged.
pub fn rewrite_json_body(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut map: HashMap<&str, &RawValue> = serde_json::from_slice(bytes).ok()?;
    let model: String = serde_json::from_str(map.get("model")?.get()).ok()?;
    let namespaced = models::namespaced_for(&model);
    let raw = RawValue::from_string(serde_json::to_string(&namespaced).ok()?).ok()?;
    map.insert("model", raw.as_ref());
    serde_json::to_vec(&map).ok()
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Replace only the `model` string value, leaving every other byte of the
/// event exactly as it arrived. That keeps SSE output deterministic even
/// though the older JSON paths use hash maps. The event type is parsed rather
/// than string-matched so upstream whitespace (`"type": "message_start"`)
/// cannot make the rewrite silently skip.
fn rewrite_message_start(payload: &[u8]) -> Option<Vec<u8>> {
    let outer: HashMap<&str, &RawValue> = serde_json::from_slice(payload).ok()?;
    let event_type: String = serde_json::from_str(outer.get("type")?.get()).ok()?;
    if event_type != "message_start" {
        return None;
    }
    let key = find(payload, br#""model""#)?;
    let mut index = key + br#""model""#.len();
    while payload.get(index)?.is_ascii_whitespace() {
        index += 1;
    }
    if payload.get(index) != Some(&b':') {
        return None;
    }
    index += 1;
    while payload.get(index)?.is_ascii_whitespace() {
        index += 1;
    }
    if payload.get(index) != Some(&b'"') {
        return None;
    }
    let start = index + 1;
    let mut end = start;
    loop {
        match payload.get(end) {
            Some(b'\\') => end += 2,
            Some(b'"') => break,
            Some(_) => end += 1,
            None => return None,
        }
    }
    let model = std::str::from_utf8(payload.get(start..end)?).ok()?;
    let namespaced = models::namespaced_for(model);
    let mut out = Vec::with_capacity(payload.len() + namespaced.len());
    out.extend_from_slice(payload.get(..start)?);
    out.extend_from_slice(namespaced.as_bytes());
    out.extend_from_slice(payload.get(end..)?);
    Some(out)
}

fn rewrite_data_line(line: &[u8]) -> Option<Vec<u8>> {
    let payload = line.strip_prefix(b"data:")?;
    let payload = payload.strip_prefix(b" ").unwrap_or(payload);
    let json = rewrite_message_start(payload)?;
    let mut out = Vec::with_capacity(b"data: ".len() + json.len());
    out.extend_from_slice(b"data: ");
    out.extend_from_slice(&json);
    Some(out)
}

/// Returns `(line_end, terminator_len)` for the first complete line.
fn find_line_end(buf: &[u8]) -> Option<(usize, usize)> {
    let mut index = 0;
    while let Some(byte) = buf.get(index) {
        if *byte == b'\n' {
            return Some((index, 1));
        }
        if *byte == b'\r' {
            // A trailing CR may be the first half of CRLF in the next chunk.
            if index + 1 == buf.len() {
                return None;
            }
            return Some((index, if buf.get(index + 1) == Some(&b'\n') { 2 } else { 1 }));
        }
        index += 1;
    }
    None
}

/// Byte-level SSE rewriter. Feed it chunks in any split; it emits complete
/// events, preserving every line and terminator except a rewritten
/// `message_start` data line. A trailing partial line is held until the next
/// chunk or `finish`.
/// A line or event that grows past this is flushed without rewriting rather
/// than growing until the process aborts; real events are kilobytes.
const SSE_BUFFER_LIMIT: usize = 32 * 1024 * 1024;

pub struct SseRewriter {
    pending: Vec<u8>,
    event: Vec<u8>,
}

impl SseRewriter {
    pub fn new() -> Self {
        Self { pending: Vec::new(), event: Vec::new() }
    }

    pub fn push(&mut self, chunk: &[u8]) -> Bytes {
        self.pending.extend_from_slice(chunk);
        let mut out = Vec::new();
        if self.pending.len() + self.event.len() > SSE_BUFFER_LIMIT {
            out.extend_from_slice(&self.event);
            out.extend_from_slice(&self.pending);
            self.event.clear();
            self.pending.clear();
            return Bytes::from(out);
        }
        while let Some((end, term_len)) = find_line_end(&self.pending) {
            let line = self.pending.get(..end).unwrap_or_default().to_vec();
            let terminator = self
                .pending
                .get(end..end + term_len)
                .unwrap_or_default()
                .to_vec();
            self.pending.drain(..end + term_len);
            if line.is_empty() {
                self.event.extend_from_slice(&terminator);
                out.extend_from_slice(&self.event);
                self.event.clear();
            } else if let Some(rewritten) = rewrite_data_line(&line) {
                self.event.extend_from_slice(&rewritten);
                self.event.extend_from_slice(&terminator);
            } else {
                self.event.extend_from_slice(&line);
                self.event.extend_from_slice(&terminator);
            }
        }
        Bytes::from(out)
    }

    pub fn finish(&mut self) -> Bytes {
        let mut out = Vec::new();
        if !self.event.is_empty() {
            out.extend_from_slice(&self.event);
            self.event.clear();
        }
        out.extend_from_slice(&self.pending);
        self.pending.clear();
        Bytes::from(out)
    }
}

impl Default for SseRewriter {
    fn default() -> Self {
        Self::new()
    }
}

pub fn is_hop_by_hop(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SSE: &str = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m\",\"model\":\"claude-sonnet-4-6\",\"usage\":{\"input_tokens\":1}}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"hi\"}}\n\n";

    #[test]
    fn sse_survives_every_possible_chunk_boundary() {
        let expected = SSE.replace("claude-sonnet-4-6", "gitlab-sonnet-4-6");
        for split in 0..=SSE.len() {
            let mut rewriter = SseRewriter::new();
            let mut out = Vec::new();
            out.extend_from_slice(&rewriter.push(SSE.as_bytes().get(..split).unwrap_or_default()));
            out.extend_from_slice(&rewriter.push(SSE.as_bytes().get(split..).unwrap_or_default()));
            out.extend_from_slice(&rewriter.finish());
            assert_eq!(
                String::from_utf8(out).unwrap(),
                expected,
                "split at {split}"
            );
        }
    }

    #[test]
    fn crlf_and_bare_cr_terminators_are_preserved() {
        let crlf = "data: {\"type\":\"message_start\",\"message\":{\"model\":\"claude-haiku-4-5-20251001\"}}\r\n\r\n";
        let mut rewriter = SseRewriter::new();
        let mut out = rewriter.push(crlf.as_bytes()).to_vec();
        out.extend_from_slice(&rewriter.finish());
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "data: {\"type\":\"message_start\",\"message\":{\"model\":\"gitlab-haiku-4-5-20251001\"}}\r\n\r\n"
        );

        let cr = "data: {\"type\":\"message_start\",\"message\":{\"model\":\"claude-opus-5\"}}\r\r";
        let mut rewriter = SseRewriter::new();
        let mut out = rewriter.push(cr.as_bytes()).to_vec();
        out.extend_from_slice(&rewriter.finish());
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "data: {\"type\":\"message_start\",\"message\":{\"model\":\"gitlab-opus-5\"}}\r\r"
        );
    }

    #[test]
    fn message_start_with_upstream_whitespace_still_rewrites() {
        let event = "data: {\"type\": \"message_start\", \"message\": {\"model\": \"claude-opus-5\"}}\n\n";
        let mut rewriter = SseRewriter::new();
        let mut out = rewriter.push(event.as_bytes()).to_vec();
        out.extend_from_slice(&rewriter.finish());
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "data: {\"type\": \"message_start\", \"message\": {\"model\": \"gitlab-opus-5\"}}\n\n"
        );
    }

    #[test]
    fn non_message_start_events_are_byte_identical() {
        let event = "event: ping\ndata: {\"type\":\"ping\",\"model\":\"claude-opus-5\"}\n\n";
        let mut rewriter = SseRewriter::new();
        let mut out = rewriter.push(event.as_bytes()).to_vec();
        out.extend_from_slice(&rewriter.finish());
        assert_eq!(String::from_utf8(out).unwrap(), event);
    }

    #[test]
    fn json_response_models_are_namespaced() {
        let body = br#"{"id":"m","model":"claude-opus-4-6","content":[]}"#;
        let out = rewrite_json_body(body).expect("rewrite");
        let json: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(json["model"], "gitlab-opus-4-6");
        assert_eq!(json["id"], "m");
    }

    #[test]
    fn request_rewrite_keeps_every_other_field_verbatim() {
        let body = br#"{"model":"gitlab-opus-4-7","max_tokens":16,"messages":[{"role":"user","content":"hi"}]}"#;
        let rewritten = rewrite_request_body(body).expect("rewrite");
        assert_eq!(rewritten.requested, "gitlab-opus-4-7");
        assert_eq!(rewritten.upstream, "claude-opus-4-7");
        assert!(rewritten.mapped);
        let json: serde_json::Value = serde_json::from_slice(&rewritten.body).unwrap();
        assert_eq!(json["model"], "claude-opus-4-7");
        assert_eq!(json["max_tokens"], 16);
        assert_eq!(json["messages"][0]["content"], "hi");
    }

    #[test]
    fn a_retired_requested_model_falls_back_by_family() {
        let rewritten = rewrite_request_body(
            br#"{"model":"claude-sonnet-4-5","max_tokens":1,"messages":[]}"#,
        )
        .unwrap();
        assert!(!rewritten.mapped);
        assert_eq!(rewritten.upstream, "claude-sonnet-5-5");
    }

    #[test]
    fn a_body_without_a_string_model_is_rejected() {
        assert!(rewrite_request_body(br#"{"max_tokens":1}"#).is_err());
        assert!(rewrite_request_body(b"not json").is_err());
    }
}
