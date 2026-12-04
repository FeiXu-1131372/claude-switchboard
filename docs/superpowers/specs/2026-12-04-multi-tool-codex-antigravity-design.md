# Multi-tool support: Codex CLI and Antigravity CLI (stage one)

Date: 2026-12-04 · Status: draft for approval

## 1. Intent

Today Switchboard tracks Claude Code subscription limits and swaps Claude Code accounts. The user now
also codes with **OpenAI Codex CLI** (`codex`) and **Google Antigravity CLI** (`agy`), each with more than
one account, and wants the same experience for all three:

- see the usage of every account on every tool at a glance, across brands;
- switch the active account of each tool, and have **running sessions pick it up without a restart**,
  the way Claude Code does today.

Stage one is usage + accounts + live switching. Cost reports, the session browser, warm-up and automatic
rotation for the new tools come in later stages.

## 2. Goals, non-goals, anti-goals

**Goals**
- G1. A `Tool` layer: Claude Code, Codex, Antigravity. Claude behaviour unchanged.
- G2. Per-account usage for every tool, active and inactive accounts, live (not "last seen").
- G3. Add / remove / label / switch accounts for Codex and Antigravity, parity with Claude.
- G4. Live switching (hot reload) for running Codex and agy sessions via an in-app local relay.
- G5. Popover with tool tabs; Accounts page with a toggle between tab view and grouped detailed view.
- G6. Alerts (warn/danger thresholds) for the active account of each tool, same rules as Claude.
- G7. One consistent window-control bar in every view of the popover and the expanded window (§6.8).
- G8. Windows and macOS both in stage one; Windows is built and tested first, macOS follows with its own
  verification tasks before its code is written.

**Non-goals (stage one)**
- Cost / token reports, session browser, recap, warm-up and auto-rotation for Codex and agy.
- Codex API-key logins, agy enterprise / ADC / API-key logins (ChatGPT login and Google consumer login only).
- Antigravity IDE window account switching (it shares the keyring entry, so a switch reaches it at its next
  start; live switching for it is untested and not promised).
- Renaming the app.

**Anti-goals (would be a failure even if it "works")**
- Claude-only users get new tabs, rows or tray behaviour they did not ask for (the typography refresh and
  the new control bar are deliberate, approved changes for everyone).
- The popover gets busier: the glance view must stay "two bars, two timers" per tool.
- A switch silently loses a conversation, kills a session, or revokes a login (never run `codex logout`
  or agy `/logout` on a stored account).
- Codex or agy stop working because Switchboard is not running (see §6.5).
- Tokens or emails written to logs.

## 3. Evidence: what was tested on 2026-12-04

All on this Windows 11 machine, Codex CLI 0.173.0, agy 1.5.22 → 1.5.23 (auto-updated mid-test). Spike
scripts are kept in `docs/superpowers/research/2026-12-04-relay-spike/` (`relay.js` is the reference relay).

**Codex** (accounts: Plus personal; Team workspace of the same user; Free account of a different user and
different organization)

| Test | Result |
|---|---|
| Native hot reload | No. A running Codex reads `auth.json` once; it reloads only for the same account id, otherwise errors "signed in to another account" (`codex-rs/login/src/auth/manager.rs:3005`). |
| Relay, `-c openai_base_url="http://127.0.0.1:PORT/backend-api/codex"` | Works. Traffic: `GET /backend-api/codex/models` (HTTP) and `/backend-api/codex/responses` (**WebSocket**). |
| Relay injects `Authorization` + `chatgpt-account-id` itself | Works. |
| Swap credential under one running Codex (app-server) — relay only swaps headers | **Fails silently**: turn 2 reuses the open WebSocket, still on the old account. |
| Same, relay **closes open WebSockets when the credential changes** | Works: Codex reconnects by itself on the new account, keeps context. Plus→Team and Plus→different-user Free. |
| Swap mid-reply (WebSocket closed during streaming) | Works: reconnect within 0.5 s, reply completes, no error. |
| Encrypted reasoning across users/orgs | Codex replays `reasoning.encrypted_content` from account A to account B after reconnect; **accepted**. No "organization_id did not match". |
| Resume a session on another account without relay (`codex exec resume`) | Works (Plus→Team, Plus→Free). |
| Model availability differs by plan | **Real limit**: Free cannot use `gpt-6.2-sol` → turn fails `modelNotFound` after a swap. `/backend-api/codex/models` per account lists what each can use. |
| Usage `GET chatgpt.com/backend-api/wham/usage` per account | Works for active and inactive accounts: `primary_window` 5h (18000 s), `secondary_window` weekly (604800 s), `used_percent`, `reset_after_seconds`, `plan_type`. |
| Add account: `CODEX_HOME=<temp> codex login -c cli_auth_credentials_store=file` | Works; temp `auth.json` imported; no effect on the main login. |

