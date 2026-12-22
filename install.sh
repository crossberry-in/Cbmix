#!/usr/bin/env bash
set -Eeuo pipefail

readonly REPOSITORY='crossberry-in/Cbmix'
readonly DESKTOP_ASSET='cbmix-linux-x86_64.AppImage'
readonly PNPM_VERSION='11.28.5'

usage() {
  cat <<'EOF'
Install Cbmix on supported Linux desktops, or install the browser-based Web UI
from source on Android/Termux and other systems with a supported Node.js runtime.

Usage:
  ./install.sh [--yes] [--mode auto|desktop|web] [--tag cbmix-vVERSION] [--prefix DIRECTORY]

Mode auto installs the Linux x86_64 AppImage on a regular Linux desktop. On
Termux/Android, other architectures, macOS, and shell environments without a
matching desktop asset, it installs the Web UI from source instead. Web/source
mode requires Node.js ^24.22.3 or >=26.13.1 and npm; it compiles on the device.

By default the script asks before installing. --tag can select a prerelease.
Set CBMIX_PREFIX to change the default install prefix.

Termux quick start (install Node.js first):
  pkg update && pkg install nodejs-lts
  node --version
  curl -fsSL https://raw.githubusercontent.com/crossberry-in/Cbmix/main/install.sh | bash
  cbmix-web --no-open
  # Open http://127.0.0.1:3080 in the phone's browser.

Examples:
  ./install.sh
  ./install.sh --mode web --tag cbmix-v0.3.0-rc.4
  ./install.sh --prefix "$HOME/.local"
EOF
}

fail() {
  printf 'Cbmix installer: %s\n' "$*" >&2
  exit 1
}

mode=auto
yes=false
tag=''
prefix="${CBMIX_PREFIX:-}"
while (($#)); do
  case "$1" in
    --yes|-y)
      yes=true
      shift
      ;;
    --mode)
      (($# >= 2)) || fail '--mode requires auto, desktop, or web'
      mode=$2
      shift 2
      ;;
    --tag)
      (($# >= 2)) || fail '--tag requires a release tag'
      tag=$2
      shift 2
      ;;
    --prefix)
      (($# >= 2)) || fail '--prefix requires a directory'
      prefix=$2
      shift 2
      ;;
    --help|-h)
      usage
      exit 0
      ;;
    *)
      fail "unknown option: $1 (try --help)"
      ;;
  esac
done

case "$mode" in
  auto|desktop|web) ;;
  *) fail '--mode must be auto, desktop, or web' ;;
esac

os=$(uname -s)
arch=$(uname -m)
is_termux=false
if [[ -n "${TERMUX_VERSION:-}" || "${PREFIX:-}" == *com.termux* || -n "${ANDROID_ROOT:-}" ]]; then
  is_termux=true
fi
if [[ "$mode" == auto ]]; then
  if [[ "$os" == Linux && "$arch" =~ ^(x86_64|amd64)$ && "$is_termux" != true ]]; then
    mode=desktop
  else
    mode=web
  fi
fi
if [[ -z "$prefix" ]]; then
  if [[ "$is_termux" == true && -n "${PREFIX:-}" ]]; then
    prefix=$PREFIX
  else
    prefix="${HOME:?HOME is not set}/.local"
  fi
