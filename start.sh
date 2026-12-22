#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

if ! command -v cargo >/dev/null; then
  export PATH="$HOME/.cargo/bin:/opt/homebrew/opt/rustup/bin:/usr/local/opt/rustup/bin:$PATH"
fi
cargo --version
npm --prefix frontend ci --no-audit --no-fund
npm --prefix frontend run build
exec npx --yes @tauri-apps/cli@^2 dev "$@"
