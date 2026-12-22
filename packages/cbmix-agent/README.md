# cbmix-agent

Agent-side Mozhi helpers for [Cbmix](https://github.com/crossberry-in/Cbmix),
published on the **mozhi-cb** registry: <https://mzlib.vercel.app>

The Cbmix agent auto-installs this package at server boot (vendored inside
the binary, staged to `~/.cbmix/vendor-pkgs/`, installed with
`mz install -g`). Any `mozhi_run` script or skill can then:

```mozhi
import cbmix_agent

echo(cbmix_agent.provider("deepseek")["signup_url"])
echo(cbmix_agent.signup_only("deepseek"))          # true — signup only
let s = cbmix_agent.parse_session(session_log_text)
echo(cbmix_agent.open_todos(s["events"]).len())
echo(cbmix_agent.usage(s["events"]))
```

## API

| function | purpose |
| --- | --- |
| `providers()` / `provider(id)` | provider catalog (mirrors the Rust core) |
| `signup_url(id)` / `signup_only(id)` | signup links; DeepSeek is signup-only |
| `parse_session(text)` | JSONL session log → `{header, events}` |
| `events_by_kind(events, kind)` / `last_event(events, kind)` | event filters |
| `todos(events)` / `open_todos(events)` | latest todo state |
| `usage(events)` | summed input/output tokens + duration |
| `estimate_tokens(s)` | chars/3.6 heuristic (integer math) |
| `session_summary(text)` | one-object overview of a session log |
| `tool_timeline(events)` | `name [ok/fail/pending]` per tool call |

## Install

```sh
mz i github:crossberry-in/cbmix-agent
```

MIT licensed.
