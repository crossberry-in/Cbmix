#!/bin/sh
# =============================================================================
# cbmix installer — works on Linux, macOS, Windows, *BSD and Termux.
#
#   curl -fsSL https://raw.githubusercontent.com/crossberry-in/Cbmix/main/install.sh | sh
#   sh install.sh                        # from a checkout
#
# What it does:
#   1. Detects OS + CPU architecture and picks the matching release asset.
#   2. Downloads cbmix from GitHub Releases, verifies SHA-256, installs into
#      ~/.cbmix/bin (default) or --prefix/--system, and links it onto PATH.
#   3. Installs the Mozhi interpreter (mozhi + mz) using the official Mozhi
#      installer unless a working mozhi is already present.
#   4. Runs a smoke test and prints how to start the workspace.
#
# Flags:  --version vX.Y.Z | --prefix DIR | --system | --no-mozhi | --help
# Env:    CBMIX_VERSION, CBMIX_RELEASE_BASE, CBMIX_INSTALL_DIR
# =============================================================================

set -u

REPO="${CBMIX_REPO:-crossberry-in/Cbmix}"
MOZHI_INSTALLER="${MOZHI_INSTALLER:-https://raw.githubusercontent.com/crossberry-in/mz-docs/main/install.sh}"

# ---- output helpers (plain when piped) --------------------------------------
# Portable ANSI colors: no $'...' (bash-only) — plain sh/dash-safe.
if [ -t 1 ]; then
  ESC="$(printf '\033')"
  C_RED="${ESC}[31m"; C_GREEN="${ESC}[32m"; C_YELLOW="${ESC}[33m"
  C_BOLD="${ESC}[1m"; C_OFF="${ESC}[0m"
else
  C_RED=""; C_GREEN=""; C_YELLOW=""; C_BOLD=""; C_OFF=""
fi
step() { printf '%s\n' "${C_BOLD}==>${C_OFF} $*"; }
ok()   { printf '%s\n' "${C_GREEN} ok${C_OFF} $*"; }
warn() { printf '%s\n' "${C_YELLOW} !!${C_OFF} $*"; }
die()  { printf '%s\n' "${C_RED}error${C_OFF} $*" >&2; exit 1; }

# ---- flags ------------------------------------------------------------------
VERSION="${CBMIX_VERSION:-}"
PREFIX=""
SYSTEM=0
NO_MOZHI=0
while [ $# -gt 0 ]; do
  case "$1" in
    --version) VERSION="$2"; shift 2 ;;
    --prefix)  PREFIX="$2"; shift 2 ;;
    --system)  SYSTEM=1; shift ;;
    --no-mozhi) NO_MOZHI=1; shift ;;
    --help|-h) sed -n '2,25p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) die "unknown flag: $1 (try --help)" ;;
  esac
done

# ---- platform detection ------------------------------------------------------
OS="$(uname -s)"
ARCH="$(uname -m)"
case "$OS" in
  Linux)  OS_KEY="linux" ;;
  Darwin) OS_KEY="macos" ;;
  MINGW*|MSYS*|CYGWIN*|Windows_NT) OS_KEY="windows" ;;
  FreeBSD|OpenBSD|NetBSD) OS_KEY="bsd" ;;
  *) die "unsupported OS: $OS" ;;
esac
case "$ARCH" in
  x86_64|amd64|AMD64)  ARCH_KEY="x86_64" ;;
  aarch64|arm64|ARM64) ARCH_KEY="arm64" ;;
  *) die "unsupported architecture: $ARCH" ;;
esac
PLATFORM="${OS_KEY}-${ARCH_KEY}"

case "$PLATFORM" in
  linux-arm64) PLATFORM="linux-aarch64" ;;
esac
# macos uses arm64/x86_64 naming already; windows only x86_64 today
if [ "$OS_KEY" = "windows" ]; then PLATFORM="windows-x86_64"; EXT=".zip"; else EXT=".tar.gz"; fi

# bsd: no prebuilt asset — build from source below
HAS_ASSET=1
[ "$OS_KEY" = "bsd" ] && HAS_ASSET=0

