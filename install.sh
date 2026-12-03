#!/bin/sh
# corten-cli installer — downloads the latest release binary for your platform.
# Usage: curl -fsSL https://raw.githubusercontent.com/yannick20/corten-cli/main/install.sh | sh
set -eu

REPO="yannick20/corten-cli"
BIN_NAME="corten"
INSTALL_DIR="${INSTALL_DIR:-$HOME/.local/bin}"

echo "▸ Installing corten-cli…"

OS=$(uname -s)
ARCH=$(uname -m)

case "$OS" in
  Linux) target_os="unknown-linux-musl" ;;
  Darwin) target_os="apple-darwin" ;;
  *) echo "✗ Unsupported OS: $OS" >&2; exit 1 ;;
esac

case "$ARCH" in
  x86_64) target_arch="x86_64" ;;
  arm64|aarch64) target_arch="aarch64" ;;
  *) echo "✗ Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac

TARGET="${target_arch}-${target_os}"

echo "▸ Fetching latest release for ${TARGET}…"
ASSET_URL=$(curl -fsSL "https://api.github.com/repos/${REPO}/releases/latest" \
  | grep -o "https://[^\"]*corten-${TARGET}[^\"]*" \
  | head -1)

if [ -z "$ASSET_URL" ]; then
  echo "✗ No release asset found for ${TARGET} — falling back to cargo install." >&2
  cargo install --git "https://github.com/${REPO}" || exit 1
  echo "✓ Installed via cargo — run 'corten --help'"
  exit 0
fi

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

echo "▸ Downloading ${ASSET_URL}…"
curl -fsSL "$ASSET_URL" -o "$TMP/corten.tar.gz"
tar -xzf "$TMP/corten.tar.gz" -C "$TMP"

mkdir -p "$INSTALL_DIR"
install -m 755 "$TMP/${BIN_NAME}" "$INSTALL_DIR/${BIN_NAME}"

echo "✓ Installed to ${INSTALL_DIR}/${BIN_NAME}"
if ! echo "$PATH" | grep -q "$INSTALL_DIR"; then
  echo "▸ Add it to your PATH:"
  echo "  echo 'export PATH=\"${INSTALL_DIR}:\$PATH\"' >> ~/.zshrc   # zsh"
  echo "  echo 'export PATH=\"${INSTALL_DIR}:\$PATH\"' >> ~/.bashrc  # bash"
fi
echo "▸ Next: corten login --url http://localhost:8080"
