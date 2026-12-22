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

Native desktop releases are built for Linux x86_64 (AppImage), macOS arm64/x86_64 (DMG), and Windows x86_64 (EXE). These Electron packages bundle their Node runtime, so they do **not** require a separate Node.js installation. The packages are unsigned: macOS may require right-click → Open on first launch, and Windows SmartScreen may show a warning. The installer script supports Linux and macOS; Windows users can download and run the EXE from the [GitHub Releases](https://github.com/crossberry-in/Cbmix/releases) page.

Linux and macOS users can run:

```sh
curl -fsSL https://raw.githubusercontent.com/crossberry-in/Cbmix/main/install.sh | bash
```

The installer asks before making changes, chooses the native package for the current desktop, and verifies its SHA-256 checksum. It prefers the latest stable release, falling back to the newest published prerelease when there is no stable release.

Android/Termux does not have a Cbmix native desktop package yet. It can run the browser Web UI from source, but this path requires a compatible Node.js `^24.22.3` or `>=26.13.1`, npm, internet access, and enough memory/storage to build the workspace. Platform-native dependencies may still limit Termux. To use it:

```sh
pkg update && pkg install nodejs-lts
node --version # must meet the version requirement above
curl -fsSL https://raw.githubusercontent.com/crossberry-in/Cbmix/main/install.sh | bash
cbmix-web --no-open
```

Then open `http://127.0.0.1:3080` in the device browser. To pin a release, pass a tag to a downloaded script, for example `./install.sh --mode web --tag cbmix-vVERSION`. GitHub Actions builds the desktop packages on matching `cbmix-v*` release tags.

## Upstream and licenses

Cbmix is a rebrand/fork of DeepSeek Harness. Upstream source and third-party notices are retained; see [LICENSE](LICENSE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