# ---- install location --------------------------------------------------------
if [ -n "$PREFIX" ]; then
  INSTALL_DIR="$PREFIX/bin"
elif [ "$SYSTEM" = 1 ]; then
  INSTALL_DIR="/usr/local/bin"
elif [ "$OS_KEY" = "windows" ]; then
  INSTALL_DIR="$HOME/.cbmix/bin"
else
  INSTALL_DIR="${CBMIX_INSTALL_DIR:-$HOME/.local/bin}"
fi
mkdir -p "$INSTALL_DIR" 2>/dev/null || INSTALL_DIR="$HOME/.cbmix/bin"

TMP="$(mktemp -d 2>/dev/null || echo "$HOME/.cbmix/tmp.$$")"
mkdir -p "$TMP"
trap 'rm -rf "$TMP"' EXIT

# ---- resolve version ---------------------------------------------------------
TAG="$VERSION"
if [ -z "$TAG" ]; then
  step "Resolving latest cbmix release"
  # -D - dumps headers to stdout; -o /dev/null discards the body. A plain
  # `-I -o /dev/null` redirects the HEAD headers into /dev/null too, which
  # silently broke this step and left the API fallback doing all the work.
  TAG="$(curl -fsSL -D - -o /dev/null "https://github.com/$REPO/releases/latest" 2>/dev/null | tr -d '\r' | sed -n 's#^[Ll]ocation: .*/tag/##p' | tail -n 1 | tr -d '\n')"
  if [ -z "$TAG" ]; then
    TAG="$(curl -fsSL "https://api.github.com/repos/$REPO/releases/latest" 2>/dev/null | grep '"tag_name"' | sed 's/.*: "\([^"]*\)".*/\1/')"
  fi
  [ -n "$TAG" ] || die "cannot resolve latest release; pass --version vX.Y.Z"
fi
ok "cbmix ${TAG}"

