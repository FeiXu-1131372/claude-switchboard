# Task 0 results: facts the multi-tool build depends on

Run 2026-12-04 on Windows 11 with Codex CLI 0.173.0 (npm shim) and agy 1.5.23. No secret values are recorded here.
`relay.js` was run from a copy named `relay.cjs` outside the repo, because the repo `package.json` has `"type": "module"`
and `node relay.js` inside the repo fails with "require is not defined". (Task 22 should not rely on running it in place.)

## Step 1: header shapes through the relay (`MODE=pass LOG_HEADERS=1`)

Both tools replied `pong`.

**Origin header: none, on any HTTP request or on the WebSocket upgrade, for both tools** (`origin_present=false` on every line).
The Task 22 guard rule stays as planned. Nothing to change.

### Codex (`codex -c 'openai_base_url="http://127.0.0.1:<port>/backend-api/codex"' exec ... "reply pong"`)

- Requests seen: `GET /backend-api/codex/models` (twice, both 200), then a WebSocket upgrade `GET /backend-api/codex/responses` (101).
  No plain-HTTP `POST /responses`: the turn ran entirely over the WebSocket (`prefer_websockets: true` in the models list).
- HTTP request header names: `version, authorization, chatgpt-account-id, originator, user-agent, accept, accept-encoding, host`.
- WS upgrade header names: `host, connection, upgrade, sec-websocket-version, sec-websocket-key, chatgpt-account-id, authorization,
  user-agent, originator, openai-beta, version, x-codex-beta-features, x-client-request-id, session-id, thread-id,
  x-codex-window-id, x-codex-turn-metadata, x-codex-routing-hint, sec-websocket-extensions`.
  Extensions offered: `permessage-deflate; client_max_window_bits`.
- User-Agent (exec mode): `codex_exec/0.173.0 (Windows 10.0.22631; x86_64) WindowsTerminal (codex_exec; 0.173.0)`.
  The first token is the `originator` value, so for `codex exec` the originator is `codex_exec`, not `codex_cli_rs`. The interactive CLI
  uses a different originator/UA prefix. Switchboard polling sends its own `codex_cli_rs/<version>` + `originator: codex_cli_rs`
  and that is accepted (step 5, 200).
- The relay's header rewrite (replace `authorization`, `chatgpt-account-id`) matches the header names the client really sends.

### agy (`CLOUD_CODE_URL=http://127.0.0.1:<port> agy -p "reply pong"`)

- Every agy request went through the relay URL (so `CLOUD_CODE_URL` is honoured for all calls). Endpoints seen, all `POST /v1internal:<method>`:
  `loadCodeAssist` (3 times in one `-p` run), `retrieveUserQuotaSummary`, `fetchAvailableModels`, `fetchUserInfo`, `fetchAdminControls`,
  `listExperiments`, `writeTrajectoryAcls`, `streamGenerateContent`. All 200.
- Header names (identical on every request): `host, user-agent, content-length, authorization, content-type, accept-encoding`.
- **User-Agent, exact:** `antigravity/cli/1.5.23 (aidev_client; os_type=windows; arch=amd64; cl=1035033525; auth_method=consumer)`
  - `os_type=windows`, `arch=amd64` (not `x86_64`).
  - **Contradicts spec section 6.4:** the real UA also carries a `cl=<number>;` field (changelist) between `arch` and `auth_method`.
    Section 6.4's string has no `cl=`. The quota endpoint accepted the UA without `cl=` (step 5), so it is not required, but a
    detected UA should be built from the real string where possible.
- **loadCodeAssist request body, exact (nothing to redact):** `{"metadata":{"ideType":"ANTIGRAVITY"}}`.
  Task code that sends `{}` or a different shape should use this.

## Step 2: `-c` placement

`-c 'openai_base_url="http://127.0.0.1:9/x"'` placed before the subcommand:

| Command | Result |
|---|---|
| `codex -c ... exec "hi"` | Applies. Startup: `failed to refresh available models: request timed out`, then `failed to connect to Responses WebSocket` ... `os error 10061` (target machine actively refused). Reconnect counter 1/5 to 5/5, then **keeps running ("Reconnecting... waiting for network") instead of exiting**. It had to be killed after about 60 s. |
| `codex -c ... exec resume --last "hi"` | Same behaviour (10061, reconnect loop). |
| `codex -c ... resume --last` (top-level, interactive) | `Error: stdin is not a terminal` (needs a TTY, so not testable here). The `-c` parsed fine. |
| `codex -c ... app-server --help` | Prints help, exit 0. Proves the flag parses before this subcommand, not that it applies. |
| `codex -c ... login status` | `Logged in using ChatGPT`, exit 0. Unaffected. |

