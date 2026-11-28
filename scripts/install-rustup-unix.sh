#!/usr/bin/env bash
set -euo pipefail

cargo_bin="${CARGO_HOME:-$HOME/.cargo}/bin"
rustup_home="${RUSTUP_HOME:-$HOME/.rustup}"

if ! command -v rustup >/dev/null 2>&1; then
  installer="$(mktemp)"
  cleanup() {
    rm -f "$installer"
  }
  trap cleanup EXIT
  curl --proto '=https' --tlsv1.2 --fail --silent --show-error \
    https://sh.rustup.rs --output "$installer"
  sh "$installer" -y --profile minimal --default-toolchain none
fi

export PATH="$cargo_bin:$PATH"
if [[ -n "${GITHUB_PATH:-}" ]]; then
  printf '%s\n' "$cargo_bin" >> "$GITHUB_PATH"
fi

if [[ $# -gt 0 ]]; then
  toolchain="$1"
  shift
  # Hosted runner images can ship a partially installed or conflicting
  # toolchain (e.g. leftover bin/cargo-clippy on macos-15). When rustup
  # cannot recover in place, remove that toolchain directory and retry cleanly.
  if ! rustup toolchain install "$toolchain" "$@"; then
    rustup toolchain uninstall "$toolchain" || true
    rm -rf "${rustup_home}/toolchains/${toolchain}" "${rustup_home}/toolchains/${toolchain}-"*
    rustup toolchain install "$toolchain" "$@"
  fi
fi

rustup --version