fi
[[ "$prefix" == /* ]] || fail '--prefix must be an absolute path'

if [[ "$mode" == desktop ]]; then
  [[ "$os" == Linux && "$arch" =~ ^(x86_64|amd64)$ && "$is_termux" != true ]] \
    || fail 'the native desktop installer currently provides a Linux x86_64 AppImage; use --mode web on this platform'
  for command in curl sha256sum awk install mktemp; do
    command -v "$command" >/dev/null 2>&1 || fail "required command not found: $command"
  done
else
  for command in curl tar node npm; do
    command -v "$command" >/dev/null 2>&1 || {
      if [[ "$is_termux" == true && "$command" == node ]]; then
        fail 'Node.js is required on Termux. Install it with: pkg update && pkg install nodejs-lts'
      fi
      fail "source/Web mode requires '$command' on PATH"
    }
  done
  node -e 'const [major, minor, patch] = process.versions.node.split(".").map(Number); const ok = (major === 24 && (minor > 22 || (minor === 22 && patch >= 3))) || major > 26 || (major === 26 && (minor > 13 || (minor === 13 && patch >= 1))); process.exit(ok ? 0 : 1)' \
    || fail "Node.js $(node --version) is too old; Cbmix requires ^24.22.3 or >=26.13.1"
fi

if [[ -n "$tag" ]]; then
  [[ "$tag" =~ ^cbmix-v[0-9][0-9A-Za-z.+-]*$ ]] || fail 'release tags must look like cbmix-v1.2.3'
  release_endpoint="https://api.github.com/repos/$REPOSITORY/releases/tags/$tag"
else
  release_endpoint="https://api.github.com/repos/$REPOSITORY/releases/latest"
fi

if [[ "$yes" != true ]]; then
  if [[ "$mode" == web ]]; then
    printf 'Install the Cbmix browser UI from source under %s? This downloads and builds the project and may take a while. [y/N] ' "$prefix"
  else
    printf 'Install the Cbmix Linux AppImage under %s? [y/N] ' "$prefix"
  fi
  [[ -r /dev/tty && -w /dev/tty ]] || fail 'no interactive terminal is available; review the command and rerun with --yes to proceed non-interactively'
  read -r answer </dev/tty
  [[ "$answer" == [yY] || "$answer" == [yY][eE][sS] ]] || {
    printf 'Cancelled.\n'
    exit 0
  }
fi

workdir=$(mktemp -d "${TMPDIR:-/tmp}/cbmix-install.XXXXXX")
trap 'rm -rf "$workdir"' EXIT
release_json="$workdir/release.json"
if [[ "$mode" == web && -z "$tag" ]]; then
  # A 404 is expected while the project has no stable release; suppress curl's expected error before fallback.
  if ! curl --fail --silent --location --retry 3 --connect-timeout 15 \
    --header 'Accept: application/vnd.github+json' \
    --header 'X-GitHub-Api-Version: 2022-11-28' \
    "$release_endpoint" --output "$release_json"; then
    printf 'No stable release found; checking the newest published release, including prereleases.\n'
    curl --fail --silent --show-error --location --retry 3 --connect-timeout 15 \
      --header 'Accept: application/vnd.github+json' \
      --header 'X-GitHub-Api-Version: 2022-11-28' \
      "https://api.github.com/repos/$REPOSITORY/releases?per_page=1" --output "$release_json" \
      || fail 'could not retrieve a published release; check the network connection'
  fi
else
  curl --fail --silent --show-error --location --retry 3 --connect-timeout 15 \
    --header 'Accept: application/vnd.github+json' \
    --header 'X-GitHub-Api-Version: 2022-11-28' \
    "$release_endpoint" --output "$release_json" || fail 'could not retrieve the GitHub release; check the tag and network connection'
fi

if command -v node >/dev/null 2>&1; then
  release_tag=$(node -e 'const data = JSON.parse(require("node:fs").readFileSync(process.argv[1], "utf8")); process.stdout.write(Array.isArray(data) ? data[0]?.tag_name ?? "" : data.tag_name ?? "")' "$release_json")
elif command -v python3 >/dev/null 2>&1; then
  release_tag=$(python3 -c 'import json,sys; data=json.load(open(sys.argv[1], encoding="utf-8")); print((data[0] if isinstance(data, list) else data).get("tag_name", ""))' "$release_json")
else
  fail 'Node.js or python3 is required to read GitHub release metadata'
fi
[[ "$release_tag" =~ ^cbmix-v[0-9][0-9A-Za-z.+-]*$ ]] || fail 'GitHub returned an unexpected release tag'
if [[ -n "$tag" && "$release_tag" != "$tag" ]]; then
  fail "requested '$tag' but GitHub returned '$release_tag'"
fi

app_dir="$prefix/opt/cbmix"
bin_dir="$prefix/bin"
mkdir -p "$app_dir" "$bin_dir"

if [[ "$mode" == desktop ]]; then
  release_base="https://github.com/$REPOSITORY/releases/download/$release_tag"
  image="$workdir/$DESKTOP_ASSET"
  checksums="$workdir/checksums.txt"
  curl --fail --silent --show-error --location --retry 3 --connect-timeout 15 \
    "$release_base/$DESKTOP_ASSET" --output "$image" || fail "release $release_tag has no $DESKTOP_ASSET asset"
  curl --fail --silent --show-error --location --retry 3 --connect-timeout 15 \
    "$release_base/checksums.txt" --output "$checksums" || fail "release $release_tag has no checksum file"

  expected=$(awk -v asset="$DESKTOP_ASSET" '$2 == asset { print $1; found++ } END { if (found != 1) exit 1 }' "$checksums") \
    || fail "checksum file does not contain exactly one entry for $DESKTOP_ASSET"
  [[ "$expected" =~ ^[a-fA-F0-9]{64}$ ]] || fail 'release checksum is not a SHA-256 digest'
  actual=$(sha256sum "$image" | awk '{print $1}')
  [[ "${actual,,}" == "${expected,,}" ]] || fail 'SHA-256 verification failed; refusing to install the downloaded file'

  app_path="$app_dir/cbmix.AppImage"
  install -m 0755 "$image" "$app_path.tmp"
  mv -f "$app_path.tmp" "$app_path"
  printf -v quoted_app_path '%q' "$app_path"
  launcher="$bin_dir/cbmix"
  launcher_tmp=$(mktemp "$bin_dir/.cbmix.XXXXXX")
  {
    printf '#!/usr/bin/env bash\n'
    printf 'exec %s "$@"\n' "$quoted_app_path"
  } > "$launcher_tmp"
  chmod 0755 "$launcher_tmp"
  mv -f "$launcher_tmp" "$launcher"

  printf 'Installed Cbmix %s desktop AppImage.\n' "${release_tag#cbmix-v}"
  printf 'Run it with: %s\n' "$launcher"
else
  final_source="$app_dir/versions/$release_tag"
  [[ ! -e "$final_source" ]] || fail "Cbmix $release_tag is already installed at $final_source; remove that version directory before reinstalling"
  mkdir -p "$app_dir/versions"

  tools_dir="$app_dir/tools"
  if [[ ! -x "$tools_dir/node_modules/.bin/pnpm" ]]; then
    mkdir -p "$tools_dir"
    npm install --prefix "$tools_dir" --no-audit --no-fund --no-save "pnpm@$PNPM_VERSION" \
      || fail 'could not install the required pnpm version via npm'
  fi
  pnpm="$tools_dir/node_modules/.bin/pnpm"
  archive="$workdir/cbmix-source.tar.gz"
  source_url="https://github.com/$REPOSITORY/archive/refs/tags/$release_tag.tar.gz"
  curl --fail --silent --show-error --location --retry 3 --connect-timeout 15 \
    "$source_url" --output "$archive" || fail "could not download source for $release_tag"

  build_root="$workdir/source"
  mkdir -p "$build_root"
  tar -xzf "$archive" -C "$build_root" --strip-components=1 \
    || fail 'could not unpack the Cbmix source archive'
  "$pnpm" --dir "$build_root" install --frozen-lockfile \
    || fail 'dependency installation failed; check the Node.js version, available storage, and platform-native dependencies'
  "$pnpm" --dir "$build_root" run build \
    || fail 'Cbmix source build failed; this platform may not provide all required native dependencies'

  mv "$build_root" "$final_source"
  launcher="$bin_dir/cbmix-web"
  launcher_tmp=$(mktemp "$bin_dir/.cbmix-web.XXXXXX")
  {
    printf '#!/usr/bin/env bash\nset -Eeuo pipefail\n'
    printf 'cd %q\n' "$final_source"
    printf 'exec %q start:web "$@"\n' "$pnpm"
  } > "$launcher_tmp"
  chmod 0755 "$launcher_tmp"
  mv -f "$launcher_tmp" "$launcher"

  printf 'Installed Cbmix %s browser Web UI from source.\n' "${release_tag#cbmix-v}"
  printf 'Start the server with: %s --no-open\n' "$launcher"
  printf 'Then open http://127.0.0.1:3080 in a browser on this device.\n'
  printf 'This is the Web UI, not the native Electron desktop app.\n'
fi

case ":${PATH}:" in
  *":$bin_dir:"*) ;;
  *) printf 'Add %s to PATH, or run the printed launcher path directly.\n' "$bin_dir" ;;
esac
