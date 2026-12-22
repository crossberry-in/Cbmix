#!/usr/bin/env bash
set -Eeuo pipefail

readonly REPOSITORY='crossberry-in/Cbmix'
readonly DESKTOP_ASSET='cbmix-linux-x86_64.AppImage'
readonly PNPM_VERSION='11.28.5'

usage() {
  cat <<'EOF'
Install a native Cbmix Electron desktop package, or install the browser Web UI
from source on Android/Termux and systems without a published desktop package.

Usage:
  ./install.sh [--yes] [--mode auto|desktop|web] [--tag cbmix-vVERSION] [--prefix DIRECTORY]

Mode auto selects native assets on Linux x86_64, macOS arm64/x64, and Windows x64.
Those Electron packages include their Node runtime, so a system Node.js install is
not required. Windows downloads the verified .exe for you to launch. Termux/Android,
Linux ARM, and unsupported platforms use the Web UI source mode, which requires
Node.js ^24.22.3 or >=26.13.1 plus npm and builds on the device.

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

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    fail 'required command not found: sha256sum or shasum'
  fi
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
native_target=''
if [[ -n "${TERMUX_VERSION:-}" || "${PREFIX:-}" == *com.termux* || -n "${ANDROID_ROOT:-}" ]]; then
  is_termux=true
fi
case "$os:$arch" in
  Linux:x86_64|Linux:amd64)
    [[ "$is_termux" == true ]] || native_target=linux-x86_64
    ;;
  Darwin:arm64|Darwin:aarch64) native_target=macos-arm64 ;;
  Darwin:x86_64|Darwin:amd64) native_target=macos-x86_64 ;;
  MINGW*:x86_64|MSYS*:x86_64|CYGWIN*:x86_64) native_target=windows-x86_64 ;;
esac
if [[ "$mode" == auto ]]; then
  if [[ -n "$native_target" ]]; then mode=desktop; else mode=web; fi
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
  [[ -n "$native_target" ]] || fail 'no native Cbmix desktop package is published for this OS/architecture; use --mode web if a supported Node.js runtime is available'
  for command in curl awk mktemp; do
    command -v "$command" >/dev/null 2>&1 || fail "required command not found: $command"
  done
  if ! command -v sha256sum >/dev/null 2>&1 && ! command -v shasum >/dev/null 2>&1; then
    fail 'required command not found: sha256sum or shasum'
  fi
  case "$native_target" in
    linux-x86_64) command -v install >/dev/null 2>&1 || fail 'required command not found: install' ;;
    macos-*)
      for command in hdiutil ditto open; do
        command -v "$command" >/dev/null 2>&1 || fail "required macOS command not found: $command"
      done
      ;;
    windows-x86_64) ;;
  esac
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
    printf 'Install the native Cbmix %s desktop package under %s? Node.js is bundled; no system Node.js is needed. [y/N] ' "$native_target" "$prefix"
  fi
  [[ -r /dev/tty && -w /dev/tty ]] || fail 'no interactive terminal is available; review the command and rerun with --yes to proceed non-interactively'
  read -r answer </dev/tty
  [[ "$answer" == [yY] || "$answer" == [yY][eE][sS] ]] || {
    printf 'Cancelled.\n'
    exit 0
  }
fi

workdir=$(mktemp -d "${TMPDIR:-/tmp}/cbmix-install.XXXXXX")
mounted_dmg=false
mountpoint=''
cleanup() {
  if [[ "$mounted_dmg" == true ]]; then hdiutil detach -quiet "$mountpoint" >/dev/null 2>&1 || true; fi
  rm -rf "$workdir"
}
trap cleanup EXIT
release_json="$workdir/release.json"
if [[ -z "$tag" ]]; then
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
  release_tag=$(awk -F '\"' '/^[[:space:]]*\"tag_name\"[[:space:]]*:/ { print $4; exit }' "$release_json")
fi
[[ "$release_tag" =~ ^cbmix-v[0-9][0-9A-Za-z.+-]*$ ]] || fail 'GitHub returned an unexpected release tag'
if [[ -n "$tag" && "$release_tag" != "$tag" ]]; then
  fail "requested '$tag' but GitHub returned '$release_tag'"
fi

