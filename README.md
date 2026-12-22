# cbmix

A provider-flexible AI agent workspace — **fully rewritten in Rust + Mozhi**
from the original TypeScript harness. No npm, no Node: one static binary
serves the API and the web UI; the automation layer is Mozhi.

```
┌───────────────────────────────────────────────────────────┐
│  browser UI (red / white / black, vanilla JS, embedded)   │
├───────────────────────────────────────────────────────────┤
│  cbmix server (axum) — JSON API + per-session SSE stream  │
├───────────────────────────────────────────────────────────┤
│  cbmix-core (Rust)                                        │
│  sessions · tools · agent loop · settings · skills        │
├───────────────────────────────┬───────────────────────────┤
│  providers (multi, streaming) │  Mozhi pkgs (mozhi-cb)    │
│  signup + API key connect     │  cbmix-agent · cbmix-ui   │
└───────────────────────────────┴───────────────────────────┘
```

## Install (any platform)

```sh
curl -fsSL https://raw.githubusercontent.com/crossberry-in/Cbmix/main/install.sh | sh
```

Prebuilt assets: `linux-x86_64`, `linux-aarch64`, `macos-arm64`,
`macos-x86_64`, `windows-x86_64` (checksums verified). The installer also
installs the [Mozhi](https://github.com/crossberry-in/mozhi) interpreter
(`mozhi` + `mz`), which Cbmix auto-detects. Everything else falls back to:

```sh
cargo install --git https://github.com/crossberry-in/Cbmix cbmix
```

## Run

```sh
cbmix                      # http://127.0.0.1:3080 with a fresh launch token
cbmix --host 0.0.0.0 --port 4000 --workspace ~/my-project
cbmix --no-token           # local convenience (auth off)
```

The server prints a URL containing `?token=…`; open it and the token is
stored by the UI. Without the token the API answers 401.

## Features

- **Sessions** — append-only JSONL logs under `~/.cbmix/sessions/`, with
  rename, pin, archive, fork-at-event, export (markdown/JSON), search.
- **Agent loop** — streaming (text + reasoning deltas), tool calls, approval
  gating (`read_only` / `workspace_write` / `auto` / `danger_full_access`),
  todo lists, plan mode with approve/reject, subagents, usage accounting.
- **Tools** — `bash`/`pwsh`, `read`, `read_image`, `write`, `edit`,
  `apply_patch`, `glob`, `grep`, `web_fetch`, `web_search` (DuckDuckGo),
  `todo_write`, `plan`, `ask_user_question`, `skill`, `mozhi_run`,
  `subagent`, `present`, `list_sessions`.
- **UI** — sessions sidebar with ⌘K search, live SSE rendering with markdown
  + syntax highlighting, tool timeline, todo panel, file browser, terminal,
  image/file attachments, model picker, i18n (en/zh), themes, shortcuts.
- **Files & terminal** — workspace-scoped browser + command runner.

## Providers (multiple, signup or API key)

14 providers out of the box, all connectable via **signup ↗** or an **API
key** in Settings → Models; local gateways need no key:

| id | provider | protocol | notes |
| --- | --- | --- | --- |
| deepseek | DeepSeek | openai | **signup only — no login/OAuth activation**, never auto-activated |
| openai | OpenAI | openai | signup or API key |
| anthropic | Anthropic | anthropic | signup or API key |
| google | Gemini | google | AI Studio key |
| openrouter | OpenRouter | openai | one key, hundreds of models |
| groq | Groq | openai | free tier |
| xai | xAI Grok | openai | signup or API key |
| mistral | Mistral | openai | signup or API key |
| glm | Z.ai GLM | openai | signup or API key |
| moonshot | Kimi | openai | signup or API key |
| together | Together AI | openai | signup or API key |
| fireworks | Fireworks | openai | signup or API key |
| ollama | Ollama | openai | local, no key |
| lmstudio | LM Studio | openai | local, no key |

Custom base URLs and `ENV_KEY` detection are supported per provider. Models
are fetched live from the provider (`GET /api/providers/<id>/models`).

## Mozhi packages (mozhi-cb registry)

Cbmix ships its own Mozhi packages, published and verified on the
**mozhi-cb** registry at <https://mzlib.vercel.app>:

| package | used by | install |
| --- | --- | --- |
| [`cbmix-agent`](https://github.com/crossberry-in/cbmix-agent) | agent scripts & skills | `mz i github:crossberry-in/cbmix-agent` |
| [`cbmix-ui`](https://github.com/crossberry-in/cbmix-ui) | web UI theme tokens | `mz i github:crossberry-in/cbmix-ui` |

On boot the server **auto-creates** both packages (vendored inside the
binary → `~/.cbmix/vendor-pkgs/`) and installs them globally with
`mz install -g` when the `mz` tool is present. The red/white/black UI
palette is served by *executing* the real package:
`GET /api/pkg/cbmix-ui/tokens` runs `cbmix_ui.tokens()` through the Mozhi
interpreter and the UI maps the result onto CSS custom properties (with a
built-in fallback when no interpreter is installed).

## Skills

Bundled: `mozhi-scripting`, `cbmix-packages`, `release-checklist`. User
skills live in `~/.cbmix/skills/<name>/SKILL.md` and shadow the bundled ones.

## Configuration

State root: `~/.cbmix/` (`CBMIX_HOME` overrides)

```
~/.cbmix/
  settings.json         # UI-editable settings (PATCH /api/settings)
  .credentials.json     # provider API keys (mode 0600)
  sessions/             # JSONL session logs
  attachments/v1/       # uploaded files
  skills/               # user skills
  vendor-pkgs/          # auto-created Mozhi packages
```

## API sketch

```
GET  /api/version            GET  /api/settings        PATCH /api/settings
GET  /api/providers          PUT  /api/providers/:id/key   DELETE .../key
GET  /api/providers/:id/models    GET /api/models
POST /api/sessions           GET  /api/sessions        GET/PATCH/DELETE /api/sessions/:id
POST /api/sessions/:id/prompt|stop|approve|answer|plan|fork
GET  /api/sessions/:id/stream      # SSE: snapshot + live events
GET  /api/sessions/:id/export      # markdown | json
GET  /api/files?root=...           GET /api/file?root=&path=
POST /api/terminal            POST /api/upload
GET  /api/skills              GET  /api/pkg/cbmix-ui/tokens
POST /api/connect             GET  /api/health
```

## Development

```sh
cargo build                # debug build
cargo test                 # unit tests (incl. live Mozhi script test)
cargo run -- --no-token    # run from source
mozhi test packages/cbmix-agent/tests/   # package tests
```

Layout: `crates/cbmix-core` (engine), `crates/cbmix-server` (HTTP + embedded
UI), `ui/` (vanilla JS/CSS), `packages/` (Mozhi pkgs).

## License

MIT.
