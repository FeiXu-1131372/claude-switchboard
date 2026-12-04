# Multi-tool stage one (Codex CLI + Antigravity CLI) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Track usage of every Codex and Antigravity (agy) account next to Claude, switch each tool's active account from Switchboard, and move running Codex/agy sessions to the new account at their next request through an in-app loopback relay reached via small `codex`/`agy` launchers on PATH.

**Architecture:** A new `src-tauri/src/tools/` layer (`ToolId`, a generic `UsageReport`, one adapter per tool). Claude keeps its whole existing pipeline (`auth/`, `usage_api/`, `poll_loop.rs`) and is exposed to the generic UI, tray and notifier through a read-only mapping. Codex and Antigravity get their own account store (`tool-accounts.json`), their own poll loop built from the existing scheduler functions, and a relay (`tools/relay/`) modelled on `providers/gitlab_bridge`. A new workspace crate `tool-launcher` builds the launcher binary.

**Tech Stack:** Tauri v2, Rust (tokio, axum 0.8, reqwest, rusqlite, hyper 1 + tokio-rustls for the WebSocket pipe), React 19 + TypeScript, Zustand, Vitest.

**Spec:** `docs/superpowers/specs/2026-12-04-multi-tool-codex-antigravity-design.md` (approved 2026-12-04, commit 1c8ea32). Also binding: swap invariants T1/T2 in `docs/superpowers/specs/2026-05-05-multi-account-swap-design.md` §2.2. Reference relay: `docs/superpowers/research/2026-12-04-relay-spike/relay.js`. Reference agy keyring code: `C:\Users\xue\dev\AI\shared-skills\agy-acct\scripts\agy_acct.py` (`read_live_raw`, `write_live_raw`, `encode_keyring_secret`).

---

## Corrections to the spec found while planning (verified against the code on 2026-12-04)

These change *how*, not *what*. Each is applied in the task named.

| Spec says | Reality | Plan does |
|---|---|---|
| §6.3 "migration `0012`" | `store/mod.rs` already stamps 12 (`apply_migration_0012`, GitLab Duo, lines 199-253). | Migration **0013**, stamp **13** in both `create_fresh_db` and `migrate()` (Task 8). |
| §6.2 "`api_snapshots` gets a `tool` column"; §6.3 "SQLite `accounts` mirror gets `tool`" | `commands.rs::reconcile_sqlite_mirror` (~L1308-1350) runs at every start and **deletes every `accounts` row (and its snapshots) not in `accounts.json`**. The installed release build runs this code against the same data folder, so it would wipe Codex/agy rows and their history. `api_snapshots` also has a foreign key to `accounts`. | New table `tool_snapshots` with no foreign key. Codex/agy rows never go into `accounts` or `api_snapshots` (Task 8). Older builds ignore the new table. This is the same reasoning the spec uses for `tool-accounts.json`. |
| §6.3 "`active_slot` and `cached_usage` become per-tool maps" | `active_slot`, `cached_usage_by_slot`, `backoff_by_slot` and `schedule_by_slot` are keyed by Claude slot `u32` and used in about 40 places on the Claude path. | Claude's fields stay exactly as they are. A new `AppState.tools: Arc<ToolRuntime>` holds the per-tool maps for Codex and agy, keyed by `ToolSlot { tool, slot }` (Task 6). The result is the same per-tool behaviour with no churn on the Claude path. |
| §6.1 "Claude moves behind the `ToolAdapter` trait" | Claude's swap, refresh and poll code is proven and pinned by tests. | Two traits. `ToolSource` (read side: overview, accounts, `UsageReport`) is implemented by all three tools, so the UI, tray and notifier treat Claude like the others. `AccountBackend` (live read/write, refresh, usage fetch, add flow) is implemented by Codex and agy only. Claude keeps `auth/` (Tasks 5 and 6). |
| New tool settings inside `Settings` | `update_settings` saves the whole `Settings` struct. An older build (installed release, same data folder) would save it without the new fields, which silently turns live switching off in the store while the launchers stay on PATH. | A separate `ToolSettings` struct saved under its own `settings` table key, `tool_settings` (Task 6). |
| §6.3 "take `$CODEX_HOME/auth.lock`" | Codex `main` (`login/src/auth/storage.rs::lock_for_write`) takes `auth.lock` with a blocking `File::lock()`, then `auth.json.lock` inside `save` (`storage_commit.rs`, `try_lock` loop, 5 s). Writes are temp + rename. Both lock files exist in `~/.codex`. | Swap takes `auth.lock` (exclusive, retried for up to 5 s) for the whole capture-and-write. Task 0 re-checks this at tag `rust-v0.173.0`. |

---

## Global Constraints

- Claude behaviour must not change. Every existing Rust and Vitest test stays green and unmodified, except where a task explicitly moves UI chrome (control bar, typography) and says which assertions change.
- Name the layer **Tool** (`ToolId::{ClaudeCode, Codex, Antigravity}`, serde `"claude_code" | "codex" | "antigravity"`). Never "Provider" (`providers/` means alternate model backends).
- Codex/agy accounts live in `<data_dir>/tool-accounts.json` with lock `<data_dir>/.tool-accounts.lock`. `accounts.json` is never read or written by tool code.
- A tool appears in the UI (tab, Accounts section, tray choice, tooltip line) only once it has a stored account or a signed-in live login. Installed alone shows nothing outside Settings → Tools.
- T1: each tool's active account is derived every tick (Codex: `auth.json` `tokens.account_id`; agy: keyring blob `id_token_email` + `auth_method`) and never stored.
- T2 for Codex: never refresh the account currently in `auth.json`. Switchboard owns every other stored Codex account. agy (Google) refresh tokens do not rotate, so any agy account may be refreshed at any time.
- Never run `codex logout` or agy `/logout` on a stored account.
- Never put a credential on a command line. Never log a token or an email. Logs carry tool, method, path, status and **slot number** only.
- Relay: `127.0.0.1` only; rejects a non-loopback `Host` and any `Origin` header; on every Codex swap it closes every open WebSocket pair; on agy requests it rewrites `Authorization` and a top-level JSON `project`.
- Launchers never edit `~/.codex/config.toml`, the user's environment beyond the one PATH entry, or shell profiles (macOS profile line excepted, §6.9). If the relay is down, they run the real binary unchanged.
- Every new IPC command goes in **both** `collect_commands!` lists in `src-tauri/src/lib.rs` (release list ~L120, debug list ~L182). Regenerate `src/lib/generated/bindings.ts` with a debug `cargo run` (the export runs before the DB opens, so it works while the installed app is running).
- Migrations: the `create_fresh_db` stamp and the trailing `migrate()` stamp agree (13 after Task 8).
- Frontend: design tokens only (`var(--…)`; spacing bottoms out at `--space-2xs`); icons from `src/lib/icons.ts` (Lucide); no emojis; no `.catch(() => {})`. Every IPC-wired button shows busy, then success or error.
- Windows commands: `cd src-tauri && CARGO_BUILD_JOBS=1 cargo test -j 1 <filter>`; frontend `node node_modules/vitest/vitest.mjs run <path>`; typecheck `node node_modules/typescript/bin/tsc --noEmit` (pnpm is not on PATH). A dev app cannot start while the installed app (`%LOCALAPPDATA%\Claude Switchboard\claude-switchboard.exe`) runs. Ask Eric before closing it; never restart it unprompted.
- Commit to `main`, one commit per task. Commit messages must not contain the substring `claude` in any case (a hook rejects them). Write "the upstream CLI" or "Claude-side" → "upstream-side". No `Co-Authored-By` line.
- When a step needs Eric (a sign-in, a second account, a click, a Mac), ask for that exact action, give any page as a full URL, and wait. Never mark such a step done on reasoning alone.
- Shipped code in `tools/` may not `unwrap`, `expect` or index: `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]` with the test `cfg_attr` allow, copied from `providers/gitlab_bridge/mod.rs:9-10`. Release builds use `panic = "abort"`.

## Review Focus

1. **An older Switchboard build runs against the same data folder** (the installed release and dev builds share it). Expected: it never sees, rewrites or deletes Codex/agy accounts, history or tool settings. Tests: `tool_accounts_never_touch_accounts_json` (Task 7), `reconcile_leaves_tool_snapshots_alone` (Task 8), `saving_settings_keeps_tool_settings` (Task 6).
2. **The relay endpoint file is stale**: Switchboard crashed and another process now owns the port, or the port answers but is not the relay. Expected: the launcher runs the real tool unchanged within 150 ms. Test: `a_port_that_answers_without_the_relay_marker_means_direct` (Task 26).
3. **Codex rotates its tokens while a swap runs.** Expected: the outgoing account keeps the newest tokens and nothing is lost. Test: `swap_captures_the_auth_json_written_while_waiting_for_the_lock` (Task 14).
4. **`codex`/`agy` also resolves from a folder Switchboard cannot reorder** (a system PATH folder, or one another installer put before ours). Expected: Settings → Tools says so plainly and offers Fix only when the fix is possible. Test: `a_system_path_hit_is_reported_as_unfixable` (Task 28).
5. **The active agy access token expires while a relayed session is running.** Expected: the relay refreshes before forwarding (under 5 min left) and, on a 401, refreshes once and retries the buffered request. Test: `agy_401_refreshes_once_and_retries` (Task 25).

---

## File structure

```
src-tauri/
  Cargo.toml                         + workspace member tool-launcher; deps hyper, hyper-util, tokio-rustls,
                                       webpki-roots, toml (use versions already in Cargo.lock);
                                       windows-sys features Win32_Security_Credentials,
                                       Win32_UI_WindowsAndMessaging
  tool-launcher/                     NEW crate (lib + bin "switchboard-launcher")
    src/lib.rs                       target resolution, npm-shim parsing, health check (std only)
    src/main.rs                      run: resolve → probe → spawn/exec → exit code
    tests/launcher_cli.rs
  src/tools/
    mod.rs                           ToolId, ToolSlot, ToolCapabilities, Installed, ToolSource,
                                     AccountBackend, registry, deny-lints
    usage.rs                         UsageReport, UsageWindow, ToolCachedUsage
    claude.rs                        ToolSource for Claude: UsageSnapshot → UsageReport, overview
    runtime.rs                       ToolRuntime (maps keyed by ToolSlot), ToolSettings
    accounts.rs                      ToolAccount, ToolAccountsStore, ToolAccountManager
    overview.rs                      ToolOverview, ToolAccountView, build_overview()
    poll.rs                          tool poll loop (Codex + agy)
    swap.rs                          swap_tool_account(), events, guardian arm
    guardian.rs                      60 s identity guardian (agy)
    add_flow.rs                      AddFlowRegistry: begin/cancel/complete events
    processes.rs                     detect VS Code Codex extension / Antigravity IDE processes
    codex/ mod.rs home.rs auth_file.rs identity.rs usage.rs rollout.rs refresh.rs models.rs login.rs
    agy/   mod.rs keyring.rs identity.rs oauth_client.rs refresh.rs project.rs usage.rs login.rs
    relay/ mod.rs server.rs forward.rs ws.rs creds.rs endpoint.rs
    launchers/ mod.rs install.rs path_env.rs path_check.rs
  src/json_file.rs                   NEW: lock + atomic write shared by both stores
  src/store/migrations/0013_tool_snapshots.sql
  windows/hooks.nsh                  NEW: NSIS pre-uninstall → --cleanup-launchers
scripts/build-launcher.mjs           NEW (copy of build-bridge.mjs shape)
src/
  assets/fonts/JetBrainsMono[wght].woff2, OFL.txt
  styles/fonts.css
  components/ControlBar.tsx
  lib/tools.ts                       useToolsStore (overview, selected tool, accounts view)
  lib/nav.ts                         view type + helpers (Usage/Accounts/Settings)
  popover/ToolTabs.tsx, ToolHero.tsx, AgyHero.tsx
  accounts/ToolAccountRow.tsx, GroupedAccountsView.tsx, ToolSwapConfirmCard.tsx,
           AddToolAccountPanel.tsx, AccountsViewToggle.tsx
  settings/ToolsSettings.tsx
```

---

## Phase 0: Verification before code

### Task 0: Confirm the facts the build depends on

No product code. Everything here uses the logins already on this PC (the live Codex login, and the two agy accounts in `~/.agy-accounts`). Steps that need Eric say so.

**Files:**
- Modify: `docs/superpowers/research/2026-12-04-relay-spike/relay.js` (add `LOG_HEADERS=1`: log request header **names** and the `user-agent` value only)
- Create: `docs/superpowers/research/2026-12-04-relay-spike/task0-results.md`
- Create: `src-tauri/tests/fixtures/tools/codex_wham_usage.json`, `codex_models.json`, `codex_rollout_token_count.jsonl`, `agy_quota_summary.json`, `agy_load_code_assist.json` (redacted: ids → `acc-test-1`, emails → `user@example.invalid`, project → `proj-test-1`)
- Create: `src-tauri/src/tools/agy/oauth_client.rs` (constants only, decided in step 3)

