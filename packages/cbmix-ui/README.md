# cbmix-ui

UI-side Mozhi helpers for the [Cbmix](https://github.com/crossberry-in/Cbmix)
web UI, published on the **mozhi-cb** registry: <https://mzlib.vercel.app>

This package owns the Cbmix palette — **red / white / black** — and the SSE
event kinds the UI stream subscribes to. The Cbmix server executes it at
runtime (via the Mozhi interpreter) and serves the result on
`GET /api/pkg/cbmix-ui/tokens`; the web UI maps the tokens onto CSS custom
properties at boot, with a built-in fallback when no interpreter is present.

```mozhi
import cbmix_ui

echo(cbmix_ui.tokens())            // full light/dark token set as JSON
echo(cbmix_ui.css_vars("dark"))    // "--accent: #ff3341; --bg: #0d0d0d; ..."
echo(cbmix_ui.contrast("#d81e2c")) // #fff
echo(cbmix_ui.event_kinds())       // 22 SSE kinds, must match the server
```

## Tokens

| token (light) | value | token (dark) | value |
| --- | --- | --- | --- |
| accent | `#d81e2c` | accent | `#ff3341` |
| bg | `#ffffff` | bg | `#0d0d0d` |
| text | `#121212` | text | `#f6f6f6` |
| border | `#e5e5e5` | border | `#2c2c2c` |
| danger | `#c01824` | danger | `#ff6672` |

## Install

```sh
mz i github:crossberry-in/cbmix-ui
```

MIT licensed.
