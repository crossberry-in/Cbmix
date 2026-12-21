#!/usr/bin/env bash
set -Eeuo pipefail

readonly REPOSITORY='crossberry-in/Cbmix'
readonly ASSET='cbmix-linux-x86_64.AppImage'

usage() {
  cat <<'EOF'
Install Cbmix for Linux x86_64 without administrator privileges.

Usage:
  ./install.sh [--yes] [--tag cbmix-vVERSION] [--prefix DIRECTORY]

By default the script asks for confirmation, installs the latest stable GitHub
release under ~/.local, and verifies the AppImage against the release checksum.
Use --tag to install a specific release (including a prerelease). Set
CBMIX_PREFIX to change the default install prefix.

Examples:
  ./install.sh
  ./install.sh --tag cbmix-v0.3.0-rc.4
  curl -fsSL https://raw.githubusercontent.com/crossberry-in/Cbmix/main/install.sh | bash
EOF
}

fail() {
  printf 'Cbmix installer: %s\n' "$*" >&2
  exit 1
}

yes=false
tag=''
prefix="${CBMIX_PREFIX:-${HOME:?HOME is not set}/.local}"
while (($#)); do
  case "$1" in
    --yes|-y)
      yes=true
      shift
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

[[ "$(uname -s)" == Linux ]] || fail 'this installer currently supports Linux only'
case "$(uname -m)" in
  x86_64|amd64) ;;
  *) fail 'this release currently supports Linux x86_64 only' ;;
esac
[[ "$prefix" == /* ]] || fail '--prefix must be an absolute path'
for command in curl sha256sum awk install mktemp; do
  command -v "$command" >/dev/null 2>&1 || fail "required command not found: $command"
done

if [[ -n "$tag" ]]; then
  [[ "$tag" =~ ^cbmix-v[0-9][0-9A-Za-z.+-]*$ ]] || fail 'release tags must look like cbmix-v1.2.3'
  release_endpoint="https://api.github.com/repos/$REPOSITORY/releases/tags/$tag"
else
  release_endpoint="https://api.github.com/repos/$REPOSITORY/releases/latest"
fi

if [[ "$yes" != true ]]; then
  printf 'Install Cbmix from the GitHub release under %s? [y/N] ' "$prefix"
  read -r answer
  [[ "$answer" == [yY] || "$answer" == [yY][eE][sS] ]] || {
    printf 'Cancelled.\n'
    exit 0
  }
fi

workdir=$(mktemp -d "${TMPDIR:-/tmp}/cbmix-install.XXXXXX")
trap 'rm -rf "$workdir"' EXIT
release_json="$workdir/release.json"
curl --fail --silent --show-error --location --retry 3 --connect-timeout 15 \
  --header 'Accept: application/vnd.github+json' \
  --header 'X-GitHub-Api-Version: 2022-11-28' \
  "$release_endpoint" --output "$release_json" || fail 'could not retrieve the GitHub release; check the tag and network connection'

if command -v python3 >/dev/null 2>&1; then
  release_tag=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1], encoding="utf-8"))["tag_name"])' "$release_json")
else
  fail 'python3 is required to read GitHub release metadata'
fi
[[ "$release_tag" =~ ^cbmix-v[0-9][0-9A-Za-z.+-]*$ ]] || fail 'GitHub returned an unexpected release tag'
if [[ -n "$tag" && "$release_tag" != "$tag" ]]; then
  fail "requested '$tag' but GitHub returned '$release_tag'"
fi

release_base="https://github.com/$REPOSITORY/releases/download/$release_tag"
image="$workdir/$ASSET"
checksums="$workdir/checksums.txt"
curl --fail --silent --show-error --location --retry 3 --connect-timeout 15 \
  "$release_base/$ASSET" --output "$image" || fail "release $release_tag has no $ASSET asset"
curl --fail --silent --show-error --location --retry 3 --connect-timeout 15 \
  "$release_base/checksums.txt" --output "$checksums" || fail "release $release_tag has no checksum file"

expected=$(awk -v asset="$ASSET" '$2 == asset { print $1; found++ } END { if (found != 1) exit 1 }' "$checksums") \
  || fail "checksum file does not contain exactly one entry for $ASSET"
[[ "$expected" =~ ^[a-fA-F0-9]{64}$ ]] || fail 'release checksum is not a SHA-256 digest'
actual=$(sha256sum "$image" | awk '{print $1}')
[[ "${actual,,}" == "${expected,,}" ]] || fail 'SHA-256 verification failed; refusing to install the downloaded file'

app_dir="$prefix/opt/cbmix"
bin_dir="$prefix/bin"
app_path="$app_dir/cbmix.AppImage"
launcher="$bin_dir/cbmix"
mkdir -p "$app_dir" "$bin_dir"
install -m 0755 "$image" "$app_path.tmp"
mv -f "$app_path.tmp" "$app_path"
printf -v quoted_app_path '%q' "$app_path"
launcher_tmp=$(mktemp "$bin_dir/.cbmix.XXXXXX")
{
  printf '#!/usr/bin/env bash\n'
  printf 'exec %s "$@"\n' "$quoted_app_path"
} > "$launcher_tmp"
chmod 0755 "$launcher_tmp"
mv -f "$launcher_tmp" "$launcher"

printf 'Installed Cbmix %s.\n' "${release_tag#cbmix-v}"
printf 'Run it with: %s\n' "$launcher"
case ":${PATH}:" in
  *":$bin_dir:"*) ;;
  *) printf 'Add %s to PATH if needed.\n' "$bin_dir" ;;
esac