- [ ] **Step 1: Header shapes through the relay.** Run `relay.js` with `MODE=pass LOG_HEADERS=1` once for Codex (`codex -c 'openai_base_url="http://127.0.0.1:<port>/backend-api/codex"' exec "reply pong"`) and once for agy (`CLOUD_CODE_URL=http://127.0.0.1:<port> agy -p "reply pong"`). Record: is there an `Origin` header on any request or on the WebSocket upgrade (expected: none); the exact agy `User-Agent` (the `os_type` and `arch` values); the loadCodeAssist request body shape (`LOG_BODY_FOR=loadCodeAssist`, redacted). Pass: both replies say pong and the results are written to `task0-results.md`. If either tool sends `Origin`, change the guard rule in Task 22 to "reject `Origin` values starting with `http`" and note it.
- [ ] **Step 2: `-c` placement.** Run `codex -c 'openai_base_url="http://127.0.0.1:9/x"' exec "hi"`, and the same with `resume --last`, `app-server --help` and `login status`. Pass: `exec` fails with a connection error to 127.0.0.1:9 (proves the flag applies when placed before the subcommand); `login status` is unaffected. Record in `task0-results.md`.
- [ ] **Step 3: agy OAuth client.** Get the client id agy uses for consumer sign-in from the link `agy acp --login` prints (start it, copy the link, kill it before signing in; the live login is untouched until sign-in completes). Find the matching secret among the `GOCSPX-` strings in `agy.exe` by refreshing `~/.agy-accounts/acct1/auth.json`'s refresh token against `https://oauth2.googleapis.com/token` with each candidate (expect one 200). Decision (spec §7): ship them as constants in `tools/agy/oauth_client.rs` (`pub const CLIENT_ID`, `pub const CLIENT_SECRET`), plus a startup check that the agy binary still contains `CLIENT_ID` (Task 18). Pass: a 200 with an `access_token`, recorded without values.
- [ ] **Step 4: Codex lock at the installed version.** Read `codex-rs/login/src/auth/storage.rs`, `storage_commit.rs` and `storage_file_windows.rs` at tag `rust-v0.173.0` (https://github.com/openai/codex/tree/rust-v0.173.0/codex-rs/login/src/auth). Confirm the outer write lock is `auth.lock` via `File::lock` (LockFileEx on Windows), that reads take no lock, and how the Windows temp + replace is done. Pass: findings recorded. If the lock differs from the corrections table above, update Task 9 before starting it.
- [ ] **Step 5: Fixtures.** Capture redacted responses with the live Codex login: `GET https://chatgpt.com/backend-api/wham/usage` and `GET https://chatgpt.com/backend-api/codex/models` (headers per spec §6.4), and one `token_count` line from the newest `~/.codex/sessions/**/rollout-*.jsonl`. With `acct1`: `POST https://daily-cloudcode-pa.googleapis.com/v1internal:loadCodeAssist` and `retrieveUserQuotaSummary` with `{"project": <id>}`. Pass: `git grep -i -E "@gmail|eyJ|ya29\.|acc-[0-9a-f]{8}" src-tauri/tests/fixtures/tools` prints nothing.
- [ ] **Step 6: Process names for the switch card (needs Eric).** Ask Eric to open VS Code with the Codex extension and one chat, and the Antigravity IDE. Then run `Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -match 'codex|antigravity' } | Select-Object Name, ExecutablePath` and record the executable names and path fragments (for example `…\.vscode\extensions\openai.chatgpt-*\bin\…\codex.exe app-server`, `Antigravity.exe`). These become the matchers in Task 32.
- [ ] **Step 7: Commit.**

```bash
git add docs/superpowers/research/2026-12-04-relay-spike src-tauri/tests/fixtures/tools src-tauri/src/tools/agy/oauth_client.rs
git commit -m "docs(research): task 0 verification results and redacted tool fixtures"
```

(`oauth_client.rs` is not compiled until Task 5 adds `mod tools`.)

---

## Phase 1: Typography

### Task 1: Light system-font hero numerals and bundled JetBrains Mono

**Files:**
- Create: `src/assets/fonts/JetBrainsMono[wght].woff2` and `src/assets/fonts/OFL.txt` (from the JetBrains Mono 2.304 release, https://github.com/JetBrains/JetBrainsMono/releases)
- Create: `src/styles/fonts.css`
- Modify: `src/styles/tokens.css` (`@theme` block ~L97-100: add tokens), `src/styles/globals.css` (L15-23 use `var(--font-sans)`; import `fonts.css`)
- Modify: `src/popover/InstrumentRow.tsx` (`HeroNumber` L233-248, `%` unit L93-103, null dash L84-89)
- Modify: `CLAUDE.md` (typography paragraph), `docs/design-system.md` (L72-86)
- Test: `src/popover/InstrumentRow.test.tsx` (create if missing), `src/styles/fonts.test.ts`

**Interfaces:**
- Produces tokens `--font-numeral: -apple-system, BlinkMacSystemFont, 'SF Pro Display', 'Segoe UI', system-ui, sans-serif` (the stack in mockup `popover-layouts.html` L22), `--weight-light: 300` and `--font-weight-light: 300`.

- [ ] **Step 1: Write failing tests**

```tsx
// InstrumentRow.test.tsx
it('draws hero numerals in the light system font with tabular figures', () => {
  render(<InstrumentColumn label="5h" utilization={42} resetsAt={null} thresholds={[75, 90]} />);
  const n = screen.getByText('42');
  expect(n.style.fontFamily).toBe('var(--font-numeral)');
  expect(n.style.fontWeight).toBe('var(--weight-light)');
  expect(n.style.fontVariantNumeric).toBe('tabular-nums');
});
it('keeps the percent unit light and in the numeral font', () => { /* same three assertions on '%' */ });
```

```ts
// fonts.test.ts: read the CSS from disk with node:fs
it('bundles JetBrains Mono with an @font-face', () => {
  const css = readFileSync('src/styles/fonts.css', 'utf8');
  expect(css).toMatch(/@font-face[^}]*font-family:\s*'JetBrains Mono'/);
  expect(css).toMatch(/url\(['"]?\.\.\/assets\/fonts\/JetBrainsMono\[wght\]\.woff2/);
  expect(existsSync('src/assets/fonts/OFL.txt')).toBe(true);
});
```

Match `InstrumentColumn`'s real props when you write the test; adapt the test, not the component.

- [ ] **Step 2: Run them.** `node node_modules/vitest/vitest.mjs run src/popover/InstrumentRow.test.tsx src/styles/fonts.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.** `fonts.css` declares `@font-face { font-family: 'JetBrains Mono'; src: url('../assets/fonts/JetBrainsMono[wght].woff2') format('woff2'); font-weight: 100 800; font-display: swap; }`. In `HeroNumber`, the unit and the dash, set `fontFamily: 'var(--font-numeral)'` and `fontWeight: 'var(--weight-light)'`, replace `fontFeatureSettings: '"tnum","ss01"'` with `fontVariantNumeric: 'tabular-nums'`, and drop the `font-[var(--weight-medium)]` class. The unit's colour becomes `var(--color-text-secondary)` (use the existing secondary-text token name in `tokens.css`). Small numerics (`--text-pct`, countdowns, `.mono`) stay mono.
- [ ] **Step 4: Run tests.** Same command plus the full suite `node node_modules/vitest/vitest.mjs run` and `node node_modules/typescript/bin/tsc --noEmit`. Expected: PASS. `UsageSummary.test.tsx` must stay green unchanged.
- [ ] **Step 5: Build check.** `node node_modules/vite/bin/vite.js build`, then `ls dist/assets | grep -i jetbrains`. Expected: one hashed `.woff2`.
- [ ] **Step 6: Visual check (needs Eric).** Start `node node_modules/vite/bin/vite.js --port 1430` and ask Eric to open http://localhost:1430/preview.html and confirm that the hero numerals are light system-font digits matching mockup `popover-layouts.html` option A, and that the small numbers are JetBrains Mono (DevTools → Computed → Rendered Fonts shows "JetBrains Mono", not Cascadia).
- [ ] **Step 7: Docs.** In `CLAUDE.md` replace the Typography line with: "System UI font for text and for the large hero numerals (light weight, tabular figures). JetBrains Mono, bundled with the app (OFL), for all small numeric data. Tight tracking, generous line-height." Mirror it in `docs/design-system.md`.
- [ ] **Step 8: Commit.** `git commit -m "feat(ui): light system-font hero numerals, bundle JetBrains Mono"`

---

## Phase 2: One control bar

There is one Tauri window (`popover`); "expanded" is the same window at 960×640 with `ExpandedReport` mounted (`src/App.tsx` L73-118). "Expand keeps your place" therefore means lifting view state into the store.

### Task 2: Navigation state in the store and the `ControlBar` component

**Files:**
- Create: `src/lib/nav.ts`, `src/components/ControlBar.tsx`
- Modify: `src/lib/store.ts` (add `view`, `setView`; `toggleViewMode` keeps `view`; the `popover_hidden` handler resets `view` to `'usage'`), `src/lib/icons.ts` (add `IconAccounts` = Lucide `Users`)
- Test: `src/components/__tests__/ControlBar.test.tsx`, `src/lib/__tests__/store.test.ts` (extend)

**Interfaces:**
- Produces `export type AppView = 'usage' | 'accounts' | 'settings'` (nav.ts).
- Produces store fields `view: AppView`, `setView(v: AppView): void`. The existing `viewMode` is unchanged.
- Produces `ControlBar(props: { identity: ReactNode; view: AppView; onView(v: AppView): void; onRefresh(): Promise<void>; refreshLabel: string; expanded: boolean; onToggleExpand(): void; onClose(): void; dragRegion?: boolean })`.

- [ ] **Step 1: Failing tests.**
  - `renders the icon cluster in the fixed order Accounts, Settings, Refresh, Expand, Close`: the `getAllByRole('button')` labels equal `['Accounts','Settings','Refresh','Expand','Close']`, and with `expanded` the fourth is `'Collapse'`.
  - `lights the icon of the open view`: with `view='accounts'`, the Accounts button has `aria-pressed="true"` and the others `"false"`.
  - `clicking a lit icon returns to usage`: `view='settings'`, click Settings, `onView` is called with `'usage'`.
  - `refresh shows busy then clears; a rejected refresh shows the error`: `onRefresh` returns a pending promise, so the button is `aria-busy="true"` and disabled; when it rejects with `'boom'`, the text `boom` appears (`role="status"`).
  - store: `toggleViewMode keeps the current view` (set `view='accounts'`, toggle twice, still `'accounts'`); `popover_hidden resets the view to usage`.
- [ ] **Step 2: Run them.** `node node_modules/vitest/vitest.mjs run src/components/__tests__/ControlBar.test.tsx src/lib/__tests__/store.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.** `ControlBar` uses `IconButton` (required `label`), with a hairline divider between Settings and Refresh (`--color-rule`), and a lit state via `aria-pressed` plus `bg-[var(--color-accent-dim)]`. Its height is `--shell-header-height`. When `dragRegion`, the bar's `onPointerDown` is `handleDragStart` from `src/lib/window-chrome.ts`.
- [ ] **Step 4: Run tests.** Same command plus `tsc --noEmit`. Expected: PASS.
- [ ] **Step 5: Commit.** `git commit -m "feat(ui): shared control bar and store-held view"`

### Task 3: The popover uses the control bar in every view

**Files:**
- Modify: `src/popover/CompactPopover.tsx` (replace local `view` state L74 with the store's `view`; replace `ChromeBar` L261-327 and `Header` L329-357 with `ControlBar`), `src/accounts/AccountsPanel.tsx` (remove its own header L47-76 and the `onBack` prop)
- Test: `src/popover/CompactPopover.test.tsx` (extend; existing size tests stay)

**Interfaces:**
- Consumes `ControlBar`, `AppView`, `useAppStore.view/setView` (Task 2).
- `AccountsPanel` props become `{}`.

- [ ] **Step 1: Failing tests** in `CompactPopover.test.tsx`:
  - `shows the same control bar on usage, accounts and settings`: for each view, the five buttons exist and there is no button named `Back`.
  - `usage identity is the active email and plan chip; clicking the email opens accounts`.
  - `accounts and settings show the view name as identity`: the text is `Accounts` / `Settings`.
  - `Esc on accounts returns to usage; Esc on usage closes`: `closeWindow` is mocked and called once only on the second Esc.
  - `refresh on usage refreshes the active account; on accounts refreshes all`: `ipc.forceRefresh` is called with `'active'` and then `'all'`.
- [ ] **Step 2: Run them.** `node node_modules/vitest/vitest.mjs run src/popover/CompactPopover.test.tsx`. Expected: the new tests FAIL.
- [ ] **Step 3: Implement.** The Esc handler goes on the popover root; it skips when `useAppStore.getState().modalStack.length > 0`, so modals keep their own Esc. Expand calls `toggleViewMode()`. Window height: keep the existing effect, with `minimal = view === 'usage' && !showingDetails`.
- [ ] **Step 4: Run tests.** The whole suite plus `tsc --noEmit`. Expected: PASS, with the four pinned size tests unchanged.
- [ ] **Step 5: Commit.** `git commit -m "feat(ui): popover views share one control bar, no Back buttons"`

### Task 4: The expanded window uses the control bar; Settings becomes a page; Expand keeps your place

**Files:**
- Modify: `src/report/ExpandedReport.tsx` (header L168-228 → `ControlBar` with `identity` = `TabBar`; remove the `settingsOpen` state and `SettingsModal` L264; when `view==='settings'`, render `<SettingsPanel>` in the content area; the Accounts icon toggles the sidebar)
- Modify: `src/accounts/AccountsSidebar.tsx` (remove the "Hide accounts" button L86-90 and the `onHide`/`hideButtonRef` props)
- Modify: `src/report/reportState.ts` only if needed. The sidebar-open state derives from `view==='accounts'`; keep the `sidebarCollapsed` key for backward compatibility, but write it from `view`.
- Delete: `src/components/modals/SettingsModal.tsx` (only if `grep -r SettingsModal src` shows no other user)
- Test: `src/report/ExpandedReport.test.tsx` (extend)

**Interfaces:**
- Consumes Task 2 and Task 3.

- [ ] **Step 1: Failing tests.**
  - `expanding from accounts opens the big window with the sidebar showing`: store `view='accounts'`, render `ExpandedReport`, then `getByRole('complementary')` (the sidebar `<aside>`) is visible.
  - `expanding from settings shows the settings page, not a dialog`: `queryByRole('dialog')` is null and the Settings heading is present.
  - `the Accounts icon toggles the sidebar and is lit while it shows`.
  - `collapse keeps the view`: `view='settings'`, click Collapse, then `toggleViewMode` is called and `view` is still `'settings'`.
  - `refresh in the big window refreshes what is on screen`: usage → `forceRefresh('active')`; accounts → `forceRefresh('all')`.
- [ ] **Step 2: Run them.** `node node_modules/vitest/vitest.mjs run src/report/ExpandedReport.test.tsx`. Expected: FAIL.
- [ ] **Step 3: Implement** as described above.
- [ ] **Step 4: Run tests.** The whole suite plus `tsc --noEmit`. Expected: PASS.
- [ ] **Step 5: Manual check (needs Eric).** The installed app must be closed for a dev run, so ask first. Then: popover → Accounts → Expand shows the big window with the sidebar; Settings → Expand shows the Settings page; Collapse returns to the same view; Esc twice closes.
- [ ] **Step 6: Commit.** `git commit -m "feat(ui): big window shares the control bar; settings is a page; expand keeps place"`

---

## Phase 3: The tool layer

### Task 5: `tools/` module, generic usage model, Claude mapping

**Files:**
- Create: `src-tauri/src/tools/mod.rs`, `tools/usage.rs`, `tools/claude.rs`
- Modify: `src-tauri/src/lib.rs` (`mod tools;`), `src-tauri/src/usage_api/client.rs` L13-21 (make `FetchOutcome` generic)
- Modify: `src-tauri/src/app_state.rs` `SnapshotOrigin` (add `CodexRollout`, `AgyCli`. Serde snake_case gives `"codex_rollout"` and `"agy_cli"`. Claude never produces them.)
- Test: inline `#[cfg(test)] mod tests` in `usage.rs` and `claude.rs`

**Interfaces:**
- Produces (mod.rs):

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ToolId { ClaudeCode, Codex, Antigravity }
impl ToolId { pub fn as_str(self) -> &'static str; pub fn display_name(self) -> &'static str /* "Claude", "Codex", "Antigravity" */ }
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, specta::Type)]
pub struct ToolSlot { pub tool: ToolId, pub slot: u32 }
#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct ToolCapabilities { pub live_switch: bool, pub local_usage_source: bool, pub warmup: bool, pub transcripts: bool, pub rotation: bool }
#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct Installed { pub version: Option<String>, pub home: Option<String>, pub program: Option<String> }
pub fn capabilities(tool: ToolId) -> ToolCapabilities  // Claude: all true; Codex: live_switch, local_usage_source; agy: live_switch
```

- Produces (usage.rs): `UsageReport { plan: Option<String>, windows: Vec<UsageWindow>, fetched_at: DateTime<Utc> /* specta String */, origin: SnapshotOrigin }` and `UsageWindow { key, group: Option<String>, label, duration_secs: Option<u64>, used_fraction: f64, resets_at: Option<DateTime<Utc>>, headline: bool }`, exactly as in spec §6.2. Also `impl UsageReport { pub fn tightest_headline(&self) -> Option<&UsageWindow> }` (the highest `used_fraction` among headline windows) and `ToolCachedUsage { report: UsageReport, account_key: String, email: String, last_error: Option<String> }`.
- Produces (usage_api): `pub enum FetchOutcome<T = UsageSnapshot> { Ok(T), Unauthorized, RateLimited(Option<Duration>), Transient(String) }`. Existing code keeps compiling unchanged.
- Produces (claude.rs): `pub fn report_from_snapshot(s: &UsageSnapshot, plan: Option<String>, origin: SnapshotOrigin) -> UsageReport`.

- [ ] **Step 1: Failing tests** (claude.rs):

```rust
#[test] fn claude_windows_map_one_to_one_in_order() {
    // snapshot: 5h 42.0 resets t1, 7d 10.0, fable 5.0, opus 3.0, sonnet 2.0, extra enabled 60.0
    let r = report_from_snapshot(&snap, Some("max".into()), SnapshotOrigin::Http);
    let keys: Vec<_> = r.windows.iter().map(|w| (w.key.as_str(), w.label.as_str(), w.headline)).collect();
    assert_eq!(keys, vec![("5h","5h",true),("7d","7d",true),("fable","Fable",true),
        ("opus","Opus",false),("sonnet","Sonnet",false),("extra","Pay-as-you-go",false)]);
    assert!((r.windows[0].used_fraction - 0.42).abs() < 1e-9);
    assert_eq!(r.windows[0].duration_secs, Some(18_000));
    assert_eq!(r.windows[1].duration_secs, Some(604_800));
}
#[test] fn absent_claude_buckets_are_skipped_not_zeroed() { /* only five_hour Some → one window */ }
#[test] fn disabled_extra_usage_is_not_a_window() {}
#[test] fn tightest_headline_ignores_non_headline_windows() { /* opus 0.99 non-headline, 5h 0.4 → 5h */ }
#[test] fn tool_ids_serialize_snake_case() { assert_eq!(serde_json::to_string(&ToolId::ClaudeCode).unwrap(), "\"claude_code\""); }
```

- [ ] **Step 2: Run them.** `cd src-tauri && CARGO_BUILD_JOBS=1 cargo test -j 1 tools::`. Expected: FAIL (does not compile).
- [ ] **Step 3: Implement** the types and the mapping. Claude utilization is a percentage (0-100), so `used_fraction = utilization / 100`.
- [ ] **Step 4: Run tests.** `CARGO_BUILD_JOBS=1 cargo test -j 1`. Expected: everything passes, including all existing `poll_loop` tests unchanged.
- [ ] **Step 5: Commit.** `git commit -m "feat(tools): tool ids, generic usage report, mapping for the existing pipeline"`

### Task 6: `ToolRuntime`, `ToolSettings`, and the overview IPC

**Files:**
- Create: `src-tauri/src/tools/runtime.rs`, `tools/overview.rs`
- Modify: `src-tauri/src/app_state.rs` (`pub tools: Arc<crate::tools::runtime::ToolRuntime>`), `src-tauri/src/lib.rs` (construct it; register `get_tools_overview`, `get_tool_settings`, `update_tool_settings` in **both** lists), `src-tauri/src/commands.rs` (three commands), `src-tauri/src/store/queries.rs` (`load_tool_settings` / `save_tool_settings` under settings key `'tool_settings'`)
- Create: `src/lib/tools.ts` (`useToolsStore`)
- Test: `tools/overview.rs` tests, `queries.rs` tests, `src/lib/__tests__/tools.test.ts`

**Interfaces:**
- Produces:

```rust
pub struct ToolRuntime {
    pub accounts: crate::tools::accounts::ToolAccountManager,     // Task 7 (construct with data_dir)
    pub installed: RwLock<HashMap<ToolId, Installed>>,
    pub usage: RwLock<HashMap<ToolSlot, ToolCachedUsage>>,
    pub backoff: RwLock<HashMap<ToolSlot, crate::app_state::BackoffState>>,
    pub schedule: RwLock<HashMap<ToolSlot, crate::app_state::ScheduleState>>,
    pub active: RwLock<HashMap<ToolId, u32>>,                      // derived each tick (T1); a cache, never persisted
    pub unmanaged_live: RwLock<HashMap<ToolId, String>>,           // email of a live login matching no account
    pub settings: RwLock<ToolSettings>,
    pub change_lock: tokio::sync::Mutex<()>,
    pub force_refresh: tokio::sync::Notify,
}
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)] #[serde(default)]
pub struct ToolSettings {
    pub codex_poll_secs: u64,            // default 300, bounds 120..=3600
    pub agy_poll_secs: u64,              // default 300, bounds 300..=3600 (no faster than agy itself)
    pub live_switching: Vec<ToolId>,     // opted-in tools (Codex/Antigravity only)
    pub tray_shows: TraySource,          // Task 34; default ClaudeCode
    pub relay_last_port: Option<u16>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")] pub enum TraySource { #[default] ClaudeCode, Codex, Antigravity, Tightest }

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct ToolOverview { pub tool: ToolId, pub visible: bool, pub installed: Option<Installed>,
    pub capabilities: ToolCapabilities, pub active_slot: Option<u32>, pub accounts: Vec<ToolAccountView>,
    pub unmanaged_live_email: Option<String>, pub switching_blocked: Option<String> }
#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct ToolAccountView { pub tool: ToolId, pub slot: u32, pub email: String, pub label: Option<String>,
    pub plan: Option<String>, pub is_active: bool, pub usage: Option<ToolCachedUsage>, pub last_error: Option<String> }
