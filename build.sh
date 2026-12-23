#!/usr/bin/env bash
# Build bản release của swiftkey (Linux x64): ra ../release/swiftkey/{swiftkey,swiftkey-ui} kèm .sha256.
set -euo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$repo"
until [ -f "$root/tools/script-lib.sh" ]; do
  [ "$root" != / ] || { echo "Không thấy gốc workspace xdesktop phía trên $repo" >&2; exit 1; }
  root="$(dirname "$root")"
done
. "$root/tools/script-lib.sh"

force=0
for a in "$@"; do
  case "$a" in
    -f|--force) force=1 ;;
    --draft) ;;
    -h|--help|help) sed -n '2,/^set -euo/p' "$0" | grep '^#' | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "Không hiểu cờ: $a" >&2; exit 1 ;;
  esac
done

export CARGO_TARGET_DIR="$repo/target/release-build"
if [ "$force" = 1 ]; then
  cargo clean --manifest-path "$repo/Cargo.toml" --release -p swiftkey-core -p swiftkey-daemon -p swiftkey-ui || true
fi

cargo build --manifest-path "$repo/Cargo.toml" --release -p swiftkey-daemon -p swiftkey-ui
out="$root/release/swiftkey"
mkdir -p "$out"
cp "$CARGO_TARGET_DIR/release/swiftkey" "$out/swiftkey"
cp "$CARGO_TARGET_DIR/release/swiftkey-ui" "$out/swiftkey-ui"
(cd "$out" && sha256sum swiftkey swiftkey-ui > swiftkey.sha256)
echo "Đã xuất bản build release tại $out"
