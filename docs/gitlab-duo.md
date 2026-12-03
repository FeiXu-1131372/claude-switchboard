# GitLab Duo

Switchboard can run Claude Code against GitLab Duo Enterprise. GitLab's
Anthropic-compatible endpoint needs a two-hop token exchange and serves its own
model ids, so Switchboard runs a small bridge on loopback:

```
Claude Code → http://127.0.0.1:<port> (Switchboard) → cloud.gitlab.com/ai/...
```

The port is not a setting. Switchboard remembers the last one, tries to reuse
it so running sessions survive a restart, and otherwise picks a free port and
notifies you.

## Requirements

- A GitLab Duo Enterprise seat.
- A personal access token with the `ai_features` scope.
- GitLab.com, or a self-managed GitLab with the AI Gateway (set **GitLab URL**).

The token is stored in Switchboard's SQLite database, is write-only across the
app's IPC (the form only ever sees "Token set"), and is never written into a
launch script. The bridge exchanges it for a one-hour token, refreshes it in
the background, and keeps both in memory only.

## Models

The GitLab gateway accepts these Claude models; Switchboard prefixes each with
`gitlab-` in the transcript so a GitLab session can never be mistaken for a
first-party Anthropic one:

| Name | Upstream id |
|---|---|
| Claude Opus 5 / 4.8 / 4.7 / 4.6 / 4.5 | `claude-opus-5`, `-4-8`, `-4-7`, `-4-6`, `-4-5-20251101` |
| Claude Sonnet 5.5 / 5 / 4.6 | `claude-sonnet-5-5`, `-5`, `-4-6` |
| Claude Haiku 4.5 | `claude-haiku-4-5-20251001` |
| Claude Fable 5.2 / 5.1 / 5 | `claude-fable-5-2`, `-5-1`, `-5` |

The provider form starts with the newest of each family. Untick what you do not
want to see; the default-model dropdown only lists the ticked models. `/model`
still switches between the Opus, Sonnet, Haiku and Fable families inside Claude
Code. The bridge keeps accepting every model in the table above even when it is
hidden in the form.

## Limitations

- **Switchboard must stay running.** A GitLab session stalls while the app is
  quit, and only recovers if the bridge comes back on the same port within
  Claude Code's retry window.
- **No global default.** A default provider writes `~/.claude/settings.json`,
  whose env overrides the per-session env, so launching GitLab Duo is refused
  while any default is active.
- **No `count_tokens`.** The gateway does not implement it; the bridge returns
  an Anthropic-shaped 404.
- **Cost is not shown.** GitLab usage is seat-billed, so these sessions have no
  dollar figure in the Cost tab.
- **GPT models are not available here.** GitLab serves them through a different
  (OpenAI-shaped) proxy that Claude Code cannot speak.