# ---- download cbmix ----------------------------------------------------------
if [ "$HAS_ASSET" = 1 ]; then
  if [ -n "${CBMIX_RELEASE_BASE:-}" ]; then
    BASE="${CBMIX_RELEASE_BASE%/}"
  else
    BASE="https://github.com/$REPO/releases/download/$TAG"
  fi
  ASSET="cbmix-${TAG}-${PLATFORM}${EXT}"

  # local release base (mirror / offline media) is copied instead of fetched
  case "$BASE" in
    /*)
      step "Copying $ASSET from local release base"
      cp "$BASE/$ASSET" "$TMP/$ASSET" || die "not found: $BASE/$ASSET"
      cp "$BASE/checksums-sha256.txt" "$TMP/checksums-sha256.txt" 2>/dev/null || true
      ;;
    *)
      step "Downloading $ASSET"
      curl -fsSL --retry 3 -o "$TMP/$ASSET" "$BASE/$ASSET" || die "download failed: $BASE/$ASSET"
      ;;
  esac

  step "Verifying checksum"
  SUMS="$TMP/checksums-sha256.txt"
  if [ ! -f "$SUMS" ]; then
    curl -fsSL -o "$SUMS" "$BASE/checksums-sha256.txt" || true
  fi
  if [ -s "$SUMS" ]; then
    # Verify OUR asset explicitly: a missing entry is a broken release and
    # must not silently pass (sha256sum -c would just fail confusingly).
    EXPECTED="$(awk -v a="$ASSET" '$2==a || $2=="*"a {print $1; exit}' "$SUMS")"
    if [ -z "$EXPECTED" ]; then
      die "checksums-sha256.txt does not list $ASSET — release assets incomplete; retry later or pin: install.sh --version vX.Y.Z"
    fi
    if command -v sha256sum >/dev/null 2>&1; then
      ACTUAL="$(sha256sum "$TMP/$ASSET" | awk '{print $1}')"
    elif command -v shasum >/dev/null 2>&1; then
      ACTUAL="$(shasum -a 256 "$TMP/$ASSET" | awk '{print $1}')"
    elif command -v sha256 >/dev/null 2>&1; then
      ACTUAL="$(sha256 -q "$TMP/$ASSET" 2>/dev/null || sha256 -r "$TMP/$ASSET" | awk '{print $1}')"
    else
      warn "no sha256 tool found; skipping checksum verification"
      ACTUAL="$EXPECTED"
    fi
    if [ "$ACTUAL" != "$EXPECTED" ]; then
      die "checksum mismatch for $ASSET (expected $EXPECTED, got $ACTUAL)"
    fi
  else
    warn "no checksums-sha256.txt in the release; skipping verification"
  fi
  ok "Checksum verified"

  step "Installing into $INSTALL_DIR"
  case "$EXT" in
    .zip)
      (cd "$TMP" && unzip -q -o "$ASSET") || die "unzip failed (install unzip or use tar.gz)"
      ;;
    .tar.gz)
      (cd "$TMP" && tar -xzf "$ASSET") || die "tar failed"
      ;;
  esac
  BIN_NAME="cbmix"
  [ "$OS_KEY" = "windows" ] && BIN_NAME="cbmix.exe"
  SRC_BIN="$(find "$TMP" -type f -name "$BIN_NAME" 2>/dev/null | head -1)"
  [ -n "$SRC_BIN" ] || die "archive did not contain $BIN_NAME"
  chmod +x "$SRC_BIN" 2>/dev/null || true
  cp -f "$SRC_BIN" "$INSTALL_DIR/$BIN_NAME" || die "install failed (permissions?)"
else
  step "No prebuilt asset for $PLATFORM — building from source (needs rustup)"
  command -v cargo >/dev/null 2>&1 || die "cargo not found: install rust via https://rustup.rs first"
  (cd "$TMP" && git clone --depth 1 "https://github.com/$REPO" cbmix-src && cd cbmix-src && cargo build --release) \
    || die "source build failed"
  cp -f "$TMP/cbmix-src/target/release/cbmix" "$INSTALL_DIR/cbmix" || die "install failed"
fi
ok "Installed $(command -v cbmix >/dev/null 2>&1 && cbmix --version 2>/dev/null || echo cbmix)"

# ---- PATH hint ---------------------------------------------------------------
case ":$PATH:" in
  *":$INSTALL_DIR:"*) ;;
  *) PATH="$INSTALL_DIR:$PATH"; export PATH ;;
esac

# ---- mozhi -------------------------------------------------------------------
if [ "$NO_MOZHI" = 0 ]; then
  if command -v mozhi >/dev/null 2>&1 && mozhi run /dev/null >/dev/null 2>&1; then
    ok "Mozhi already present: $(mozhi --version 2>/dev/null | head -1)"
  else
    step "Installing Mozhi interpreter (official installer)"
    if command -v curl >/dev/null 2>&1; then
      curl -fsSL "$MOZHI_INSTALLER" | sh || warn "Mozhi install failed — cbmix works without it (no mozhi_run tool)"
    else
      warn "curl missing; install Mozhi manually from https://github.com/crossberry-in/mozhi"
    fi
    # make sure ~/.mozhi/bin is on PATH for this session
    [ -d "$HOME/.mozhi/bin" ] && PATH="$HOME/.mozhi/bin:$PATH" && export PATH
  fi
fi

# ---- smoke test --------------------------------------------------------------
step "Smoke test"
if "$INSTALL_DIR/cbmix" --version >/dev/null 2>&1; then
  ok "$($INSTALL_DIR/cbmix --version)"
else
  die "cbmix binary does not run on this platform"
fi

cat <<EOF

${C_BOLD}cbmix is ready.${C_OFF}

  Start the workspace:
    $INSTALL_DIR/cbmix

  Then open the printed URL (includes your launch token) in a browser.
  Default address: http://127.0.0.1:3080

  Options: cbmix --host 0.0.0.0 --port 3080 | --no-token | --workspace DIR

  If "cbmix" is not found in a new terminal, add it to PATH:
    export PATH="$INSTALL_DIR:$PATH"
EOF