app_dir="$prefix/opt/cbmix"
bin_dir="$prefix/bin"
mkdir -p "$app_dir" "$bin_dir"

if [[ "$mode" == desktop ]]; then
  case "$native_target" in
    linux-x86_64) desktop_asset='cbmix-linux-x86_64.AppImage' ;;
    macos-arm64) desktop_asset='cbmix-macos-arm64.dmg' ;;
    macos-x86_64) desktop_asset='cbmix-macos-x86_64.dmg' ;;
    windows-x86_64) desktop_asset='cbmix-windows-x86_64.exe' ;;
    *) fail "no native desktop asset configured for $native_target" ;;
  esac
  release_base="https://github.com/$REPOSITORY/releases/download/$release_tag"
  image="$workdir/$desktop_asset"
  checksums="$workdir/checksums.txt"
  curl --fail --silent --show-error --location --retry 3 --connect-timeout 15 \
    "$release_base/$desktop_asset" --output "$image" || fail "release $release_tag has no $desktop_asset asset"
  curl --fail --silent --show-error --location --retry 3 --connect-timeout 15 \
    "$release_base/checksums.txt" --output "$checksums" || fail "release $release_tag has no checksum file"

  expected=$(awk -v asset="$desktop_asset" '$2 == asset { print $1; found++ } END { if (found != 1) exit 1 }' "$checksums") \
    || fail "checksum file does not contain exactly one entry for $desktop_asset"
  [[ "$expected" =~ ^[a-fA-F0-9]{64}$ ]] || fail 'release checksum is not a SHA-256 digest'
  actual=$(sha256_file "$image")
  [[ "${actual,,}" == "${expected,,}" ]] || fail 'SHA-256 verification failed; refusing to install the downloaded file'

  case "$native_target" in
    linux-x86_64)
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
      printf 'Installed Cbmix %s Linux x86_64 AppImage.\n' "${release_tag#cbmix-v}"
      printf 'Run it with: %s\n' "$launcher"
      ;;
    macos-*)
      mountpoint="$workdir/dmg-mount"
      mkdir -p "$mountpoint"
      hdiutil attach -nobrowse -quiet -mountpoint "$mountpoint" "$image" || fail 'could not mount the Cbmix DMG'
      mounted_dmg=true
      apps=("$mountpoint"/*.app)
      (( ${#apps[@]} == 1 )) || fail 'Cbmix DMG did not contain exactly one application bundle'
      app_path="$HOME/Applications/Cbmix.app"
      mkdir -p "$HOME/Applications"
      ditto "${apps[0]}" "$app_path" || fail 'could not copy Cbmix into ~/Applications'
      hdiutil detach -quiet "$mountpoint" || fail 'could not unmount the Cbmix DMG'
      mounted_dmg=false
      launcher="$bin_dir/cbmix"
      launcher_tmp=$(mktemp "$bin_dir/.cbmix.XXXXXX")
      printf '#!/usr/bin/env bash\nexec open -a %q --args "$@"\n' "$app_path" > "$launcher_tmp"
      chmod 0755 "$launcher_tmp"
      mv -f "$launcher_tmp" "$launcher"
      printf 'Installed Cbmix %s in ~/Applications.\n' "${release_tag#cbmix-v}"
      printf 'Run it with: %s\n' "$launcher"
      printf 'This desktop build is unsigned; macOS may require right-click > Open on first launch.\n'
      ;;
    windows-x86_64)
      installer="$app_dir/$desktop_asset"
      cp "$image" "$installer"
      installer_path=$installer
      if command -v cygpath >/dev/null 2>&1; then installer_path=$(cygpath -w "$installer"); fi
      printf 'Downloaded and checksum-verified Cbmix %s Windows installer.\n' "${release_tag#cbmix-v}"
      printf 'Run the installer: %s\n' "$installer_path"
      printf 'This installer is unsigned; Windows SmartScreen may display a warning.\n'
      ;;
  esac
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

if [[ "$mode" == web || "$native_target" != windows-x86_64 ]]; then
  case ":${PATH}:" in
    *":$bin_dir:"*) ;;
    *) printf 'Add %s to PATH, or run the printed launcher path directly.\n' "$bin_dir" ;;
  esac
fi