pub fn build_overview(state: &AppState) -> Vec<ToolOverview>   // always ClaudeCode first, then Codex, Antigravity
```

- Claude's `ToolOverview` comes from the existing `state.accounts.list()`, `state.active_slot` and `state.cached_usage_by_slot` via `report_from_snapshot`. Claude is always `visible: true` in stage one.
- Commands: `get_tools_overview() -> Vec<ToolOverview>`, `get_tool_settings() -> ToolSettings`, `update_tool_settings(s: ToolSettings) -> ()` (validates bounds, saves, notifies `tools.force_refresh`).
- Frontend: `useToolsStore` = `{ overview: ToolOverview[]; selectedTool: ToolId; accountsView: 'tabs' | 'grouped'; load(): Promise<void>; select(t: ToolId): void; setAccountsView(v): void }`. `selectedTool` and `accountsView` persist in localStorage keys `tool-tab-v1` and `accounts-view-v1`. `visibleTools()` returns the tools with `visible`.

- [ ] **Step 1: Failing tests.**
  - Rust `overview_for_a_claude_only_install_has_one_visible_tool`: an empty `tool-accounts.json` and an installed Codex give `visible == [ClaudeCode]`, with Codex `visible: false` but `installed: Some`.
  - `a_live_codex_login_without_accounts_makes_codex_visible`: `unmanaged_live[Codex] = "x"` gives Codex `visible: true`.
  - `saving_settings_keeps_tool_settings`: `save_tool_settings`, then `save_settings(&Settings::default())`, then `load_tool_settings`, which still returns the saved `live_switching`.
  - `tool_settings_absent_loads_defaults`.
  - `update_tool_settings_rejects_agy_poll_below_300`.
  - Vitest `tools.test.ts`: `remembers the selected tool across reloads`; `falls back to claude_code when the remembered tool is no longer visible`.
- [ ] **Step 2: Run them.** `CARGO_BUILD_JOBS=1 cargo test -j 1 tools::overview store::queries` and `node node_modules/vitest/vitest.mjs run src/lib/__tests__/tools.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.** `ToolAccountManager` is only a constructor stub returning empty lists until Task 7. The poll loop is not wired yet.
- [ ] **Step 4: Regenerate bindings.** `cd src-tauri && CARGO_BUILD_JOBS=1 cargo run -j 1` (it exits at the DB lock if the installed app runs, after exporting). Check that `git diff --stat src/lib/generated/bindings.ts` shows `getToolsOverview`.
- [ ] **Step 5: Run all tests.** `cargo test`, `vitest run`, `tsc --noEmit`. Expected: PASS.
- [ ] **Step 6: Commit.** `git commit -m "feat(tools): tool runtime, separate tool settings, overview command"`

---

## Phase 4: Storage

### Task 7: `tool-accounts.json`

**Files:**
- Create: `src-tauri/src/json_file.rs` (moved out of `auth/accounts/store.rs`: `acquire_lock(dir, lock_name) -> Result<FileLock>`, `atomic_write(dir, file_name, payload: &str) -> Result<()>` (temp + `restrict_permissions` + rename), `load_or_backup<T: DeserializeOwned + Default>(dir, file_name) -> Result<T>`)
- Modify: `src-tauri/src/auth/accounts/store.rs` (`acquire_lock`, `load`, `save` delegate to `json_file`; public signatures unchanged; `AccountsLock` wraps `FileLock`)
- Create: `src-tauri/src/tools/accounts.rs`
- Test: existing `auth/accounts/store.rs` tests (unchanged) + new tests in `tools/accounts.rs`

**Interfaces:**
- Produces:

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]              // NOT specta::Type: credentials never cross IPC
pub struct ToolAccount {
    pub tool: ToolId, pub slot: u32,
    pub identity_key: String,     // Codex: chatgpt account id. agy: "<lowercased email>|<auth_method>"
    pub email: String, pub label: Option<String>, pub plan: Option<String>,
    pub credential: serde_json::Value,   // Codex: the whole auth.json document. agy: the whole keyring blob
    pub token_expires_at: Option<DateTime<Utc>>,
    #[serde(default)] pub project_id: Option<String>,             // agy only
    #[serde(default)] pub project_checked_at: Option<DateTime<Utc>>,
    pub added_at: DateTime<Utc>, pub last_seen_active: Option<DateTime<Utc>>,
}
impl ToolAccount { pub fn account_key(&self) -> String /* "codex:<identity_key>" */; pub fn view(&self, is_active: bool, usage: Option<ToolCachedUsage>) -> ToolAccountView }
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ToolAccountsStore { pub schema_version: u32, pub accounts: Vec<ToolAccount> }
pub struct ToolAccountManager { pub data_dir: PathBuf }
impl ToolAccountManager {
    pub fn list(&self, tool: ToolId) -> Result<Vec<ToolAccount>>;
    pub fn get(&self, tool: ToolId, slot: u32) -> Result<Option<ToolAccount>>;
    pub fn find_by_identity(&self, tool: ToolId, key: &str) -> Result<Option<ToolAccount>>;
    /// Insert or update by (tool, identity_key). Returns the slot. Slots are per tool, starting at 1.
    pub fn upsert(&self, acc: NewToolAccount) -> Result<u32>;
    pub fn update<F: FnOnce(&mut ToolAccount)>(&self, tool: ToolId, slot: u32, f: F) -> Result<bool>;
    pub fn remove(&self, tool: ToolId, slot: u32) -> Result<()>;
    pub fn set_label(&self, tool: ToolId, slot: u32, label: Option<String>) -> Result<()>; // "" → None
}
pub struct NewToolAccount { pub tool: ToolId, pub identity_key: String, pub email: String, pub plan: Option<String>,
    pub credential: serde_json::Value, pub token_expires_at: Option<DateTime<Utc>>, pub project_id: Option<String> }
```

- The file is `tool-accounts.json` and the lock is `.tool-accounts.lock`. Every mutating method holds the lock for its read-modify-write.

- [ ] **Step 1: Failing tests** (tempdir):
  - `slots_are_per_tool`: add Codex A and B and agy C, giving Codex slots 1 and 2 and agy slot 1.
  - `upsert_with_known_identity_updates_in_place` (this is also Re-authenticate): same `identity_key` with a new credential keeps the slot and replaces the credential, and `added_at` is unchanged.
  - `tool_accounts_never_touch_accounts_json`: write an `accounts.json` with fixed bytes, run every manager op, and the bytes are identical.
  - `a_corrupt_file_is_backed_up_and_starts_empty`: the `tool-accounts.json.corrupt-*` file exists.
  - `remove_then_add_does_not_reuse_a_lower_slot_while_others_exist` (`next_slot = max + 1`, the same rule as Claude).
  - `blank_label_clears_it`.
  - `the_file_is_0600_on_unix` (`#[cfg(unix)]`).
  - `tool_account_view_never_serializes_a_credential`: `serde_json::to_string(&acc.view(..))` contains neither `"credential"` nor any token value.
- [ ] **Step 2: Run them.** `CARGO_BUILD_JOBS=1 cargo test -j 1 tools::accounts auth::accounts`. Expected: the new tests FAIL; the old ones PASS.
- [ ] **Step 3: Implement** the `json_file` extraction first. Run `auth::accounts` tests, which must PASS unchanged. Then build `tools/accounts.rs` on it.
- [ ] **Step 4: Run tests.** `CARGO_BUILD_JOBS=1 cargo test -j 1`. Expected: PASS.
- [ ] **Step 5: Commit.** `git commit -m "feat(tools): separate tool-accounts.json store on shared lock and atomic-write helpers"`

### Task 8: Migration 0013, the `tool_snapshots` table

**Files:**
- Create: `src-tauri/src/store/migrations/0013_tool_snapshots.sql`
- Modify: `src-tauri/src/store/schema.sql` (same `CREATE TABLE IF NOT EXISTS`), `src-tauri/src/store/mod.rs` (stamp `13` at ~L121 and ~L206; doc comment at L114; `if current < 13 { execute_batch(include_str!(…0013…)) }`), `src-tauri/src/store/queries.rs`
- Modify: the existing tests asserting 12 (`fresh_database_is_stamped_at_version_12` L704 and the assertion at L772): rename to `…_13` and assert 13. These are the only test edits allowed in this task.
- Test: `store/mod.rs`, `store/queries.rs`, `commands.rs` tests

SQL:

```sql
CREATE TABLE IF NOT EXISTS tool_snapshots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    tool TEXT NOT NULL,
    account_key TEXT NOT NULL,
    fetched_at INTEGER NOT NULL,
    payload_json TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_tool_snapshots_account_time ON tool_snapshots(account_key, fetched_at DESC);
```

**Interfaces:**
- Produces `Db::insert_tool_snapshot(&self, tool: ToolId, account_key: &str, report: &UsageReport) -> Result<()>`, `Db::latest_tool_snapshot(&self, account_key: &str) -> Result<Option<UsageReport>>` (a corrupt payload gives `Ok(None)`), `Db::prune_tool_snapshots(&self, keep_per_account: u32) -> Result<usize>` (called next to `prune_snapshots(50)` in `lib.rs` ~L376 with 50), and `Db::delete_tool_snapshots(&self, account_key: &str) -> Result<()>`.
- Notification state for tools reuses `notification_state` with `account_id = account_key` (Task 33). No schema change is needed for it.

- [ ] **Step 1: Failing tests.**
  - `fresh_database_is_stamped_at_version_13`.
  - `a_v12_database_gains_tool_snapshots_and_stamps_13`: build v12 with the existing helper pattern used by `migration_0012_adds_…`, run `migrate`, and the table exists.
  - `tool_snapshot_round_trips`.
  - `prune_tool_snapshots_keeps_the_newest_per_account`.
  - `reconcile_leaves_tool_snapshots_alone` (commands.rs test): insert a tool snapshot, run `reconcile_sqlite_mirror` with an empty `accounts.json`, and the tool row is still there.
- [ ] **Step 2: Run them.** `CARGO_BUILD_JOBS=1 cargo test -j 1 store:: commands::tests`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run tests.** `CARGO_BUILD_JOBS=1 cargo test -j 1`. Expected: PASS.
- [ ] **Step 5: Commit.** `git commit -m "feat(store): migration 0013 adds tool_snapshots, schema version 13"`

---

## Phase 5: Codex adapter

All Codex modules live under `src-tauri/src/tools/codex/`. `CodexBackend` implements `AccountBackend` (defined in this phase in `tools/mod.rs`):

