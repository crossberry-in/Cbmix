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

## Install on Linux

Linux x86_64 users can install the latest stable AppImage without `sudo`:

```sh
curl -fsSL https://raw.githubusercontent.com/crossberry-in/Cbmix/main/install.sh | bash
```

The installer asks before making changes, verifies the release SHA-256 checksum, and installs under `~/.local`. To install a specific release (including a prerelease), use `./install.sh --tag cbmix-vVERSION` after downloading the script. Releases are built by GitHub Actions from matching `cbmix-v*` version tags.

## Upstream and licenses

Cbmix is a rebrand/fork of DeepSeek Harness. Upstream source and third-party notices are retained; see [LICENSE](LICENSE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
