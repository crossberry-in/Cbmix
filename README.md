# Cbmix

Cbmix is a provider-flexible AI agent workspace built on the open-source [DeepSeek Harness](https://github.com/deepseek-ai/deepseek-harness). DeepSeek is one supported model provider; the application no longer requires a DeepSeek sign-in or API key to open the browser UI. Configure a model provider later from **Settings → Models**.

## Run from source

Requirements: Node.js `^24.22.3` or `>=26.13.1`, and pnpm `11.28.5`.

```sh
pnpm install
pnpm run build
pnpm start:web
```

The web UI starts at `http://127.0.0.1:3080` by default. You can select and configure a provider in the Models settings after it opens.

## Install

On Linux x86_64 desktops, the installer uses the native AppImage. On Android/Termux, Linux ARM, macOS, and other systems without a matching native release asset, it installs the browser Web UI from source instead. Source mode requires Node.js `^24.22.3` or `>=26.13.1`, npm, internet access, and enough memory/storage to build the workspace; it is not the Electron desktop app, and platform-specific native dependencies may limit some systems.

For Termux, install Node.js first, then run the installer:

```sh
pkg update && pkg install nodejs-lts
node --version
curl -fsSL https://raw.githubusercontent.com/crossberry-in/Cbmix/main/install.sh | bash
cbmix-web --no-open
```

Open `http://127.0.0.1:3080` in the device browser. Web mode uses the latest stable release when available and falls back to the newest published prerelease if there is no stable release yet. To pin a version, pass a release tag to a downloaded script, for example `./install.sh --mode web --tag cbmix-vVERSION`.

The installer asks before making changes. Linux AppImage downloads are SHA-256 verified and installed without `sudo`; source installs compile from the selected GitHub release tag. Releases are built by GitHub Actions from matching `cbmix-v*` version tags. The native desktop build currently targets Linux x86_64; other desktop binaries are not implied by source/Web mode.

## Upstream and licenses

Cbmix is a rebrand/fork of DeepSeek Harness. Upstream source and third-party notices are retained; see [LICENSE](LICENSE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