```rust
#[async_trait::async_trait]
pub trait AccountBackend: Send + Sync {
    fn tool(&self) -> ToolId;
    fn detect(&self) -> Option<Installed>;
    /// The login the CLI would use right now.
    async fn read_live(&self) -> anyhow::Result<Option<LiveLogin>>;
    fn identity(&self, credential: &serde_json::Value) -> anyhow::Result<ToolIdentity>;
    /// Write `credential` as the live login and capture the outgoing one into its account. Two-step with rollback.
    async fn swap_live(&self, accounts: &ToolAccountManager, target: &ToolAccount) -> Result<(), ToolSwapError>;
    /// Access token for usage calls, honouring T2 (never refresh Codex's live account).
    async fn usage_token(&self, accounts: &ToolAccountManager, acc: &ToolAccount, is_active: bool) -> anyhow::Result<UsageToken>;
    async fn fetch_usage(&self, acc: &ToolAccount, token: &UsageToken) -> FetchOutcome<UsageReport>;
    /// Why switching is impossible right now, if it is (e.g. Codex keyring store).
    fn switching_blocked(&self) -> Option<String>;
}
pub struct LiveLogin { pub identity: ToolIdentity, pub credential: serde_json::Value }
pub struct ToolIdentity { pub key: String, pub email: String, pub plan: Option<String> }
pub enum UsageToken { Bearer { token: crate::secret::Secret, account_id: Option<String> }, LocalOnly }
#[derive(Debug, thiserror::Error)] pub enum ToolSwapError { NotFound, Blocked(String), CredentialWriteFailed(String), Critical(String), Other(#[from] anyhow::Error) }
```

`Secret` (existing, `providers/gitlab_bridge/secret.rs`) is reused so tokens never print in `Debug`. Move it to `src-tauri/src/secret.rs` and re-export it from the old path so the GitLab bridge compiles unchanged.

### Task 9: Codex home, `auth.json` IO, store mode, lock

**Files:** Create `tools/codex/mod.rs`, `home.rs`, `auth_file.rs`. Modify `src-tauri/Cargo.toml` (`toml`, using the version in `Cargo.lock`, found with `cargo tree -i toml`).

**Interfaces:**
- `home::codex_home() -> Option<PathBuf>`: `$CODEX_HOME` if set and non-empty, else `~/.codex`.
- `auth_file::read(home: &Path) -> Result<Option<serde_json::Value>>` (`None` when the file is absent).
- `auth_file::store_mode(home: &Path) -> StoreMode` with `enum StoreMode { File, Keyring, Auto, Ephemeral, Unreadable }`. It reads `cli_auth_credentials_store` from `config.toml`; missing means `File`.
- `auth_file::with_lock<T>(home: &Path, timeout: Duration, f: impl FnOnce() -> Result<T>) -> Result<T>`: exclusive lock on `home/auth.lock` (created if missing, never truncated), retried every 50 ms up to `timeout` (5 s). On timeout: `Err("Codex is busy writing its login; try again")`.
- `auth_file::write_atomic(home: &Path, doc: &serde_json::Value) -> Result<()>`: pretty JSON, a temp file in the same directory, flush + `sync_all`, then rename over `auth.json`; mode 0600 on Unix.

- [ ] **Step 1: Failing tests** (tempdir as CODEX_HOME):
  - `codex_home_prefers_the_env_var`.
  - `missing_config_means_file_store`; `keyring_and_auto_are_detected` (TOML fixtures).
  - `write_atomic_preserves_unknown_fields` (round-trip of a doc with `oauth_provenance`, `login_owner_id`).
  - `with_lock_waits_for_a_held_lock_then_runs`: another thread holds `auth.lock` via `fs2` for 300 ms, and the closure runs after it is released.
  - `with_lock_times_out`: held for 1 s with a timeout of 200 ms, so the error mentions "busy".
