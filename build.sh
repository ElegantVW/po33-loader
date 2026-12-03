#!/usr/bin/env bash
# knock — build and, with "install", copy the binary into the Grove engine path.
# The ELF is never committed. Windows uses target/release/knock.exe.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")" && pwd)"
cd "$ROOT"
cargo build --release
BIN="$ROOT/target/release/knock"
echo "built: $BIN"
if [[ "${1:-}" == "install" ]]; then
  LIB="${HOME}/.local/lib/faeos"
  mkdir -p "$LIB"
  cp -f "$BIN" "$LIB/knock"
  chmod +x "$LIB/knock"
  echo "installed engine → $LIB/knock"
fi