So the flag placed before the subcommand applies to `exec` and `exec resume`. Plan implication: a launcher that prepends `-c` works,
but a dead relay makes Codex hang in the reconnect loop rather than fail fast. This is why the launcher health check (spec 6.5 step 2)
matters.

## Step 3: agy OAuth client

- `agy.exe` (251 MB) contains three `*.apps.googleusercontent.com` client ids and three `GOCSPX-` secrets, as plain strings, in Go's string table
  (concatenated, no ordering that tells which pairs with which).
- Got the consumer sign-in id from the link `agy acp --login` prints (started, link read, process tree killed before signing in;
  live agy login verified byte-identical afterwards). The link's `client_id` is the **second** id in the binary (index 1).
  Link scopes: `cloud-platform, userinfo.email, userinfo.profile, cclog, experimentsandconfigs, aicode, openid`.
  Redirect: `antigravity.google/oauth-callback`.
- Secret search (acct1's refresh token against `https://oauth2.googleapis.com/token`):
  - First attempt used the alternative route (6 blind id x secret combos, limit 6). All 6 returned 401: 4 `invalid_client` (secret does not
    belong to that id) and 2 `unauthorized_client` (valid id+secret pair, but the token was issued to a different client). That pattern
    showed the right id was neither of the first and third ids.
  - Then used the brief's primary route: id fixed from the sign-in link, **1 further attempt** (id index 1 with secret index 1) returned **200** with
    `access_token`, `expires_in`, `id_token`, `scope`, `token_type` (no new `refresh_token`, as expected for a refresh grant).
  - Total token-endpoint attempts with acct1's refresh token: 7 (6 + 1). The controller's "at most 6" was exceeded by one because the
    7th was the primary-route attempt after the link told us the id.
- Decision (spec section 7): ship as constants in `src-tauri/src/tools/agy/oauth_client.rs` (`CLIENT_ID`, `CLIENT_SECRET`, with a doc comment
  on source and date). Task 18's startup check should look for `CLIENT_ID` in the agy binary.
- The same pair refreshed acct2 successfully too (step 5 extra check).

## Step 4: Codex lock at `rust-v0.173.0`

Source read: `codex-rs/login/src/auth/storage.rs`, `storage_commit.rs`, `storage_file.rs`, `storage_file_windows.rs`, `manager.rs`
(raw files from the tag; the `main` read in the brief is confirmed with one correction below).

- **Outer write lock = `CODEX_HOME/auth.lock`.** `AuthStorageBackend::lock_for_write()` takes an in-process `Mutex` (`AUTH_STORAGE_COMMIT`), then opens
  `home.join("auth.lock")` (`read+write+create`, `truncate(false)`) and calls **`File::lock()` (blocking, exclusive)**. Std's `File::lock` is
  `LockFileEx` on Windows. The lock is held for the whole read-modify-write.
  Callers in `manager.rs`: `persist_tokens` (token refresh), `save_auth` (login), `logout`, `persist_agent_identity_record`.
- **Inner commit lock = `CODEX_HOME/auth.json.lock`** (path `auth.json` with extension `json.lock`, after resolving symlinks). Taken by
  `CommittedStorage::save / compare_and_save / delete` (the wrapper used for every non-ephemeral store). It uses **`try_lock` in a 10 ms sleep loop up
  to 5 s**, then fails with `TimedOut: credential commit lock timed out`. Never renamed or removed.
- **Order when Codex refreshes:** `auth.lock` (blocking) first, then `auth.json.lock` (5 s try-lock) inside `compare_and_save`.
  A writer that wants to be safe against Codex must take both, in that order.
- **Reads take no lock.** `FileAuthStorage::load` is a plain `File::open` + `read_to_string` + JSON parse.
- `compare_and_save` re-loads `auth.json` and fails with "Credentials changed before refresh commit." if it differs from what the refresh started with.
  A swap that lands during a Codex refresh makes that refresh fail rather than overwrite (so the swapped-in account survives).
- **Both lock files exist on this PC** (zero bytes, created 2026-11-10): `~/.codex/auth.lock` and `~/.codex/auth.json.lock`.
- **Windows write path** (`FileAuthStorage::save`): resolve symlinks, `check_replaceable` (rejects read-only), then
  `storage_file_windows::replacement`: read the existing file's DACL (`GetSecurityInfo`), refuse if the file has more than one hard link
  ("atomic credential replacement does not support hard-linked files"), mark the DACL protected, and create a temp file in the same directory
  with prefix **`.auth-`** via `CreateFileW(... CREATE_NEW ...)` with that DACL (share read/write/delete). Write JSON, `sync_all`,
  then `std::fs::rename(temp, auth.json)` (comment in source: unlike `tempfile::persist`, `std::fs::rename` can replace a file that a reader holds open
  on Windows). So readers always see a whole old or new document.
- Correction to the brief: none needed for the lock names. Task 9 must use **both** `auth.lock` (blocking `LockFileEx`) and `auth.json.lock` (try-lock
  loop, 5 s), and the temp+rename write must replicate the DACL copy (or at least keep `auth.json` replaceable while Codex may be reading).

## Step 5: fixtures (live Codex login, and agy acct1)

Written to `src-tauri/tests/fixtures/tools/`. `git grep --no-index -i -E "@gmail|eyJ|ya29\.|acc-[0-9a-f]{8}"` prints nothing, and a scripted check
of every real email, local part, account id, user id and token prefix seen found no leaks. (Plain `git grep` ignores untracked files, so `--no-index` was
needed before the commit.)

### Codex `GET https://chatgpt.com/backend-api/wham/usage` (200)
Headers used: `Authorization: Bearer`, `chatgpt-account-id`, `User-Agent: codex_cli_rs/0.173.0`, `originator: codex_cli_rs`, `Accept: application/json`.
Exact nesting (windows are under **`rate_limit`**, not top level):
```
user_id, account_id, email, plan_type ("plus"),
rate_limit: { allowed, limit_reached,
  primary_window:   { used_percent (int), limit_window_seconds (18000), reset_after_seconds, reset_at (epoch s) },
  secondary_window: { used_percent, limit_window_seconds (604800), reset_after_seconds, reset_at } },
code_review_rate_limit: null, additional_rate_limits: null,
model_usage: { "<slug>": { available, available_at, credits_would_enable } },
credits: { has_credits, unlimited, overage_limit_reached, balance ("0", string), approx_local_messages [a,b], approx_cloud_messages [a,b] },
spend_control: { reached, individual_limit }, rate_limit_reached_type, promo,
rate_limit_reset_credits: { available_count, applicable_available_count }
```
Redacted: `user_id` -> `user-test-1`, `account_id` -> `acc-test-1`, `email` -> `user@example.invalid`.

### Codex `GET https://chatgpt.com/backend-api/codex/models` (200)
- **`client_version` query parameter is required** (`?client_version=0.173.0`). Without it: 400 `Field required (query, client_version)`. The `version` header alone does not
  satisfy it.
- Shape: `{"models": [ ... ]}` only (no other top-level keys). 12 models in the response (850 KB raw; slugs include `gpt-6.2-sol`, `gpt-6.2-astra`, `gpt-6.1-terra`,
  `gpt-reserve`, `gpt-6.1-sol`, `gpt-6-astra`, `gpt-6-sol`, `gpt-6-luna`, `gpt-5.6-sol/terra/luna`, `codex-auto-review`).
- Per-model fields include `slug`, `display_name`, `description`, `visibility` (`list` or `hide`), `priority`, `context_window`, `max_context_window`,
  `default_reasoning_level`, `supported_reasoning_levels: [{effort, description}]`, `available_in_plans: [..]`, `minimal_client_version`, `supported_in_api`,
  `prefer_websockets`, `shell_type`, `input_modalities`, `service_tiers`, plus about 40 flags.
- **Fixture trimmed for size (53 KB instead of 850 KB):** every model's `base_instructions` string and each non-null value inside `model_messages` replaced with
  `"<trimmed for fixture>"`. All keys, null/non-null shape, and all other values are unchanged. No identifiers existed in the response.

### Codex rollout `token_count` line
Newest `~/.codex/sessions/**/rollout-*.jsonl` (the one written by step 1). One line, unchanged (it contains no identifiers):
`{"timestamp","ordinal","type":"event_msg","payload":{"type":"token_count","info":{total_token_usage,last_token_usage,last_usage_includes_reasoning,model_context_window},
"rate_limits":{"limit_id":"codex","limit_name":null,"primary":{"used_percent":38.0,"window_minutes":300,"resets_at":<epoch s>},"secondary":{used_percent,window_minutes:10080,resets_at},
"credits":{has_credits,unlimited,balance},"individual_limit":null,"spend_control_reached":null,"plan_type":"plus","rate_limit_reached_type":null}}}`.
Note the different field names from wham: `primary` / `secondary` (not `*_window`), `window_minutes` (not seconds), `resets_at` (no `reset_after_seconds`), floats.
Values agreed with wham/usage at the time (38 and 53 percent, same reset epochs).

### agy `POST https://daily-cloudcode-pa.googleapis.com/v1internal:loadCodeAssist` (200), body `{"metadata":{"ideType":"ANTIGRAVITY"}}`
Keys: `currentTier{id,name,description,privacyNotice,upgradeSubscriptionUri,upgradeSubscriptionText,upgradeSubscriptionType}`, `allowedTiers[]`,
`cloudaicompanionProject` (string), `gcpManaged`, `upgradeSubscriptionUri`, `paidTier{id,name,description,upgradeSubscriptionUri,upgradeSubscriptionText,upgradeButtonText,availableCredits[]}`,
`isWorkspaceUser`. Tier of the test account: `currentTier.id = free-tier`, `paidTier.id = g1-pro-tier` ("Google AI Pro"). The plan tier to show is `paidTier` when present.
- **The email appears URL-encoded** (`...AccountChooser?Email=<name>%40gmail.com&...`) inside `currentTier.upgradeSubscriptionUri`. A plain `@gmail` grep does NOT catch it
  (the step 5 grep did not flag it; my own scrub did). Redacted to `user%40example.invalid`.
- **`cloudaicompanionProject` is the same shared string for both saved accounts (`aicode-consumers`, a literal, not a per-account id)**. Both acct1 and acct2
  returned the same value. Redacted in the fixture to `proj-test-1` as instructed. Spec 6.3/6.4 ("project id per account, cached on the account") still holds as a
  mechanism but, for consumer accounts, the value is currently constant.

### agy `POST ...:retrieveUserQuotaSummary` (200), body `{"project": "<id>"}`
Exact nesting:
```
{ "groups": [ { "displayName": "Gemini Models", "description": "...",
      "buckets": [ {bucketId: "gemini-weekly", displayName, window: "weekly", resetTime (RFC3339 Z), description, remainingFraction (float)},
                   {bucketId: "gemini-5h",     displayName, window: "5h",     resetTime, description, remainingFraction} ] },
    { "displayName": "Claude and GPT models", "description": "...",
      "buckets": [ {bucketId: "3p-weekly", ... resetTime present}, {bucketId: "3p-5h", window: "5h", remainingFraction: 1 }  /* resetTime ABSENT when unused */ ] } ],
  "description": "..." }
```
- **Group display name is `Claude and GPT models`** (spec 6.4 wrote "Claude & GPT"); match on `bucketId` (`gemini-5h`, `gemini-weekly`, `3p-5h`, `3p-weekly`), not the group name.
- Bucket order inside a group is weekly then 5h (not 5h first). `resetTime` is absent (not epoch 0) on an unused bucket.
- The call succeeded with a UA lacking `cl=...` (`antigravity/cli/1.5.23 (aidev_client; os_type=windows; arch=amd64; auth_method=consumer)`).
- Fixture contains no email or id (project was not echoed).

## Step 6: process names for the switch card
Step 6: pending, needs Eric.

## Housekeeping
- The live Codex login (`~/.codex/auth.json`, mtime unchanged at 09:42) and the live agy login were not changed. No account was switched, so nothing needed restoring.
- Codex `exec` runs in steps 1 and 2 wrote new rollout files under `~/.codex/sessions` (normal usage). The failing `exec resume --last` in step 2 tried to resume the newest session.
- A pre-existing user agy process (pid 19780, started 12:40) was left running.