**Antigravity** (two Google consumer accounts, both Google AI Pro, `g1-pro-tier`)

| Test | Result |
|---|---|
| Native hot reload | No. One keyring read per process, refresh in memory hourly; on refresh it logs "Skipping refreshed token save because stored token changed externally" — it will not overwrite a switch. |
| Switch for new sessions (rewrite `gemini:antigravity` credential, plain JSON on Windows) | Works. |
| Same with the macOS `go-keyring-base64:` prefix on Windows | **Breaks agy** ("authentication failed or timed out"). Found in the user's `agy-acct` skill; fixed in shared-skills `25d4fc7`. |
| Resume a conversation on the other account (`agy --conversation <id>`), no relay | Works. |
| Relay via `CLOUD_CODE_URL=http://127.0.0.1:PORT` | Works, plain http accepted, all traffic incl. `streamGenerateContent` (SSE). |
| Relay rewrites `Authorization` + JSON body `project` per request; swap between turns of one running agy (`agy acp`) | Works: next request on the new account, context kept. |
| Swap mid-reply | In-flight request finishes on the old account; next request on the new one. No error. |
| Add account, Switchboard-run Google sign-in (own loopback, PKCE, `prompt=select_account consent`) | Works: refresh token + all scopes; agy runs on the resulting login. Live login untouched. |
| Add account, `agy acp --login` | Works (signed in the second account), but it is a paste-code flow and it overwrites the live login (restored by the test). |
| Usage `POST daily-cloudcode-pa.googleapis.com/v1internal:retrieveUserQuotaSummary` with body `{"project": <id>}` and agy's User-Agent | All four buckets for active and inactive accounts: `gemini-5h`, `gemini-weekly`, `3p-5h`, `3p-weekly` (`remainingFraction`, `resetTime`). Matches `agy usage --json` exactly. Without `project` only the `3p-*` buckets come back. |

**Not tested (manual check in the plan):** the interactive Codex TUI (same engine as app-server), the
Antigravity IDE, a 10-day Codex access-token expiry inside a long-running session, macOS for both tools.

## 4. Constraints

- Swap invariants from `2026-05-05-multi-account-swap-design.md` still hold for every tool: the active
  account is **derived** each tick, never stored (T1); one owner per rotating refresh token (T2); swaps
  are two-step with rollback; credentials never on command lines.
- **Codex refresh tokens rotate with reuse detection** (`refresh_token_reused`). Exactly one owner at a time:
  the account currently in `~/.codex/auth.json` is owned by Codex; every other stored account is owned by
  Switchboard. **Google refresh tokens do not rotate** (refreshed repeatedly in tests), so Switchboard may
  refresh any agy account's access token at any time.
- Antigravity terms §6 forbid using Antigravity OAuth tokens outside the official runtime; accounts using
  switchers have been suspended. The user accepted this risk ("mimic what agy does"). Mitigation: send
  exactly what agy sends (same endpoints, bodies, User-Agent), poll no more often than agy itself does, never
  call generation endpoints ourselves.
- Every new IPC command in both `collect_commands!` lists in `lib.rs`; specta bindings regenerate.
- Design tokens only; Lucide icons; no emojis. Commit messages must not contain the substring "claude".
- Name the new layer **Tool**, never Provider (`providers/` already means alternate model backends).

## 5. Approaches considered

1. **Shared Tool layer + in-app relay (chosen).** One `ToolAdapter` trait, one generic usage model, one
   accounts store with a `tool` field; Claude moves behind the trait unchanged. Live switching through a
   loopback relay inside the app, like the existing GitLab Duo bridge. Proven by the tests in §3.