- [ ] **Step 2: Run them.** `CARGO_BUILD_JOBS=1 cargo test -j 1 tools::codex`. Expected: FAIL.
- [ ] **Step 3: Implement.** Use `fs2::FileExt::try_lock_exclusive` (LockFileEx on Windows, the same mechanism as std's `File::lock`).
- [ ] **Step 4: Run tests.** Expected: PASS.
- [ ] **Step 5: Commit.** `git commit -m "feat(codex): auth.json IO under the CLI's own write lock"`

### Task 10: Codex identity and token expiry

**Files:** Create `tools/codex/identity.rs`.

**Interfaces:**
- `identity::from_auth(doc: &Value) -> Result<ToolIdentity>`. `key` is `tokens.account_id`, falling back to the id_token claim `https://api.openai.com/auth`.`chatgpt_account_id`. `email` is the id_token `email` claim. `plan` is the claim's `chatgpt_plan_type`. It errors when `auth_mode` is not `"chatgpt"` (API-key logins are out of scope).
- `identity::access_expiry(doc: &Value) -> Option<DateTime<Utc>>`, from the `access_token` JWT `exp`.
- JWT payload decode: base64url without verification (the same approach as `auth/account_identity.rs`; reuse its decoder if one exists, `grep -n "fn decode" src-tauri/src/auth`).

- [ ] **Step 1: Failing tests** built with a helper `fake_jwt(claims: Value) -> String`:
  - `identity_comes_from_tokens_account_id_and_id_token`.
  - `two_workspaces_of_one_email_are_two_identities`.
  - `api_key_login_is_rejected`.
  - `expiry_reads_exp`.
  - `garbage_token_gives_no_expiry_not_a_panic`.
- [ ] **Step 2: Run, fail.** **Step 3: Implement.** **Step 4: Run, pass.** (`cargo test -j 1 tools::codex::identity`)
- [ ] **Step 5: Commit.** `git commit -m "feat(codex): identity and expiry from the login document"`

### Task 11: Codex usage (`wham/usage`) and the rollout fallback

**Files:** Create `tools/codex/usage.rs`, `tools/codex/rollout.rs`. Test against fixtures `codex_wham_usage.json` and `codex_rollout_token_count.jsonl` (Task 0).

**Interfaces:**
- `usage::fetch(http: &reqwest::Client, base: &str, token: &Secret, account_id: &str, cli_version: &str) -> FetchOutcome<UsageReport>`. It sends `GET {base}/backend-api/wham/usage` (`base` defaults to `https://chatgpt.com`; tests pass a mockito URL) with headers `Authorization: Bearer`, `chatgpt-account-id`, `User-Agent: codex_cli_rs/<cli_version>` and `originator: codex_cli_rs`. Status mapping copies `usage_api/client.rs`: 401 and 403 become `Unauthorized`; 429 becomes `RateLimited(retry-after)`; anything else becomes `Transient`. Never log the body.
- `usage::report_from_wham(v: &Value, now: DateTime<Utc>) -> Result<UsageReport>`:
  - `primary_window` becomes `{key:"5h", label:"5h"}` and `secondary_window` becomes `{key:"wk", label:"wk"}`, both with `headline: true`;
  - `duration_secs` comes from the window's seconds field, `used_fraction` is `used_percent / 100` and `resets_at` is `now + reset_after_seconds`;
  - `plan` is `plan_type`;
  - the key comes from the duration when it differs: 18000 → `"5h"`, 604800 → `"wk"`, any other value → `"<n>h"`;
  - a missing window is skipped.
- `rollout::latest_rate_limits(sessions_dir: &Path, since: DateTime<Utc>) -> Option<UsageReport>`. It takes the newest `rollout-*.jsonl` by mtime (walking `sessions/YYYY/MM/DD`), reads the last `token_count` event with `rate_limits` (read from the end; cap 4 MiB), maps it with the same windows, and sets `origin: SnapshotOrigin::CodexRollout`. It returns `None` if the event is older than `since`.

- [ ] **Step 1: Failing tests:**
  - `wham_fixture_maps_to_5h_and_wk`, asserting the exact fractions from the fixture.
  - `a_free_plan_without_a_secondary_window_has_one_window`.
  - `fetch_sends_the_cli_headers` (mockito `.match_header` for all four headers).
  - `fetch_maps_401_429_500`.
  - `rollout_fixture_gives_the_same_windows`.
  - `rollout_older_than_since_is_ignored`.
  - `no_sessions_dir_is_none`.
- [ ] **Step 2: Run, fail.** **Step 3: Implement.** **Step 4: Run, pass.** (`cargo test -j 1 tools::codex`)
- [ ] **Step 5: Commit.** `git commit -m "feat(codex): usage from wham/usage with rollout fallback"`

### Task 12: Codex refresh for inactive accounts

**Files:** Create `tools/codex/refresh.rs`.

**Interfaces:**
- `refresh::refresh_if_due(http: &reqwest::Client, token_url: &str, acc: &ToolAccount, now: DateTime<Utc>) -> Result<Option<Value>>`. It returns the updated `auth.json` document when a refresh happened and `None` when the token is still valid for more than 5 minutes. The request is `POST {token_url}` (default `https://auth.openai.com/oauth/token`) with JSON `{"grant_type":"refresh_token","client_id":"app_EMoamEEZ73f0CkXaXp7hrann","refresh_token":…}`. The response's `id_token`, `access_token` and `refresh_token` replace `tokens.*` (a missing `refresh_token` keeps the old one), and `last_refresh` becomes `now` (RFC 3339). Errors: `refresh_token_reused` or `invalid_grant` → `Err(ReauthRequired)`.
- The caller saves via `ToolAccountManager::update` in the same lock scope it read under (Task 13). **The caller never passes the live account** (T2).

- [ ] **Step 1: Failing tests:**
  - `not_due_means_no_request` (mockito `.expect(0)`).
  - `due_refreshes_and_rotates_the_pair`.
  - `missing_new_refresh_token_keeps_the_old`.
  - `reuse_error_maps_to_reauth_required`.
  - `request_body_is_json_with_the_codex_client_id`.
- [ ] **Step 2-4:** run (fail), implement, run (pass). Command: `cargo test -j 1 tools::codex::refresh`.
- [ ] **Step 5: Commit.** `git commit -m "feat(codex): refresh inactive accounts with rotation"`

### Task 13: The tool poll loop (Codex first)

**Files:**
- Create: `tools/poll.rs`
- Modify: `src-tauri/src/poll_loop.rs` (make `seed_schedules`, `stagger_gap`, `backoff_for_429` and `earliest_deadline` generic over the key `K: Copy + Eq + Hash + Ord`; existing callers infer `u32` and existing tests stay unchanged), `src-tauri/src/lib.rs` (spawn `tools::poll::spawn` next to `poll_loop::spawn` ~L640)
- Modify: `tools/codex/mod.rs` (`CodexBackend` implements `AccountBackend`)

**Interfaces:**
- `tools::poll::spawn(handle: AppHandle, state: Arc<AppState>)`. Each round, for each backend in `[Codex, Antigravity]` whose `detect()` or accounts are present:
  1. `read_live()`, then derive active = the account with `identity_key == live.key`, then set `tools.active[tool]` and `last_seen_active`; a live login with no match sets `tools.unmanaged_live[tool] = email` and emits `unmanaged_active_account {tool, email}` once per change.
  2. Reconcile the schedule (`seed_schedules` with `ToolSlot` keys, the active slot first; interval from `ToolSettings`, gap 30 s).
  3. Pick a due slot not in backoff.
  4. `usage_token`, then `fetch_usage`. `UsageToken::LocalOnly` (the active Codex token has expired) uses `rollout::latest_rate_limits`.
  5. Apply the outcome. `Ok` caches the result in `tools.usage`, calls `db.insert_tool_snapshot`, and emits `tool_usage_updated {tool, slot, usage: ToolCachedUsage}`; when the slot is active it also calls `notifier::evaluate_windows` (Task 33) and `tray::refresh_from_state` (Task 34; a no-op stub until then). `Unauthorized` sets `AuthFailure` backoff (30 min) and `last_error = "auth_required"`, and emits `tool_auth_required {tool, slot}`. `RateLimited` uses `backoff_for_429`. `Transient` sets `last_error` and keeps the old report.
  6. `detect()` re-runs every 10 minutes and fills `tools.installed`.
- Usage cache hydration at start: `latest_tool_snapshot` per account, with `last_error` cleared (the same rule as `poll_loop::hydrated_caches`).
- Events go through one helper, `tools::poll::emit_overview(&handle, &state)` (`tool_accounts_changed: Vec<ToolOverview>`), which is called after any account change.

- [ ] **Step 1: Failing tests.** Make the loop's single step a pure-ish function `async fn tick_once(state: &AppState, backends: &[Arc<dyn AccountBackend>], now) -> Vec<ToolEvent>`, and test it with a `FakeBackend`:
  - `active_is_derived_from_the_live_login_each_tick` (change the fake's live key between ticks and watch active follow).
  - `an_unmatched_live_login_is_reported_once`.
  - `the_active_codex_account_is_never_refreshed`: the fake records `usage_token(is_active=true)` calls and the refresh counter stays 0.
  - `unauthorized_backs_off_for_30_minutes_and_a_user_refresh_lifts_it`.
  - `a_429_with_retry_after_is_not_lifted_by_user_refresh`.
  - `seed_schedules_generic_keeps_u32_behaviour` (one call with `u32`, mirroring an existing test).
- [ ] **Step 2: Run, fail.** `cargo test -j 1 tools::poll poll_loop::`.
- [ ] **Step 3: Implement.** Use `tokio::select!` on the sleep and `tools.force_refresh`, as `poll_loop.rs` L195-210 does.
- [ ] **Step 4: Run, pass.** Run all of `cargo test -j 1`.
- [ ] **Step 5: Live check (no Eric needed).** Run the dev app only if the installed app is closed; otherwise ask Eric. With the live Codex login and no stored account, the log shows `tool=codex unmanaged` and no fetch. Record the log line.
- [ ] **Step 6: Commit.** `git commit -m "feat(tools): tool poll loop with derived active account and backoff"`

### Task 14: Codex swap, account IPC, events

**Files:**
- Create: `tools/swap.rs`
- Modify: `tools/codex/mod.rs` (`swap_live`), `commands.rs` + both lists in `lib.rs`

**Interfaces:**
- `CodexBackend::swap_live`, all inside `auth_file::with_lock(home, 5 s)`:
  1. Read the live `auth.json`.
  2. If its identity matches a stored account other than the target, write the live doc into that account (it holds Codex's latest rotation).
  3. Write the target's credential with `write_atomic`.
  4. Re-read the file and check that its identity is the target's; on mismatch or a write error, restore the step-1 doc. If the restore also fails, return `Critical`.

  When `switching_blocked()` is `Some`, return `Blocked`.
- Before the swap, refresh the target if `token_expires_at <= now + 2 min` (the same rule as `perform_account_swap`, `commands.rs` ~L930).
- `tools::swap::swap_tool_account(state, tool, slot) -> Result<ToolSwapReport, String>` holds `tools.change_lock`, calls the backend, sets `tools.active[tool]`, re-seeds that tool's schedule with the new active first, lifts that tool's auth backoffs, calls `relay.on_swap(tool)` (a no-op until Task 24), arms the agy guardian (Task 20), and emits `tool_swap_completed {tool, slot}` + `tool_accounts_changed`.
- `ToolSwapReport { tool: ToolId, new_active_slot: u32, live_switching: bool, ide_processes: Vec<String> }` (`ide_processes` is filled in Task 32).
- Commands (register in both lists):
  - `swap_tool_account(tool: ToolId, slot: u32) -> ToolSwapReport`
  - `remove_tool_account(tool, slot) -> ()`: refuses the active account with the message "Switch to another account first"; deletes `tool_snapshots` rows for its key; never touches the live login
  - `set_tool_account_label(tool, slot, label: Option<String>) -> ()`
  - `refresh_tool_usage(tool: ToolId, scope: RefreshScope) -> ()`: reuses the `RefreshScope` enum from `force_refresh`; `Active` sets that tool's active `next_poll_at = now`, and `All` re-seeds with a 5 s gap; it lifts auth backoffs
  - `add_tool_account_from_live(tool) -> u32`: imports the live login, which is what the unmanaged banner's "Add to accounts" does

- [ ] **Step 1: Failing tests** (tempdir CODEX_HOME, fake JWTs):
  - `swap_writes_the_target_and_captures_the_outgoing_live_doc`.
  - `swap_captures_the_auth_json_written_while_waiting_for_the_lock`: hold `auth.lock`, rewrite the live doc with new tokens, release, and the outgoing account holds the new tokens (Review Focus 3).
  - `swap_rolls_back_when_the_write_fails`: make `auth.json` read-only after the read step through a test hook `CodexBackend { fail_write_for_test }`.
  - `swap_is_blocked_for_keyring_store`.
  - `remove_refuses_the_active_account`.
  - `a_removed_account_never_calls_logout`: assert that no process is spawned by `remove` (the backend has no process runner at all; the test asserts the `auth.json` bytes are unchanged).
- [ ] **Step 2: Run, fail.** `cargo test -j 1 tools::swap tools::codex`.
- [ ] **Step 3: Implement.** Regenerate bindings with `cargo run -j 1`.
- [ ] **Step 4: Run, pass.** Run all of `cargo test -j 1`.
- [ ] **Step 5: Live check (needs Eric).** Eric needs two Codex accounts. If the second account is not stored yet, do this after Task 16. Switch with `swap_tool_account` from the dev app's DevTools console (`window.__TAURI__.core.invoke('swap_tool_account', {tool:'codex', slot:2})`), then run `codex login status` in a new terminal. Expected: it shows account 2. Switch back. Expected: account 1 works, with no re-login.
- [ ] **Step 6: Commit.** `git commit -m "feat(codex): two-step swap under the CLI lock, account commands"`

### Task 15: Codex model preflight

**Files:** Create `tools/codex/models.rs`. Modify `commands.rs` + lists (`preflight_tool_swap`).

**Interfaces:**
- `models::fetch(http, base, token: &Secret, account_id, cli_version) -> Result<Vec<String>>`: `GET {base}/backend-api/codex/models` with the usage headers; it parses the fixture shape (`codex_models.json`) into model slugs.
- `models::models_in_use(home: &Path, now) -> Vec<String>`: `model` from `config.toml` plus `SELECT DISTINCT model FROM threads WHERE updated_at >= ?1 AND archived = 0 AND model IS NOT NULL` from `home/state_5.sqlite`, opened with `OpenFlags::SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_NO_MUTEX` and `?1 = now - 3600` (unix seconds; the column holds integer seconds, verified on 2026-12-04). A missing or locked database yields only the config model and is never an error.
- `preflight_tool_swap(tool, slot) -> SwapPreflight { current_email: Option<String>, target_email: String, live_switching: bool, model_warning: Option<String>, ide_processes: Vec<String> }`. For Codex: `model_warning = Some(format!("{plan} can't use {model} — running sessions on that model will fail their next turn"))` for the first in-use model missing from the target's list. agy: `None`. A failure to fetch the models list gives `None` plus a log line (it never blocks the switch).

- [ ] **Step 1: Failing tests:**
  - `models_fixture_parses_to_slugs`.
  - `models_in_use_reads_config_and_recent_threads` (build a temp `state_5.sqlite` with the `threads` columns `id, model, updated_at, archived`).
  - `old_or_archived_threads_are_ignored`.
  - `missing_state_db_is_not_an_error`.
  - `warning_names_the_plan_and_the_model` (`"Free can't use gpt-6.2-sol"`, plan capitalised from `free`).
- [ ] **Step 2-4:** fail, implement, pass. `cargo test -j 1 tools::codex::models`.
- [ ] **Step 5: Commit.** `git commit -m "feat(codex): warn before switching to a plan without the model in use"`

### Task 16: Add a Codex account

**Files:** Create `tools/codex/login.rs`, `tools/add_flow.rs`. Modify `commands.rs` + lists.

**Interfaces:**
- `AddFlowRegistry` (in `ToolRuntime`): `begin(tool) -> AddFlowStarted { flow_id: String, sign_in_url: Option<String>, user_code: Option<String> }` and `cancel(flow_id)`. Completion emits `tool_add_account_complete {tool, slot, updated: bool}` or `tool_add_account_error {tool, message}`. Only one flow per tool runs at a time; a second `begin` cancels the first.
- `codex::login::run(program: &ProgramSpec, use_device_code: bool, temp: TempDir) -> impl Stream<Item = LoginEvent>`. It spawns the resolved real Codex (`ProgramSpec` from Task 26's resolver: program plus prefix args) with `login` (or `login --device-auth`) and `-c cli_auth_credentials_store=file`, env `CODEX_HOME=<temp>`, stdin null and stdout/stderr piped. It parses the first `https://auth.openai.com/…` URL (and the device `user_code` if present) into `LoginEvent::Url`, waits for exit, then reads `<temp>/auth.json` and upserts by identity. It deletes the temp dir without running `codex logout`. If stderr contains "address already in use" or "1455", it reports `LoginEvent::PortBusy` and the message "Another Codex sign-in is running. Close it, or use Sign in with a code."
- Commands: `begin_tool_add_account(tool: ToolId, method: AddMethod) -> AddFlowStarted` (`AddMethod::{Browser, DeviceCode}`), `cancel_tool_add_account(flow_id: String) -> ()`.

- [ ] **Step 1: Failing tests.** Use a fake program: `tests/fixtures/tools/fake_codex.cmd` / `.sh` that prints a URL, writes a fixture `auth.json` into `%CODEX_HOME%` and exits 0.
  - `login_reports_the_url_then_imports`.
  - `a_known_account_is_updated_not_duplicated`.
  - `the_temp_home_is_deleted`.
  - `port_busy_is_reported_with_the_code_flow_hint`.
  - `the_main_codex_home_is_untouched` (point `CODEX_HOME` of the test process elsewhere and compare its bytes).
- [ ] **Step 2-4:** fail, implement, pass. `cargo test -j 1 tools::codex::login tools::add_flow`.
- [ ] **Step 5: Live check (needs Eric).** Ask Eric to sign in with a second Codex account (a Team workspace or another ChatGPT account) when the browser opens. Run from DevTools: `invoke('begin_tool_add_account', {tool:'codex', method:'browser'})`. Pass when `get_tools_overview` lists two Codex accounts and `codex login status` in a normal terminal still shows the original account. Also try `method:'device_code'` once. The spec marks it untested, so record what Codex prints.
- [ ] **Step 6: Commit.** `git commit -m "feat(codex): add account through a temporary CODEX_HOME sign-in"`

---

## Phase 6: Antigravity adapter

All under `src-tauri/src/tools/agy/`. `AgyBackend` implements `AccountBackend`.

### Task 17: The agy keyring entry

**Files:** Create `tools/agy/keyring.rs`. Modify `src-tauri/Cargo.toml` (windows-sys feature `Win32_Security_Credentials`).

**Interfaces:**
- `keyring::decode(secret: &str) -> Result<Value>` accepts plain JSON or `go-keyring-base64:` + base64 on every platform. `keyring::encode(blob: &Value, platform: Platform) -> String` produces plain compact JSON on Windows and the prefixed base64 on macOS (go-keyring's own rule, `agy_acct.py::encode_keyring_secret`).
- `keyring::read_live() -> Result<Option<Value>>` / `keyring::write_live(blob: &Value) -> Result<()>`.
  - Windows: `CredReadW` / `CredWriteW` with target `gemini:antigravity`, `Type = CRED_TYPE_GENERIC`, `UserName = "antigravity"`, `Persist = CRED_PERSIST_LOCAL_MACHINE`, blob = UTF-8 bytes (the same as `agy_acct.py` L200-270).
  - macOS: `security find-generic-password -s gemini -a antigravity -w` / `security -i` with `add-generic-password -U -A -s gemini -a antigravity -w "<escaped>"` on stdin (never argv). This is written now and verified in Task 36.
- A test seam: `trait KeyringIo { fn read(&self) -> Result<Option<String>>; fn write(&self, s: &str) -> Result<()> }` with `SystemKeyring` and `MemoryKeyring`. `AgyBackend` holds `Arc<dyn KeyringIo>`.

- [ ] **Step 1: Failing tests:**
  - `decode_accepts_plain_and_prefixed`.
  - `windows_encoding_is_plain_json` (asserting `!s.starts_with("go-keyring-base64:")`; this is the bug the spec found).
  - `macos_encoding_is_prefixed_base64`.
  - `decode_rejects_garbage_without_panicking`.
  - `#[cfg(windows)] #[ignore] real_keyring_round_trip_on_a_scratch_target`: a test-only target `switchboard-test:antigravity`, write/read/delete; run it explicitly with `cargo test -j 1 -- --ignored real_keyring`.
- [ ] **Step 2-4:** fail, implement, pass (`cargo test -j 1 tools::agy::keyring` then the ignored one).
- [ ] **Step 5: Commit.** `git commit -m "feat(agy): read and write the agy keyring entry in the platform's own form"`

### Task 18: agy identity, OAuth client, refresh, project id

**Files:** Create `tools/agy/identity.rs`, `refresh.rs`, `project.rs`; `oauth_client.rs` exists from Task 0.

**Interfaces:**
- `identity::from_blob(blob: &Value) -> Result<ToolIdentity>`. `key = format!("{}|{}", email.to_lowercase(), auth_method)`. It errors when `auth_method != "consumer"` (stage-one scope) or the email is missing.
- `refresh::access_token(http, token_url, acc_blob: &Value, now) -> Result<Option<(Value /*new blob*/, Secret)>>`. It refreshes when `token.expiry` is within 5 minutes, posting a form to `https://oauth2.googleapis.com/token` with `client_id`, `client_secret` (from `oauth_client.rs`), `refresh_token` and `grant_type=refresh_token`. The new blob keeps the `refresh_token`, `expiry` is RFC 3339 with the local offset and microseconds, and `expires_in` is an int. These are the exact format rules of spec §6.6 step 3, done by `fn format_expiry(dt: DateTime<Local>) -> String`. It returns `None` when there is no refresh to do.
- `project::resolve(http, base, token: &Secret, agy_version: &str) -> Result<String>`: `POST {base}/v1internal:loadCodeAssist` with the body shape recorded in Task 0 and agy's User-Agent; it returns `cloudaicompanionProject`. The caller caches it on the account (`project_id`, `project_checked_at`) and re-resolves after 24 h.
- `agy_user_agent(version: &str) -> String` gives `antigravity/cli/<v> (aidev_client; os_type=<os>; arch=<arch>; auth_method=consumer)`, using the os/arch strings recorded in Task 0.
- Startup check: `oauth_client::binary_still_matches(agy_exe: &Path) -> bool` (a byte search for `CLIENT_ID`). When false, Settings → Tools shows "Antigravity changed its sign-in client; adding accounts may fail" (Task 35).

- [ ] **Step 1: Failing tests:**
  - `identity_key_is_lowercased_email_and_method`.
  - `non_consumer_logins_are_rejected`.
  - `expiry_format_matches_agy` (regex `^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{6}[+-]\d\d:\d\d$`).
  - `refresh_not_due_is_none`.
  - `refresh_keeps_the_refresh_token` (mockito).
  - `project_is_read_from_load_code_assist_fixture`.
  - `user_agent_has_the_recorded_shape`.
- [ ] **Step 2-4:** fail, implement, pass. `cargo test -j 1 tools::agy`.
- [ ] **Step 5: Commit.** `git commit -m "feat(agy): identity, token refresh and project id"`

### Task 19: agy usage

**Files:** Create `tools/agy/usage.rs`.

**Interfaces:**
- `usage::fetch(http, base, token: &Secret, project: &str, agy_version: &str) -> FetchOutcome<UsageReport>`: `POST {base}/v1internal:retrieveUserQuotaSummary` with body `{"project": project}` and agy's User-Agent. `base` is `https://daily-cloudcode-pa.googleapis.com` and overridable in tests.
- `usage::report_from_summary(v: &Value, now) -> Result<UsageReport>`:

| bucket id | key | group | label | duration |
|---|---|---|---|---|
| `gemini-5h` | `gemini-5h` | Gemini | 5h | 18000 |
| `gemini-weekly` | `gemini-weekly` | Gemini | wk | 604800 |
| `3p-5h` | `3p-5h` | Claude & GPT | 5h | 18000 |
| `3p-weekly` | `3p-weekly` | Claude & GPT | wk | 604800 |

`used_fraction = 1 - remainingFraction`. A missing `resetTime`, or `1970-01-01T00:00:00Z`, together with `remainingFraction == 1` means unused: `used_fraction 0` and `resets_at None`. All four windows are `headline: true`. Unknown bucket ids are kept with `group: None` and `headline: false`. The plan comes from the account's cached tier (for example `g1-pro-tier`) and is set by the caller.

- [ ] **Step 1: Failing tests:**
  - `summary_fixture_maps_four_windows_in_two_groups`.
  - `an_unused_bucket_has_no_reset_and_zero_use`.
  - `a_summary_without_project_buckets_still_maps_the_3p_ones`.
  - `fetch_sends_project_and_user_agent` (mockito body and header match).
- [ ] **Step 2-4:** fail, implement, pass.
- [ ] **Step 5: Commit.** `git commit -m "feat(agy): quota summary as four windows in two groups"`

### Task 20: agy swap, guardian, polling registration, account IPC

**Files:** Create `tools/guardian.rs`. Modify `tools/agy/mod.rs`, `tools/poll.rs` (register `AgyBackend`), `tools/swap.rs`.

**Interfaces:**
- `AgyBackend::swap_live`:
  1. `read_live`.
  2. If the live identity matches another stored account, save the live blob into it (agy refreshed it).
  3. Refresh the target if due.
  4. `write_live(target)`.
  5. Re-read and check the identity; roll back on mismatch.
- `AgyBackend::usage_token` returns a `Bearer` token for every account, active or not (Google tokens do not rotate), and saves refreshed blobs via `ToolAccountManager::update`. The usage call needs `project_id`: resolve it if it is missing or older than 24 h.
- `tools::guardian::arm(io: Arc<dyn KeyringIo>, target_key: String, target_blob: Value) -> GuardianHandle`. For 60 s, every 2 s, it reads live; if the live identity key differs from `target_key`, it rewrites the target blob and logs `guardian: re-applied agy slot=<n>`. A same identity with different tokens is left alone. `GuardianHandle::cancel()`. One handle per tool lives in `ToolRuntime`.
- The account commands from Task 14 work for `ToolId::Antigravity` unchanged.

- [ ] **Step 1: Failing tests** (MemoryKeyring):
  - `agy_swap_writes_the_target_and_saves_the_refreshed_outgoing_blob`.
  - `agy_swap_rolls_back_on_identity_mismatch`.
  - `guardian_reasserts_only_on_identity_drift` (paused tokio time; the same identity with a new token is not touched).
  - `guardian_stops_after_60s`.
  - `inactive_agy_accounts_are_refreshed_and_saved`.
- [ ] **Step 2-4:** fail, implement, pass. `cargo test -j 1 tools::agy tools::guardian`.
- [ ] **Step 5: Live check (no Eric needed).** Import both accounts from `~/.agy-accounts/acct1` and `acct2` using a one-off test helper, `#[ignore] import_agy_snapshots_for_manual_check`, which reads `auth.json` files into the store. Switch to acct2 with `swap_tool_account`, then run `agy -p "reply pong"` in a new terminal. Pass when the answer is pong and the overview shows acct2 active. Switch back.
- [ ] **Step 6: Commit.** `git commit -m "feat(agy): swap with capture and guardian, polling registration"`

### Task 21: Add an Antigravity account (Switchboard-run Google sign-in, option C)

**Files:** Create `tools/agy/login.rs`. Modify `tools/add_flow.rs`.

**Interfaces:**
- `agy::login::start(http) -> Result<(AddFlowStarted, impl Future<Output = Result<NewToolAccount>>)>`:
  - It binds `127.0.0.1:0` and builds the URL `https://accounts.google.com/o/oauth2/v2/auth` with `client_id`, `redirect_uri=http://localhost:<port>/oauth-callback`, `response_type=code`, the scopes `openid` plus `https://www.googleapis.com/auth/{cloud-platform,userinfo.email,userinfo.profile,cclog,experimentsandconfigs,aicode}`, `access_type=offline`, `prompt=select_account consent`, `include_granted_scopes=true`, a `state` (32 random url-safe chars), `code_challenge` (S256) and `code_challenge_method=S256`.
  - It serves one `GET /oauth-callback` whose state matches. The reply is "Signed in — you can close this tab." with the `Content-Type: text/html; charset=utf-8` header. Other paths get 404, and a state mismatch gets 400 and keeps waiting.
  - It times out after 10 minutes.
  - It exchanges the code at `https://oauth2.googleapis.com/token` (form: `client_id`, `client_secret`, `code`, `code_verifier`, `grant_type=authorization_code`, `redirect_uri`).
  - It builds the agy blob (`build_blob(tok, email) -> Value`, the spec §6.6 step 3 shape) and resolves `project_id`.
  - The live keyring entry is never touched.
- The add flow opens the browser with `tauri-plugin-opener` and returns the URL for "Copy sign-in link".

- [ ] **Step 1: Failing tests:**
  - `auth_url_has_every_required_parameter` (parse the URL and assert each pair, especially `prompt=select_account consent` and `code_challenge_method=S256`).
  - `callback_with_wrong_state_is_rejected_and_flow_keeps_waiting`.
  - `blob_shape_matches_agy` (keys and types; `token_type == "Bearer"`; `auth_method == "consumer"`).
  - `the_live_keyring_is_not_written_by_add` (MemoryKeyring write count stays 0).
- [ ] **Step 2-4:** fail, implement, pass. `cargo test -j 1 tools::agy::login`.
- [ ] **Step 5: Live check (needs Eric).** Ask Eric to pick his **second** Google account in the chooser. Run `invoke('begin_tool_add_account', {tool:'antigravity', method:'browser'})`. Pass when the account is listed with usage, `agy -p "reply pong"` in a new terminal still runs on the original live account, and after switching to the new account agy answers pong. **If Google refuses the client from this loopback**, stop and do Task 21b.
- [ ] **Step 6: Commit.** `git commit -m "feat(agy): add account through Google sign-in with account chooser"`

**Task 21b (only if Task 21 step 5 fails): fallback through `agy acp --login`.** Capture the live blob, run `agy acp --login` through the resolved real binary, surface its printed link with `prompt=select_account` added, accept the pasted code in the card, read the new live blob into a new account, and immediately write the captured blob back. Tests: `fallback_restores_the_previous_live_login_even_on_error` (MemoryKeyring, fake process). Ask Eric before starting it, because it changes the add-account card.

---

## Phase 7: The relay

`src-tauri/src/tools/relay/`. The structure follows `providers/gitlab_bridge` (`bind.rs` is reused as is, `server.rs` guard pattern, the "dedicated reqwest client" rules from the GitLab plan: no total timeout, `.no_gzip()`, hop-by-hop headers stripped).

### Task 22: Relay server, guard, health, endpoint file

**Files:**
- Create: `relay/mod.rs` (`Relay`), `relay/server.rs`, `relay/endpoint.rs`
- Modify: `app_state.rs` (`ToolRuntime.relay: Arc<Relay>`), `lib.rs` (start at boot only when `ToolSettings.live_switching` is non-empty), `commands.rs` + lists (`get_relay_status`)

**Interfaces:**
- `Relay::start(&self, last_port: Option<u16>) -> Result<u16>` uses `gitlab_bridge::bind::bind_with_fallback`; on a new port it saves `ToolSettings.relay_last_port`. `Relay::stop(&self)`. `Relay::status(&self) -> RelayStatus { running: bool, port: Option<u16>, open_connections: u32, last_error: Option<String> }`.
- `endpoint::write(data_dir, port, pid)` writes `<data_dir>/relay-endpoint.json` = `{"port":…, "pid":…, "marker":"switchboard-relay/1"}` atomically; `endpoint::remove(data_dir)` runs on stop and on clean exit.
- Routes: `GET /healthz` returns `200 {"marker":"switchboard-relay/1"}`; `/codex/*` and `/agy/*` return 502 "not wired" until Task 23; everything else returns 404.
- Guard (copied from `gitlab_bridge/server.rs::guard`, L54-79): the `Host` must be `127.0.0.1:<port>` or `localhost:<port>`; any `Origin` gives 403 (or the narrower rule from Task 0 step 1).
- `open_connections` counts accepted TCP connections that are still open (a counter in an accept wrapper, decremented on drop). The quit dialog and the switch card use it.

- [ ] **Step 1: Failing tests** (tower `oneshot` like the gitlab server tests; plus one real bind):
  - `healthz_carries_the_marker`.
  - `a_foreign_host_is_refused`.
  - `an_origin_header_is_refused`.
  - `endpoint_file_is_written_on_start_and_removed_on_stop`.
  - `a_held_last_port_falls_back_to_an_ephemeral_one_and_rewrites_the_endpoint`.
  - `open_connections_counts_and_releases`.
- [ ] **Step 2-4:** fail, implement, pass. `cargo test -j 1 tools::relay`.
- [ ] **Step 5: Commit.** `git commit -m "feat(relay): loopback relay skeleton with guard, health and endpoint file"`

### Task 23: HTTP forwarding with credential injection

**Files:** Create `relay/forward.rs`, `relay/creds.rs`. Modify `relay/server.rs`.

**Interfaces:**
- `trait RelayCredentials: Send + Sync { async fn codex(&self) -> Option<CodexCred>; async fn agy(&self) -> Option<AgyCred>; async fn agy_refresh_now(&self) -> Option<AgyCred>; }` with `CodexCred { bearer: Secret, account_id: String, slot: Option<u32> }` and `AgyCred { bearer: Secret, project: String, slot: Option<u32> }`.
- `LiveCredentials` (real impl, `creds.rs`):
  - Codex reads the live `auth.json`, cached by `(mtime, len)`, and maps the account id to its stored slot (for logs only).
  - agy finds the account matching the live identity and returns its fresh token (refreshed when under 5 min left) and `project_id`. An unmanaged live login uses the live blob's token if it is unexpired and its project is resolved once in memory; otherwise it returns `None`.
- `None` means pass-through: the client's own headers are forwarded untouched.
- Upstreams `RelayUpstreams { chatgpt: Url /* https://chatgpt.com */, cloudcode: Url /* https://daily-cloudcode-pa.googleapis.com */ }` are injectable for tests.
- `/codex/<rest>` → `{chatgpt}/<rest>`: replace `Authorization` and `chatgpt-account-id` (removing any case variant first).
- `/agy/<rest>` → `{cloudcode}/<rest>`: replace `Authorization`; if the body is JSON with a top-level `project`, replace that value only (borrowed `HashMap<&str, &RawValue>` parse, re-serialised with the other fields byte-preserved; body cap 32 MiB → 413).
- Responses stream through unbuffered (`Body::from_stream(resp.bytes_stream())`), with hop-by-hop and length headers dropped and `content-encoding` passed as is (the client has `.no_gzip()`).
- Logs: `relay tool=<t> <METHOD> <path without query> -> <status> slot=<n|unmanaged|passthrough>`.

- [ ] **Step 1: Failing tests** (axum test upstream on a random port):
  - `codex_headers_are_replaced_with_the_active_account`.
  - `a_second_chatgpt_account_id_header_variant_is_removed`.
  - `agy_project_and_authorization_are_replaced_and_other_fields_kept`.
  - `a_non_json_agy_body_is_forwarded_untouched`.
  - `no_credentials_means_passthrough`.
  - `sse_is_streamed_before_the_upstream_finishes`: the upstream writes chunk 1, waits on a oneshot, then writes chunk 2; the client reads chunk 1 before the oneshot fires.
  - `query_strings_are_forwarded_but_not_logged` (capture tracing output with a test subscriber).
  - `a_body_over_32_mib_is_413`.
- [ ] **Step 2-4:** fail, implement, pass. `cargo test -j 1 tools::relay`.
- [ ] **Step 5: Commit.** `git commit -m "feat(relay): HTTP forwarding with per-request credential injection"`

### Task 24: WebSocket pipe and close-on-swap

**Files:** Create `relay/ws.rs`. Modify `src-tauri/Cargo.toml`: `hyper` (1.x, features `server`, `http1`), `hyper-util` (`tokio`), `tokio-rustls`, `webpki-roots`. Pin each to the version already in `Cargo.lock` (`cargo tree -i <crate>`).

**Interfaces:**
- When a `/codex/*` request carries `Upgrade: websocket`, the relay:
  1. takes `hyper::upgrade::on(&mut req)`;
  2. opens the upstream with `Connector::connect(host) -> Box<dyn AsyncReadWrite>` (`TlsConnector` with webpki roots in production, plain TCP in tests);
  3. writes the rewritten upgrade request as raw HTTP/1.1, exactly as `relay.js` does (L109-114): the same header rewrite as Task 23, `Host` set to the upstream host, and `sec-websocket-*` headers kept, including extensions;
  4. reads the upstream response head;
  5. if it is 101, returns 101 with the upstream's `Upgrade`, `Connection`, `Sec-WebSocket-Accept` and `Sec-WebSocket-Extensions` headers and pipes both ways with `tokio::io::copy_bidirectional`; otherwise it returns the upstream status and body.
- Pair tracking: `WsRegistry { generation: watch::Sender<u64> }`. Every pipe `select!`s on copy versus `generation.changed()`, and on change it drops both sides. `Relay::on_swap(tool)` bumps the Codex generation for `ToolId::Codex`; agy has no WebSockets.
- Logs: `relay tool=codex WS <path> -> <status> slot=<n>` and `relay tool=codex closed <k> websocket(s) on swap`.

- [ ] **Step 1: Failing tests** (a plain-TCP fake upstream that answers 101 and echoes; tests use the TCP connector):
  - `upgrade_is_forwarded_with_rewritten_auth` (the fake records the request head; assert the Bearer is the injected one).
  - `bytes_flow_both_ways`.
  - `on_swap_closes_every_open_pair_within_one_second`.
  - `a_new_upgrade_after_swap_carries_the_new_account`.
  - `a_non_101_upstream_answer_is_returned_as_is`.
  - `pipes_opened_after_the_swap_are_not_closed_by_it`.
- [ ] **Step 2-4:** fail, implement, pass. `cargo test -j 1 tools::relay::ws`.
- [ ] **Step 5: Commit.** `git commit -m "feat(relay): WebSocket pipe that drops open sockets on a Codex swap"`

### Task 25: Wire the relay to swaps and refresh, plus the quit warning

**Files:** Modify `tools/swap.rs` (call `relay.on_swap(tool)` after a successful swap), `relay/forward.rs` (agy 401 retry), `src-tauri/src/lib.rs` (tray "Quit" handler ~L523-594), `relay/mod.rs`.

**Interfaces:**
- agy 401: on the first 401 for a request whose credentials came from Switchboard, call `creds.agy_refresh_now()` and replay the buffered body once; a second 401 is returned to agy. Codex 401s pass straight through: the Codex token belongs to Codex (T2). Log `relay tool=codex 401 slot=<n>` so the §8 ten-day-expiry risk is visible.
- Quit: when `relay.status().open_connections > 0`, show a `tauri-plugin-dialog` confirm "Codex or Antigravity sessions are running through Switchboard. Quitting disconnects them; new sessions will start directly. Quit anyway?" (Quit / Cancel). The dialog is non-blocking async, so it never triggers a webview alert.

- [ ] **Step 1: Failing tests:**
  - `agy_401_refreshes_once_and_retries` (Review Focus 5; the fake upstream returns 401 then 200, and the fake creds count refreshes == 1).
  - `a_second_401_is_returned`.
  - `codex_401_is_not_retried`.
  - `swap_bumps_the_codex_generation` (`tools::swap` with a fake backend).
- [ ] **Step 2-4:** fail, implement, pass.
- [ ] **Step 5: Live check without launchers (no Eric needed if two Codex accounts exist after Task 16; otherwise ask).** Turn on live switching for both tools via `update_tool_settings`, start the dev app, read the port from `relay-endpoint.json`, then:
  1. Codex: run `node docs/superpowers/research/2026-12-04-relay-spike/appserver_swap.js` adapted to the app relay (`openai_base_url=http://127.0.0.1:<port>/codex/backend-api/codex`). Switch accounts between turn 1 and turn 2 with `swap_tool_account`. Pass when turn 2 runs on the new account (`wham/usage` of the new account moves) and the conversation context is kept.
  2. agy: run `acp_swap.js` with `CLOUD_CODE_URL=http://127.0.0.1:<port>/agy`. Pass when the next request goes out on the new account and context is kept.

  Record the results in `task0-results.md` under "Relay in the app".
- [ ] **Step 6: Commit.** `git commit -m "feat(relay): swap closes Codex sockets, agy retries once after refresh, quit warns"`

---

## Phase 8: Launchers

### Task 26: The `tool-launcher` crate

**Files:**
- Create: `src-tauri/tool-launcher/Cargo.toml` (package `tool-launcher`, `[lib] name = "tool_launcher"`, `[[bin]] name = "switchboard-launcher"`, deps `serde`, `serde_json`; `windows-sys` 0.59 features `Win32_System_Console` and `Win32_Foundation` on windows), `src/lib.rs`, `src/main.rs`, `tests/launcher_cli.rs`
- Modify: `src-tauri/Cargo.toml` (`[workspace] members` + dependency `tool-launcher = { path = "tool-launcher" }` so the app reuses the resolver)

**Interfaces (lib.rs):**

```rust
pub enum ToolKind { Codex, Agy }
pub fn tool_from_exe_name(stem: &str) -> Option<ToolKind>            // "codex" | "agy", case-insensitive
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProgramSpec { pub program: PathBuf, pub prefix_args: Vec<String> }
#[derive(Serialize, Deserialize, Default)]
pub struct LauncherConfig { pub codex: Option<ProgramSpec>, pub agy: Option<ProgramSpec> }   // <bin>/launcher.json
/// Next match for `name` on `path_dirs`, skipping `own_dir`; Windows tries PATHEXT order (.exe before .cmd).
pub fn find_on_path(name: &str, path_dirs: &[PathBuf], own_dir: &Path, pathext: &[String]) -> Option<PathBuf>
/// npm .cmd shim → `node <script>`; `.exe` → itself; anything else → None.
pub fn program_for(found: &Path) -> Option<ProgramSpec>
pub fn parse_npm_shim(text: &str, shim_dir: &Path) -> Option<ProgramSpec>  // matches `"%dp0%\node_modules\…\x.js"`; node = shim_dir/node.exe if it exists else "node"
pub struct Endpoint { pub port: u16 }
pub fn read_endpoint(data_dir: &Path) -> Option<Endpoint>
/// GET /healthz with a 150 ms total budget; true only on 200 and a body containing "switchboard-relay/1".
pub fn relay_alive(ep: &Endpoint, budget: Duration) -> bool
pub fn relay_args(kind: ToolKind, port: u16, user_args: &[String]) -> (Vec<String> /*args*/, Vec<(String, String)> /*env*/)
```

- `relay_args`:
  - Codex prepends `-c` and `openai_base_url="http://127.0.0.1:<port>/codex/backend-api/codex"`, unless a user arg already contains `openai_base_url`.
  - agy adds env `CLOUD_CODE_URL=http://127.0.0.1:<port>/agy`, unless `CLOUD_CODE_URL` is already set in the environment.
- `main.rs`:
  1. Resolve the tool from its own file stem.
  2. Load `launcher.json` from its own dir. If the spec is missing or its program does not exist, use `find_on_path` + `program_for`. If both fail, print "switchboard: cannot find the real <tool>. Open Switchboard → Settings → Tools." to stderr and exit 127.
  3. The data dir is the parent of its own dir. If `relay_alive`, add the relay args.
  4. Windows: `SetConsoleCtrlHandler(None, TRUE)` so the launcher survives Ctrl+C and the child handles it; spawn with inherited stdio, wait, and `exit(code)`. Unix: `CommandExt::exec`.
  5. Never print anything on the success path.

- [ ] **Step 1: Failing tests:**
  - `npm_shim_parses_to_node_and_script` (use the real `codex.cmd` text captured on 2026-12-04 as a fixture).
  - `find_on_path_skips_its_own_dir_and_prefers_exe`.
  - `codex_args_are_prepended_and_user_override_wins`.
  - `agy_env_is_added_unless_already_set`.
  - `a_port_that_answers_without_the_relay_marker_means_direct` (Review Focus 2; a TCP server replying `200 OK` with body `hello`).
  - `a_closed_port_is_direct_within_150ms` (assert the elapsed time is under 300 ms).
  - Integration (`tests/launcher_cli.rs`): copy the built binary to `tmp/bin/codex(.exe)`, write a `launcher.json` pointing at a fake program that prints its args and env and exits 7, and assert the args, env and exit code 7 both with and without a fake relay.
- [ ] **Step 2: Run, fail.** `cd src-tauri && CARGO_BUILD_JOBS=1 cargo test -j 1 -p tool-launcher`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, pass.** Same command.
- [ ] **Step 5: Commit.** `git commit -m "feat(launcher): native codex/agy launcher crate"`

### Task 27: Build and bundle the launcher

**Files:** Create `scripts/build-launcher.mjs` (the same shape as `build-bridge.mjs`: profile `bridge`, output `src-tauri/binaries/switchboard-launcher-<triple>[.exe]`, universal mac via `lipo`). Modify `package.json` (`"launcher:build"`), `src-tauri/tauri.bundle.conf.json` (`beforeBuildCommand: "pnpm bridge:build && pnpm launcher:build && pnpm build"`, `externalBin` += `"binaries/switchboard-launcher"`), `.github/workflows/test.yml` (build and validate it next to the bridge, L46-55), `CONTRIBUTING.md` (bridge section).

- [ ] **Step 1:** `node scripts/build-launcher.mjs`. Expected: `src-tauri/binaries/switchboard-launcher-x86_64-pc-windows-msvc.exe` exists and is under 1 MB.
- [ ] **Step 2:** Add `pub fn bundled_launcher() -> Option<PathBuf>` next to `statusline_setup::bundled_bridge` (`statusline_setup/mod.rs` L189-199), with env override `SWITCHBOARD_BUNDLED_LAUNCHER`, and a test mirroring the bridge's.
- [ ] **Step 3:** `cargo test -j 1 bundled_launcher`. Expected: PASS.
- [ ] **Step 4: Commit.** `git commit -m "build: bundle the launcher as a sidecar"`

### Task 28: Install, PATH, uninstall, live-switching toggle

**Files:** Create `tools/launchers/mod.rs`, `install.rs`, `path_env.rs`, `path_check.rs`, and `src-tauri/windows/hooks.nsh`. Modify `src-tauri/Cargo.toml` (windows-sys `Win32_UI_WindowsAndMessaging`), `src-tauri/tauri.conf.json` (`bundle.windows.nsis.installerHooks: "windows/hooks.nsh"`; first confirm NSIS is the Windows bundle target), `src-tauri/src/cli.rs` (`--cleanup-launchers`), `commands.rs` + lists.

**Interfaces:**
- `install::install(data_dir, tool: ToolKind, source: &Path, spec: &ProgramSpec) -> Result<()>`:
  - copy the bundled launcher to `<data_dir>/bin/<tool>(.exe)`; if the file exists and is in use, rename it to `<tool>.exe.old-<unix>` first (Windows allows renaming a running exe) and copy the new one;
  - write the tool's entry into `launcher.json`;
  - on start, delete the `*.old-*` files that are no longer locked.
- `install::uninstall(data_dir, tool)` removes the launcher file and its `launcher.json` entry; once both are gone it removes the PATH entry.
- `path_env::prepend_user_path(dir: &Path) -> Result<()>` / `remove_user_path(dir) -> Result<()>`:
  - Windows works on `HKCU\Environment\Path`. It keeps the value type (`REG_EXPAND_SZ` vs `REG_SZ`), never duplicates the entry, and compares case-insensitively without a trailing backslash.
  - Afterwards it broadcasts `WM_SETTINGCHANGE` with `"Environment"` via `SendMessageTimeoutW(HWND_BROADCAST, …, SMTO_ABORTIFHUNG, 2000)`.
  - It is tested through a `trait EnvStore { fn get(&self) -> Result<Option<(String, bool /*expand*/)>>; fn set(&self, v: &str, expand: bool) -> Result<()> }` seam.
- `path_check::resolve(name, machine_path: &[PathBuf], user_path: &[PathBuf], pathext, exists: impl Fn(&Path) -> bool) -> PathVerdict` with `enum PathVerdict { Launcher, ShadowedByUser { dir }, ShadowedBySystem { dir }, NotFound }`. The effective order on Windows is machine PATH and then user PATH, so a hit in a machine folder can never be fixed without admin rights.
- Commands:
  - `set_tool_live_switching(tool: ToolId, enabled: bool) -> LiveSwitchStatus`. Enabling resolves the real binary (`find_on_path` before our dir + `program_for`), installs, prepends PATH, starts the relay and saves `ToolSettings`. Disabling reverses all of it and stops the relay when no tool remains.
  - `get_live_switch_status(tool) -> LiveSwitchStatus { enabled, launcher_installed, path: PathVerdictView, relay: RelayStatus, real_program: Option<String> }`.
  - `fix_path_order(tool) -> LiveSwitchStatus`: re-prepends; refuses `ShadowedBySystem`.
- `--cleanup-launchers` (cli.rs) uninstalls both launchers and the PATH entry, then exits 0. `hooks.nsh` `NSIS_HOOK_PREUNINSTALL` runs `ExecWait '"$INSTDIR\claude-switchboard.exe" --cleanup-launchers'`.

- [ ] **Step 1: Failing tests:**
  - `prepend_is_idempotent_and_keeps_expand_sz`.
  - `remove_leaves_other_entries_in_order`.
  - `a_system_path_hit_is_reported_as_unfixable` (Review Focus 4).
  - `a_user_dir_before_ours_is_fixable`.
  - `install_replaces_a_locked_launcher_by_renaming` (Windows only: hold the file open with a share mode that blocks writes).
  - `disable_removes_launcher_entry_and_path_once_both_tools_are_off`.
- [ ] **Step 2-4:** fail, implement, pass. `cargo test -j 1 tools::launchers`.
- [ ] **Step 5: Live check (needs Eric).** Ask Eric to turn on live switching for Codex (via `invoke` until Task 35 adds the toggle), then open a **new** Windows Terminal tab and run:
  - `where.exe codex`: the first line is `…\bin\codex.exe` under the Switchboard data folder;
  - `codex --version`: it prints the real version;
  - `codex exec "reply pong"`: answers pong, and the relay log shows `relay tool=codex … slot=`;
  - `codex` interactive, then Ctrl+C: Codex handles it, with no "Terminate batch job?" prompt;
  - `codex exec --bad-flag; echo $LASTEXITCODE`: the same non-zero code as the real binary.

  Then quit Switchboard and run `codex exec "reply pong"` again. Expected: it works directly. Repeat for `agy -p "reply pong"`. Also note whether a new tab in an already-open Windows Terminal picks up the PATH change; if it does not, the Settings text in Task 35 says "open a new terminal window".
- [ ] **Step 6: Commit.** `git commit -m "feat(launcher): install on the user PATH, order check, uninstall cleanup"`

---

## Phase 9: UI

### Task 29: Antigravity tab mockup, confirmed by Eric before building

**Files:** Create `.superpowers/brainstorm/707988-1796341737/content/agy-tab.html` (local, git-ignored like the others).

- [ ] **Step 1:** Build a static mockup at 360 px wide using the real tokens (copy the variables block from `src/styles/tokens.css`). It shows the popover Usage view with the tool tabs `Claude 42% · Codex 18% · Antigravity 71%` and the Antigravity tab content: two compact instrument rows, "Gemini" 5h / wk and "Claude & GPT" 5h / wk, at the `--text-hero-compact` size with light numerals (Task 1), the reset countdown under each, and one variant with an unused bucket ("—"). Also show light and dark.
- [ ] **Step 2 (needs Eric):** open it in the browser (give the full `file:///C:/Users/xue/dev/ai/claude-switchboard/.superpowers/brainstorm/707988-1796341737/content/agy-tab.html` link) and ask Eric to confirm or adjust. **Do not start Task 30's Antigravity part until he confirms.** Record his decision in the plan's Task 30 Step 3 note.

### Task 30: Popover tool tabs and per-tool hero

**Files:** Create `src/popover/ToolTabs.tsx`, `src/popover/ToolHero.tsx`, `src/popover/AgyHero.tsx`. Modify `src/popover/CompactPopover.tsx` (tab row under the control bar in Usage only; the identity follows the selected tool), `src/lib/tools.ts` (event listeners `tool_usage_updated`, `tool_accounts_changed`, `tool_swap_completed`).

**Interfaces:**
- `ToolTabs({ tools: ToolOverview[]; selected: ToolId; onSelect(t): void; thresholds: [number, number] })`. Each label is the tool name plus its active account's tightest headline percentage in mono, coloured by `meterColor` from `InstrumentRow.tsx` L28-33. Not rendered when fewer than two tools are visible. Keyboard: arrow keys move between tabs (ARIA `tablist`, matching the private `TabBar` behaviour in `ExpandedReport.tsx` L286-396).
- `ToolHero({ usage: ToolCachedUsage | null; thresholds })` for Codex: `InstrumentColumn` per headline window (5h, wk).
- `AgyHero`: the layout Eric confirmed in Task 29.
- The Claude tab renders today's `UsageSummary` unchanged.

- [ ] **Step 1: Failing tests:**
  - `a_claude_only_user_sees_no_tab_row` (anti-goal).
  - `tabs_follow_visible_tools_in_fixed_order`.
  - `tab_label_shows_the_tightest_headline_percent_coloured_by_threshold` (95% → danger colour token).
  - `selecting_codex_shows_its_active_account_email_and_plan_in_the_control_bar`.
  - `the_last_tab_is_remembered`.
  - `codex_hero_shows_5h_and_wk`.
  - `agy_hero_shows_two_groups` (per the confirmed mockup).
  - `the_claude_tab_output_is_unchanged`: render with the existing `UsageSummary.test.tsx` fixture and compare the hero text content with the Claude-only render.
- [ ] **Step 2-4:** fail, implement, pass. `node node_modules/vitest/vitest.mjs run src/popover`. Run `tsc --noEmit`.
- [ ] **Step 5: Commit.** `git commit -m "feat(ui): popover tool tabs with per-tool hero"`

### Task 31: Accounts page, tabs view and grouped view

**Files:** Create `src/accounts/ToolAccountRow.tsx`, `src/accounts/GroupedAccountsView.tsx`, `src/accounts/AccountsViewToggle.tsx`. Modify `src/accounts/AccountsPanel.tsx` and `src/accounts/AccountsSidebar.tsx` (toggle in the header; tool tabs in tabs view).

**Interfaces:**
- `AccountsViewToggle` = `SegmentedControl` (`src/components/ui/SegmentedControl.tsx`) with options `Tabs` / `Grouped`, bound to `useToolsStore.accountsView`. It is shown only when at least two tools are visible.
- `ToolAccountRow({ view: ToolAccountView; thresholds; onSwap(); swapBusy; onReauth(); onRemove(); onRename(label) })` matches `AccountRow`'s layout: line 1 has the email or label, plan badge, Active pill or Switch pill, and the More menu (Rename, Re-authenticate, Remove with two-step confirm); then a meter grid. Codex rows show 5h + wk. Antigravity rows show a small table: rows Gemini and Claude & GPT, columns 5h and wk, with mono percentages and reset times in a `title` attribute.
- `GroupedAccountsView({ overview })` has one section per visible tool (heading = tool name + "+ Add <tool> account") and one dense row per account on a shared grid `email · 5h · 7d/wk · action`, with right-aligned tabular numbers and reset times on hover. Antigravity shows its tightest group. The Claude rows use the Claude data mapped to `UsageReport` (Task 5), and their Switch goes to the existing Claude swap flow (`useAccountManagement.requestSwap`).
- Refresh on Accounts: in tabs view `refresh_tool_usage(selected, 'all')` (Claude: `forceRefresh('all')`); in grouped view all tools.

- [ ] **Step 1: Failing tests:**
  - `the_toggle_is_hidden_for_a_claude_only_user`.
  - `the_toggle_is_remembered`.
  - `grouped_view_lists_each_tool_once_with_its_add_button`.
  - `an_agy_row_shows_the_two_group_table`.
  - `rename_with_blank_clears_the_label`.
  - `remove_needs_two_clicks_and_shows_an_error_when_ipc_fails` (busy, then error text; no silent catch).
  - The existing `AccountRow` and `AccountsSidebar` tests stay green.
- [ ] **Step 2-4:** fail, implement, pass. `node node_modules/vitest/vitest.mjs run src/accounts`.
- [ ] **Step 5: Commit.** `git commit -m "feat(ui): accounts tabs and grouped views for every tool"`

### Task 32: Tool switch card, add-account chooser, unmanaged banner

**Files:** Create `src/accounts/ToolSwapConfirmCard.tsx`, `src/accounts/AddToolAccountPanel.tsx`, `src-tauri/src/tools/processes.rs`. Modify `src/accounts/AddAccountChooser.tsx` (a tool list first, shown only when Codex or agy is installed or visible), `src/accounts/UnmanagedActiveBanner.tsx` (takes `tool`), `src/lib/store.ts` (`unmanagedActive` becomes keyed by tool; the Claude payload without `tool` means `claude_code`), `tools/swap.rs` + `commands.rs` (`ide_processes`).

**Interfaces:**
- `tools::processes::ide_sessions(tool) -> Vec<String>` uses the matchers recorded in Task 0 step 6 (for example `"VS Code (Codex extension)"`, `"Antigravity IDE"`).
- Card copy (exact):
  - Title: `Switch {Tool} to {target}?`
  - Live switching on: `Running {Tool} sessions will move to {target} at their next request.`
  - Live switching off: `Running sessions stay on {current} until restarted.`
  - IDE sessions found: `{names} start their own {Tool}, so they switch at their next start.`
  - Model warning: the `model_warning` string from Task 15, with the buttons **Switch anyway** / **Cancel**.
- `AddToolAccountPanel({ tool; onDone })` calls `begin_tool_add_account`. It shows "Waiting for sign-in…" with **Copy sign-in link** (and the `user_code` for the device flow) and **Cancel**; on `tool_add_account_complete` it shows "Added {email}" (or "Updated {email}"); on error it shows the message with **Try again**. Codex also offers "Sign in with a code".

- [ ] **Step 1: Failing tests:**
  - `card_says_sessions_move_when_live_switching_is_on`.
  - `card_says_sessions_stay_when_off`.
  - `card_shows_the_model_warning_and_switch_anyway`.
  - `card_names_ide_sessions`.
  - `add_panel_copies_the_link_and_shows_completion`.
  - `add_panel_shows_the_error_and_try_again`.
  - `unmanaged_banner_for_codex_adds_from_live`.
  - Rust: `ide_sessions_match_the_recorded_names` (pure matcher over sample command lines).
- [ ] **Step 2-4:** fail, implement, pass. Run both test suites.
- [ ] **Step 5: Live check (needs Eric).** With two Codex accounts and live switching on, ask Eric to open the dev popover, go to Accounts → Codex, click Switch, and read the card. Then confirm and check that `codex login status` in a new terminal shows the new account.
- [ ] **Step 6: Commit.** `git commit -m "feat(ui): tool switch card, add-account panel, per-tool unmanaged banner"`

---

## Phase 10: Tray and notifier

### Task 33: Notifier for tool windows

**Files:** Modify `src-tauri/src/notifier/rules.rs` (extract the fire-once check into `fn should_fire(db, account_id, bucket_label, threshold, resets_at, window, now) -> Result<bool>`, used by `evaluate` unchanged, and add `evaluate_windows`), `tools/poll.rs` (call it for the active slot).

**Interfaces:**
- `pub fn evaluate_windows(db: &Db, tool: ToolId, account_key: &str, windows: &[UsageWindow], thresholds: &[u8], now) -> Result<Vec<Fired>>`:
  - it only covers headline windows;
  - the bucket label stored in `notification_state` is the window `key`;
  - the title is `"{Tool} {group }{human} usage at {t}%"`, where `human` is `5-hour` for 18000 s and `weekly` for 604800 s (for example "Antigravity Gemini weekly usage at 90%", "Codex 5-hour usage at 75%");
  - the window length for the re-fire rule is `duration_secs`.
- The Claude `evaluate` and its six tests stay unchanged.

- [ ] **Step 1: Failing tests:**
  - `codex_window_fires_once_per_threshold_per_window`.
  - `agy_groups_fire_independently`.
  - `non_headline_windows_never_fire`.
  - `titles_name_the_tool_and_group`.
  - `inactive_tool_accounts_never_notify` (tools::poll fake).
- [ ] **Step 2-4:** fail, implement, pass. `cargo test -j 1 notifier tools::poll`.
- [ ] **Step 5: Commit.** `git commit -m "feat(notifier): threshold alerts for Codex and Antigravity windows"`

### Task 34: Tray source and tooltip

**Files:** Modify `src-tauri/src/tray.rs` (`set_level` L42-72 consults `ToolSettings.tray_shows`; `tooltip` L103-152 unchanged; new `tool_tooltip_lines`), `tools/poll.rs` (`tray::refresh_from_state`).

**Interfaces:**
- `pub fn tray_usage_for(source: TraySource, claude: Option<TrayUsage>, tools: &[(ToolId, UsageReport)]) -> Option<TrayUsage>`:
  - `ClaudeCode` returns `claude` unchanged.
  - `Codex` maps `five_hour` = window `5h` and `seven_day` = window `wk` (as percentages).
  - `Antigravity` maps `five_hour` = the max of `gemini-5h` and `3p-5h`, and `seven_day` = the max of the weekly pair.
  - `Tightest` picks the source whose max headline percentage is highest.
- `pub fn tool_tooltip_lines(tools: &[(ToolId, &str /*email*/, &UsageReport)]) -> Vec<String>` gives `"Codex: 5h 18% · wk 40%"`, and for agy `"Antigravity: Gemini 5h 3% · wk 20% | Claude & GPT 5h 71% · wk 50%"`. Lines appear only for visible tools.
- `pub fn refresh_from_state(app: &AppHandle, state: &AppState)` re-renders the icon from the chosen source and the tooltip = today's Claude tooltip + the tool lines. The Claude poll path keeps calling `set_level`; `set_level` now routes through the same composition.

- [ ] **Step 1: Failing tests:**
  - `default_source_is_claude_and_the_tooltip_is_unchanged_without_tool_accounts`: with no tools the output is byte-identical to `tooltip(..)` (anti-goal).
  - `codex_source_uses_5h_and_wk`.
  - `agy_source_uses_the_tighter_group_per_window`.
  - `tightest_picks_the_highest_headline`.
  - `tool_lines_only_for_visible_tools`.
  - The eight existing `tooltip_*` tests stay unchanged.
- [ ] **Step 2-4:** fail, implement, pass. `cargo test -j 1 tray`.
- [ ] **Step 5: Commit.** `git commit -m "feat(tray): choose which tool the tray shows; tooltip lists every tool"`

---

## Phase 11: Settings → Tools

### Task 35: The Tools section

**Files:** Create `src/settings/ToolsSettings.tsx`, `src/settings/__tests__/ToolsSettings.test.tsx`. Modify `src/settings/SettingsPanel.tsx` (render after Polling, using the `AccountRotationSettings` pattern), `commands.rs` (`get_tools_detection() -> Vec<ToolDetectionView>`, which includes the agy client-check flag from Task 18) + lists.

**Interfaces:**
- One card per tool, Codex and Antigravity (Claude stays where it is), listing:
  - detected version and home (`—` when not installed);
  - "N accounts";
  - **Add account** (opens `AddToolAccountPanel`);
  - **Live switching** toggle (`set_tool_live_switching`) with a status line: `Relay running on port {p} · {n} open connections`, `Launcher first on PATH`, or a problem line (`Another codex comes first on PATH: {dir}` + **Fix order**, or `Codex is installed in a system folder; Switchboard can't put its launcher first.`), and the note "Takes effect in new terminal windows.";
  - a poll interval slider (the `Slider` component, bounds from Task 6);
  - Codex keyring-store message when switching is blocked;
  - agy client warning when `binary_still_matches` is false.
- Tray choice: a `Select` "Tray shows" with Claude / Codex / Antigravity / Tightest of all, listing only visible tools plus Tightest.
- Every toggle and button shows busy, then success or error (no silent catch); saving goes through `update_tool_settings` with the 400 ms debounce used by `SettingsPanel` (`SAVE_DELAY_MS`).

- [ ] **Step 1: Failing tests:**
  - `lists_detected_tools_with_version`.
  - `live_switching_toggle_shows_busy_then_status`.
  - `a_failed_toggle_shows_the_error_and_reverts`.
  - `fix_order_shown_only_for_a_fixable_conflict`.
  - `tray_select_lists_only_visible_tools_plus_tightest`.
  - `a_not_installed_tool_offers_no_toggle`.
- [ ] **Step 2-4:** fail, implement, pass. Run the vitest settings folder and `tsc --noEmit`.
- [ ] **Step 5: Full verification.** Run `cd src-tauri && CARGO_BUILD_JOBS=1 cargo test -j 1 && cargo clippy -j 1 --all-targets -- -D warnings`, then `node node_modules/vitest/vitest.mjs run && node node_modules/typescript/bin/tsc --noEmit && node node_modules/vite/bin/vite.js build`. Expected: all green.
- [ ] **Step 6: Commit.** `git commit -m "feat(settings): tools section with live switching and tray choice"`

---

## Phase 12: macOS

### Task 36: macOS verification (needs Eric on a Mac)

No code until this passes. **This task has no dependency on any other task and can run first, in parallel with the Windows work** (it needs only a fresh `git pull` on the Mac, Node, Python 3, and Codex + agy installed and signed in). Use the reference agy helper from the Mac's copy of shared-skills (`agy-acct/scripts/agy_acct.py`; find it with `find ~ -name agy_acct.py -path '*agy-acct*' 2>/dev/null`). Write the results into spec §6.9 and into this task. If anything differs from the assumptions below, update the affected Task 37 step (and Task 26, for launcher resolution) before coding.

- [ ] **Step 1:** `ls ~/.codex/auth.json` exists; `grep cli_auth_credentials_store ~/.codex/config.toml` shows absent or `file` (Codex's default is `File` on every platform, per `codex-rs/config/src/types.rs`).
- [ ] **Step 2:** `security find-generic-password -s gemini -a antigravity -w | head -c 20` shows `go-keyring-base64:`. Write a known-good blob back via `security -i` (stdin) using `agy_acct.py write_live_raw`, then `agy -p "reply pong"`. Expected: pong. Also check whether macOS shows a Keychain access prompt for `security` when the item was created by agy with `-A`, and record exactly what is shown.
- [ ] **Step 3:** relay pointers, using the reference relay unchanged:
  - Codex: `PORT=8790 UPSTREAM=https://chatgpt.com MODE=pass LOG=/tmp/relay-codex.log node docs/superpowers/research/2026-12-04-relay-spike/relay.js &`, then `codex -c 'openai_base_url="http://127.0.0.1:8790/backend-api/codex"' exec "reply pong"`.
  - agy: `PORT=8791 UPSTREAM=https://daily-cloudcode-pa.googleapis.com MODE=pass LOG=/tmp/relay-agy.log node …/relay.js &`, then `CLOUD_CODE_URL=http://127.0.0.1:8791 agy -p "reply pong"`.
  - Expected: both answer pong, and each log shows `HTTP …` / `WS …` lines with 2xx/101. Kill both relays afterwards.
- [ ] **Step 4:** PATH: in a new Terminal window, check `echo $SHELL`, and whether `~/.zprofile` and `~/.bash_profile` exist. Find where `codex` and `agy` resolve (`which -a codex agy`): Homebrew `/opt/homebrew/bin` or npm global. Record `ls -l $(which codex) $(which agy)` and `head -1` of each: an npm install is a symlink to a `#!/usr/bin/env node` script, which the launcher can `exec` directly on Unix (no shim parsing). If either is something else, note what Task 26 `program_for` must handle. Record whether a profile line `export PATH="$HOME/Library/Application Support/<app id>/bin:$PATH"` added at the end puts our folder first (it must come after Homebrew's `eval "$(brew shellenv)"` line).
- [ ] **Step 5:** Data folder: record the path Switchboard uses on macOS (`ls ~/Library/Application\ Support/ | grep -i switchboard`), since the launcher bin folder and the profile line live under it.
- [ ] **Step 6:** Commit the spec update and push: `git commit -m "docs(spec): macOS verification results for multi-tool"` then `git push`.

### Task 37: macOS implementation

**Files:** Modify `tools/agy/keyring.rs` (macOS path already written in Task 17, now enabled and tested), `tools/launchers/path_env.rs` (`#[cfg(target_os = "macos")]`: append a marked block `# >>> switchboard launchers >>>` … `# <<< switchboard launchers <<<` to `~/.zprofile` and to `~/.bash_profile` if it exists; remove the block on disable or uninstall), `tool-launcher/src/main.rs` (the unix `exec` path), `scripts/build-launcher.mjs` (universal binary, verified on CI), and the macOS uninstall path (Switchboard has no macOS uninstaller: the Settings toggle off and the app's quit-and-remove guide in `docs/release-checklist.md` cover it).

- [ ] **Step 1: Failing tests:**
  - `profile_block_is_added_once_and_removed_cleanly` (tempdir HOME).
  - `profile_block_is_appended_after_existing_lines`.
  - `macos_keyring_encoding_round_trips` (MemoryKeyring with the darwin form).
  - The launcher integration test from Task 26 passes on macOS CI.
- [ ] **Step 2-4:** fail, implement, pass (on the Mac: `cd src-tauri && cargo test`).
- [ ] **Step 5: Live check (needs Eric on the Mac):** repeat the Task 28 step 5 and Task 25 step 5 checks on macOS.
- [ ] **Step 6: Commit.** `git commit -m "feat(macos): agy keychain, profile PATH line, launcher exec"`

---

## Phase 13: Manual end-to-end checks

### Task 38: End-to-end checklist (needs Eric), recorded in `docs/release-checklist.md`

**Files:** Modify `docs/release-checklist.md` (new section "Multi-tool stage one (added 2026-12-04)").

Each item is run for real with Eric and the result recorded as pass/fail with the date. Untested items from spec §3 ("Not tested") and §8 are included.

- [ ] **1. Interactive Codex TUI** (§3 not tested): start `codex` through the launcher, have a two-turn conversation, switch accounts in Switchboard, and send turn 3. Pass: turn 3 runs on the new account (its `wham/usage` moves), context is kept, and no error is shown. Repeat with the switch made while a reply is streaming.
- [ ] **2. VS Code Codex extension**: with a chat open, switch. Pass: the card names VS Code and says it switches at its next start; the open chat keeps working on the old account; after reloading the VS Code window, it uses the new account.
- [ ] **3. Antigravity IDE** (§3 not tested): the same as 2 for the IDE. Record whether a running IDE chat moves or stays. The spec does not promise live switching here; if it moves, note that only.
- [ ] **4. Kill the app while sessions run**: with a relayed `codex` TUI and `agy` session open, end Switchboard in Task Manager. Pass: those sessions show a connection error on their next request (expected); a **new** `codex exec "reply pong"` and `agy -p "reply pong"` work directly; `~/.codex/config.toml` and the user environment are unchanged (compare `git diff --no-index` with a copy taken before).
- [ ] **5. PATH-order conflict**: run `npm i -g @openai/codex` again (which may rewrite the npm folder's PATH position), or prepend a folder with a dummy `codex.cmd` to the user PATH. Pass: Settings → Tools shows the conflict and **Fix order** restores `where codex` to the launcher in a new terminal.
- [ ] **6. Quit dialog**: with a relayed session open, choose Quit from the tray. Pass: the warning appears; Cancel keeps the app running.
- [ ] **7. Older build coexistence** (Review Focus 1): with Codex/agy accounts stored, start the installed release build (the older version), change one setting there, quit, and start the new build. Pass: tool accounts, tool settings and tool history are all intact.
- [ ] **8. Codex long session** (§8, cannot be completed in one sitting): leave one relayed Codex TUI open across the access token's lifetime after a switch (the `exp` in `auth.json`, about 10 days). Record whether the relay logs `relay tool=codex 401` and whether the session recovers. This item stays open in the checklist until observed; it is not a release blocker.
- [ ] **9. Device-code Codex sign-in** (§6.6 untested): add an account via "Sign in with a code". Pass or fail recorded; if it fails, hide the option and note it in the spec.
- [ ] **10. Claude unchanged**: a Claude-only profile (rename `tool-accounts.json` away and uninstall nothing). Pass: no tab row, no toggle, the tray and tooltip are the same as the previous release, and switching Claude accounts works exactly as before.
- [ ] **Commit:** `git commit -m "docs(checklist): multi-tool stage one manual checks and results"`

---

## Execution notes

- Task order is the phase order above. Tasks 9-16 and 17-21 can be interleaved, but each depends on Tasks 5-8 and 13 (the poll loop is introduced with Codex and reused by agy).
- Task 29 is a hard gate for the Antigravity part of Task 30. Task 36 is a hard gate for Task 37. Task 36 itself depends on nothing and can run on the Mac at any time.
- After each phase, run the full verification from Task 35 step 5 before moving on.
- Leave the installed app alone. When a live check needs the dev app, ask Eric to quit the installed one, and tell him when he can start it again.