2. **Separate copies per tool.** Faster first Codex release, but three swap/poll implementations drift and
   the cross-tool glance becomes three screens. Rejected.
   How tools reach the relay — options weighed with the user: (a) launchers on PATH (**chosen**: nothing to
   undo, so tools never break when Switchboard is down; cost: VS Code extension / IDE not live-switched);
   (b) edit `config.toml` + a user environment variable, with a watchdog to undo them (covers the IDE, but a
   power cut leaves them in place and open terminals keep stale variables); (c) edit them without a watchdog
   (tools break whenever Switchboard is not running).
3. **Switch + offer "restart & resume" instead of a relay.** Resume across accounts works for both tools,
   but it closes and relaunches the user's terminals and loses in-flight work. Rejected in favour of the relay
   once the relay was proven; it is not built in stage one.

## 6. Design

### 6.1 Tool layer (`src-tauri/src/tools/`)

```
tools/
  mod.rs        ToolId { ClaudeCode, Codex, Antigravity } (serde: "claude_code" | "codex" | "antigravity"),
                ToolAdapter trait, ToolCapabilities, registry
  usage.rs      UsageReport / UsageWindow (generic model, §6.2)
  claude/       adapter wrapping today's auth/, usage_api/, statusline sources (no behaviour change)
  codex/        auth_file.rs, identity.rs, usage.rs, models.rs, refresh.rs, login.rs, relay.rs
  agy/          keyring.rs (wincred / macOS keychain), identity.rs, usage.rs, refresh.rs, login.rs, relay.rs
  relay/        shared loopback server: HTTP forward, WebSocket pipe, credential hot-swap, status
```

`ToolAdapter` (sketch, builder finalises signatures):
- `detect() -> Installed { version, home }` — binary on PATH + home dir present.
- `read_live() -> Option<LiveLogin>` — the login the CLI would use now (file / keyring).
- `identity(&blob) -> AccountIdentity { key, email, plan, label_hint }`.
- `write_live(&blob)` / `capture_live_into(&mut account)` — the two halves of a swap.
- `fetch_usage(&account, token) -> FetchOutcome<UsageReport>` (reuse today's `FetchOutcome`).
- `refresh(&account) -> Result<blob>` honouring the ownership rule in §4.
- `begin_add_account() -> AddFlow` (§6.6).
- `capabilities()`: `live_switch`, `local_usage_source`, `warmup`, `transcripts`, `rotation` (only Claude has
  the last three in stage one).

Account identity keys:
- Claude: unchanged (`accountUuid` or `uuid@org`).
- Codex: `chatgpt_account_id` (one email can own a personal and a Team workspace — two accounts, like
  Claude's org split). Email, plan from the `id_token` claim `https://api.openai.com/auth`.
- Antigravity: lower-cased `id_token_email` + `auth_method`.

### 6.2 Generic usage model

```rust
struct UsageReport {
    plan: Option<String>,            // "max", "plus", "team", "g1-pro-tier", ...
    windows: Vec<UsageWindow>,
    fetched_at: DateTime<Utc>,
    origin: SnapshotOrigin,          // existing enum + CodexRollout, AgyCli
}
struct UsageWindow {
    key: String,                     // stable: "5h", "7d", "fable", "gemini-5h", "3p-weekly", ...
    group: Option<String>,           // agy: "Gemini", "Claude & GPT"; None for Claude/Codex
    label: String,                   // "5h", "7d", "wk", "Fable"
    duration_secs: Option<u64>,
    used_fraction: f64,              // 0..1 (agy: 1 - remainingFraction)
    resets_at: Option<DateTime<Utc>>,
    headline: bool,                  // shown in the glance view
}
```
- Claude adapter maps today's `UsageSnapshot` (5h, 7d, Fable, Opus, Sonnet, extra) one-to-one; `UsageSnapshot`
  stays as Claude's wire type. Existing Claude UI keeps its exact output (tests pin this).
- `api_snapshots` gets a `tool` column; payload becomes `UsageReport` JSON for new tools, Claude rows unchanged.
- Notifier: `Bucket` becomes `(ToolId, window key)`; thresholds and rules unchanged; per tool active account only.

### 6.3 Accounts

- Claude accounts stay in `accounts.json`, untouched. **Codex and Antigravity accounts live in a separate
  file, `tool-accounts.json`**, same lock/atomic-write code, so an older Switchboard build (installed release
  and dev builds share the data folder) never sees them and can never write a Codex credential into Claude
  Code's credentials file or strip fields on save. Each entry carries `tool: ToolId`. UI keys are
  `(tool, slot)`; slot numbers are per tool. SQLite `accounts` mirror gets `tool` via migration `0012`
  (keep the `create_fresh_db` stamp and the trailing `migrate()` stamp in agreement).
- A tool appears in the UI (tab, Accounts section, tray option) **only once it has a stored account or a
  signed-in live login**. Merely having `codex`/`agy` installed shows nothing new; Settings → Tools lists
  detected tools with "Add account" to opt in.
- Active account is derived per tool each tick (T1): Codex from `auth.json` `tokens.account_id`; agy from the
  keyring blob's `id_token_email`. A live login matching no stored account emits `unmanaged_active_account`
  with the tool, same banner as Claude.
- `AppState`: `active_slot` and `cached_usage` become per-tool maps; `cached_usage_by_slot` unchanged.

**Codex specifics**
- Live file: `$CODEX_HOME/auth.json` (default `~/.codex`). If `cli_auth_credentials_store` in
  `config.toml` is `keyring` or `auto`, Codex switching is disabled with a clear message (we only support
  the file store in stage one).
- Swap: take `$CODEX_HOME/auth.lock` (exclusive file lock, the same lock Codex uses), copy the live
  `auth.json` back into the outgoing account (Codex may have rotated tokens), write the incoming one
  atomically (temp + rename), release. Rollback on failure.
- Refresh: inactive accounts only, `POST https://auth.openai.com/oauth/token` JSON
  `{grant_type:"refresh_token", client_id:"app_EMoamEEZ73f0CkXaXp7hrann", refresh_token}` when the access token
  is within 5 minutes of expiry; save the rotated pair atomically. Never refresh the account in `auth.json`.
- Old sessions cannot fight over an outgoing account (verified in source): after a switch from A to B, a
  Codex process still holding A refreshes only via `refresh_token_with_reason` →
  `reload_if_account_id_matches`, which sees B in `auth.json` and returns a permanent "signed in to another
  account" error **before any network call** (`manager.rs` ~3585). Its `persist_tokens` also saves only if
  the file is unchanged. So it never uses A's refresh token and never writes A back; Switchboard is A's sole
  owner from the moment of the switch.
- Model preflight on switch: read the target's `/backend-api/codex/models`; if the model in `config.toml`
  (or any model used by a thread updated in the last hour in `state_5.sqlite` `threads.model`, read-only) is not
  in the target's list, the switch card warns ("Free can't use gpt-6.2-sol — running sessions on that model
  will fail their next turn") and offers Switch anyway / Cancel.

**Antigravity specifics**
- Live login: Windows generic credential `gemini:antigravity`, user `antigravity`, **plain UTF-8 JSON**
  `{token:{access_token, token_type, refresh_token, expiry, expires_in}, auth_method, id_token_email}`;
  macOS Keychain service `gemini`, account `antigravity`, value `go-keyring-base64:` + base64 (read both forms
  on every platform; write the platform's own form only).
- Swap: read live blob → save into outgoing account (agy refreshed it) → write incoming blob. No guardian
  needed (agy declines to overwrite an external change), but reuse the existing 60 s guardian loop as a
  safety net; it only re-asserts if the identity drifts.
- Refresh: any account, any time, `POST https://oauth2.googleapis.com/token` with Antigravity's installed-app
  client (id/secret embedded in agy; builder reads them from the agy binary at runtime or ships them as
  constants — decide in Task 0). Project id per account from `loadCodeAssist.cloudaicompanionProject`,
  cached on the account, refreshed daily.

### 6.4 Usage polling

- Reuse the throttled stagger scheduler; schedule key becomes `(tool, slot)`. Defaults: Claude unchanged;
  Codex 300 s; agy 300 s (agy itself polls quota on start and `loadCodeAssist` every ~6 min).
- Codex: `GET https://chatgpt.com/backend-api/wham/usage` with `Authorization: Bearer`, `chatgpt-account-id`,
  `User-Agent: codex_cli_rs/<detected version>`, `originator: codex_cli_rs`. Active account token read fresh
  from `auth.json` each poll; inactive from the vault. Free fallback for the active account: latest
  `token_count.rate_limits` in `~/.codex/sessions/**/rollout-*.jsonl` (written every turn).
- Antigravity: `POST https://daily-cloudcode-pa.googleapis.com/v1internal:retrieveUserQuotaSummary`, body
  `{"project": <id>}`, `User-Agent: antigravity/cli/<detected version> (aidev_client; os_type=<os>; arch=<arch>; auth_method=consumer)`.
  Map buckets to windows: group "Gemini" (`gemini-5h`, `gemini-weekly`), group "Claude & GPT" (`3p-5h`,
  `3p-weekly`). A bucket with `resetTime` absent or epoch 0 and `remainingFraction` 1 means unused.
- 401/403/429 handling reuses `BackoffState` per `(tool, slot)`.

### 6.5 Live switching relay (`tools/relay/`)

One loopback server inside the app (like `providers/gitlab_bridge`), fixed port remembered in settings,
`127.0.0.1` only, two routes:

- **Codex route** `/codex/*` → `https://chatgpt.com/*`
  - HTTP: forward; replace `Authorization` and `chatgpt-account-id` with the **current active Codex account**
    (token read from `auth.json`, cached by mtime).
  - WebSocket upgrade: rewrite the upgrade request's headers the same way, then pipe bytes both ways
    (the spike's raw TLS pipe works; axum has no `ws` feature enabled today — builder picks raw upgrade pipe
    or adds a WS crate).
  - **On every Codex swap, close every open upstream+client WebSocket pair.** This is what makes running
    sessions move (test 2b vs 2c). Closing mid-reply is safe (test 2d/2g).
  - Codex is pointed at it per launch, by the launcher (below): `-c openai_base_url="http://127.0.0.1:<port>/codex/backend-api/codex"`.
- **Antigravity route** `/agy/*` → `https://daily-cloudcode-pa.googleapis.com/*`
  - Replace `Authorization` with the current active agy account's fresh access token (Switchboard refreshes);
    in JSON bodies with a top-level `project`, replace it with that account's project id. Stream responses
    through unbuffered (SSE).
  - agy is pointed at it per launch, by the launcher: `CLOUD_CODE_URL=http://127.0.0.1:<port>/agy` in the
    child's environment only.
- **Launchers (chosen over editing config files or user environment variables):** Switchboard installs two
  tiny native launchers named `codex` and `agy` into its own bin folder and puts that folder **first on the
  user PATH** (opt-in, per tool: Settings → Tools → "Live switching"). Built as a workspace crate like
  `statusline-bridge`. On each run a launcher:
  1. finds the real binary (next match on PATH after itself, or the path Switchboard recorded at detection);
  2. checks the relay is alive (loopback health endpoint, ≤150 ms timeout);
  3. if alive, starts the real binary with the relay pointer (Codex `-c` argument, agy env var) and all the
     user's arguments; if not, starts the real binary **unchanged**;
  4. passes stdin/stdout/stderr, the console, Ctrl+C and the exit code straight through (no `.cmd`
     wrapper: no "Terminate batch job?" prompts).
  Nothing in `~/.codex/config.toml`, the user environment or shell profiles is edited, so **a crash, a
  force-quit, a power cut or an uninstall can never leave Codex or agy pointed at a dead relay**. Sessions
  already running through the relay lose their connection if Switchboard dies; new ones start direct. The
  quit dialog warns when relayed sessions are running.
  - Known limit (accepted): the **VS Code Codex extension and the Antigravity IDE start their own bundled
    binaries**, not the PATH launcher, so for them a switch applies to new sessions only. The switch card
    says so when it detects those processes.
  - Uninstall / turning live switching off removes the launchers and the PATH entry.
- Without live switching, a switch applies to new sessions only, and the switch card says so.
- Logs record method, path, status and account **slot number** only.

### 6.6 Adding accounts

- **Codex** (tested twice): run `codex login` (or `--device-auth` when the user picks "Sign in with a code";
  untested) with `CODEX_HOME=<app temp dir>`, `-c cli_auth_credentials_store=file` and stdin closed, show its
  URL in our card with "Copy sign-in link", wait for exit, import `auth.json`, delete the temp dir **without**
  `codex logout`. Dedupe by `chatgpt_account_id` (a match updates the existing account — this is also
  Re-authenticate). Port 1455 busy (another Codex login running) → show Codex's error and offer the code flow.
- **Antigravity (chosen: Switchboard runs Google sign-in itself, "option C"):**
  1. Switchboard opens a loopback listener on a random port and opens the browser at
     `https://accounts.google.com/o/oauth2/v2/auth` with Antigravity's installed-app client id, PKCE S256,
     `redirect_uri=http://localhost:<port>/oauth-callback`, `access_type=offline`,
     **`prompt=select_account consent`** (forces Google's account chooser — without it Google silently re-used
     the browser's signed-in account twice in testing), `include_granted_scopes=true`, and agy's scopes:
     `openid cloud-platform userinfo.email userinfo.profile cclog experimentsandconfigs aicode` (all under
     `https://www.googleapis.com/auth/`). The card also offers "Copy sign-in link" for a private window.
  2. The callback page says "Signed in — you can close this tab"; Switchboard exchanges the code at
     `https://oauth2.googleapis.com/token` (client id + secret + `code_verifier`).
  3. Identity from the `id_token` email; Switchboard builds the agy blob exactly as agy stores it
     (`{token:{access_token, token_type:"Bearer", refresh_token, expiry: RFC3339 local offset with
     microseconds, expires_in:int}, auth_method:"consumer", id_token_email}`), stores it as a new account (or
     updates the existing one with that email), and resolves its project id via `loadCodeAssist`.
  4. **The live agy login is never touched** by adding an account. Re-authenticate uses the same flow.
  - Tested 2026-12-04: token exchange OK with refresh token and all scopes; agy ran on a login built this
    way (`pong`). Fallback if Google ever rejects this client from a third-party loopback: agy's own
    `agy acp --login` (tested: paste-code flow via `https://antigravity.google/oauth-callback`; it overwrites
    the live login, so Switchboard must capture the new one and restore the previous one immediately; the
    account chooser can be forced by adding `select_account` to the `prompt` in agy's printed link).
  - Terms note: this is Antigravity's OAuth client used outside agy (terms §6), on top of the relay's use of
    the same tokens; accepted by the user.

### 6.7 UI

Mockups (local, git-ignored): `.superpowers/brainstorm/707988-1796341737/content/` — `popover-layouts.html`
option A, `accounts-layouts.html` A and B, `controls-redesign.html` option A.

**Popover (chosen: tabs).**
- A tab row under the control bar: `Claude · Codex · Antigravity`, only for tools that have an account
  (§6.3); with one tool the tab row is hidden.
- Each tab label carries its active account's tightest headline percentage in mono, coloured by threshold.
- Tab content is today's hero layout for that tool's active account. Claude: 5h / 7d / Fable as now.
  Codex: 5h / wk. Antigravity: two compact rows, "Gemini" 5h / wk and "Claude & GPT" 5h / wk, using the
  same instrument row at the compact size (my call: four hero numerals in three columns would not fit; the
  builder mocks this first and the user confirms it before building).
- Header account name, plan chip and Details follow the selected tab. The last tab is remembered.

**Accounts page: toggle between two views** (segmented control in the header, remembered):
- **Tabs view** (A): the same tool tabs; each account row as today (bars, reset times, Switch, Active).
  Antigravity rows show the two groups as a small table (5h / week columns).
- **Detailed view** (B): one list grouped by tool, one dense row per account on a shared grid
  (email · 5h · 7d/wk · Switch/Active), reset times on hover; Antigravity rows show the tightest group.
- "+ Add <tool> account" per tool; Add-account chooser lists tools.

**Switch card** (both views): "Switch Codex to sam@…?" and, when live switching is on, "Running Codex
sessions will move to sam at their next request." Off: "Running sessions stay on riley until restarted." Plus
the model warning from §6.3 when it applies.

**Tray:** Setting "Tray shows": Claude (default — today's behaviour), Codex, Antigravity, or Tightest of
all. Tooltip lists each installed tool's active account headline windows.

**Typography (its own first task, applies to everyone):** big numerals switch to the system UI font at
light weight with tabular figures (user preference from the mockups); small numerics stay monospace. Ship
JetBrains Mono (OFL) with the app so Windows stops falling back to Cascadia (today `--font-mono` asks for
JetBrains Mono, which is neither bundled nor installed on the user's PC). Update CLAUDE.md's typography rule.

**Settings → Tools:** per tool: detected version and home, accounts count, "Add account", live switching
toggle (launcher + relay status), poll interval.

### 6.8 Window controls (chosen: option A, `controls-redesign.html`)

Problem today: Expand exists only on the popover home view; Accounts is reachable only by clicking the email;
Settings and Accounts have different Back buttons; Settings is a sub-view in the popover but a dialog in the
expanded window; Refresh means "active account" in one place and "all accounts" in another.

New rule, both windows, every view: **one control bar with a fixed icon cluster on the right, always in this
order — Accounts · Settings | Refresh · Expand (Collapse in the big window) · Close.**
- Left side of the bar: the view's identity (Usage: active account email + plan chip of the selected tool;
  Accounts / Settings: the view name in the label style). In the big window: the report tabs.
- The open view's icon is lit (accent-dim background). Clicking a lit icon, or Esc, returns to Usage; a
  second Esc closes the popover. No Back buttons anywhere.
- **Expand keeps your place**: from Accounts → big window with the Accounts sidebar open; from Settings → big
  window with Settings open; the selected tool tab carries over. Collapse does the reverse.
- In the big window the Accounts icon toggles the sidebar (replacing the sidebar's own "Hide accounts"
  button), Settings opens the same Settings page component as the popover (no separate dialog).
- Refresh refreshes what is on screen: Usage → selected tool's active account; Accounts → every account of the
  selected tool (or all tools in the grouped view).
- The email in the Usage title stays clickable (opens Accounts) but is no longer the only way there.
- The tool tab row sits under the control bar in Usage and Accounts (tabs view); not in Settings.

### 6.9 macOS

Same features as Windows. Before any macOS code, a verification task on a Mac confirms: Codex's
`auth.json` location and that `cli_auth_credentials_store` defaults to file there; agy's Keychain entry
(service `gemini`, account `antigravity`, `go-keyring-base64:` value) and that agy reads it after we write it;
the relay with `CLOUD_CODE_URL` and `-c openai_base_url`; the launcher on PATH for zsh/bash login shells
(macOS GUI apps do not read shell profiles, so PATH is set via the shell profile line the launcher installer
adds, removed on uninstall). Any difference found is written back into this document before building.

### 6.10 Security and privacy

- Stored credentials stay where Claude's are (same file, same lock, same permissions); never logged.
- The relay listens on `127.0.0.1` only and rejects requests whose `Host` is not loopback.
- No credential ever on a command line; child processes get tokens via env only when unavoidable
  (not needed in this design).

## 7. Left to the builder

- Exact trait signatures, module boundaries inside `tools/`, the WebSocket proxy implementation.
- Whether agy's OAuth client id/secret are read from the binary or kept as constants (Task 0 decides).
- Poll intervals beyond the defaults; backoff tuning.
- Visual details of the Antigravity tab (mock first, user confirms).

## 8. Open risks

- **Codex 10-day access-token expiry inside a long-running session after a switch:** the running process
  cannot refresh (account mismatch, no network call — §6.3) but the relay overrides its headers, so requests
  should keep working. Untested for a full 10 days; documented limit, and the relay logs it if it happens.
- **PATH order:** another installer (npm, Homebrew) may later put its own folder before ours. Settings →
  Tools shows whether `codex`/`agy` on PATH resolve to the launcher and offers to fix the order.
- **Upstream changes:** both CLIs auto-update (agy did during testing). Detect versions; send the detected
  version in User-Agents; surface relay errors in the UI rather than failing silently.
- **Antigravity ToS:** accepted by the user; mitigations in §4.
- Antigravity IDE and the interactive Codex TUI: manual checks in the plan.
