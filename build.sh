#!/usr/bin/env bash
# Build bản cài của swiftkey (Linux): ra ../release/swiftkey/swiftkey_<version>_linux_<arch>.deb kèm .sha256.
#   bash swiftkey/build.sh            build + đóng gói
#   bash swiftkey/build.sh -f         biên dịch lại mã của swiftkey
#   bash swiftkey/build.sh --draft    cho phép thiếu cargo-about (tên tệp có _draft)
set -euo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$repo"
until [ -f "$root/tools/script-lib.sh" ]; do
  [ "$root" != / ] || { echo "Không thấy gốc workspace xdesktop phía trên $repo" >&2; exit 1; }
  root="$(dirname "$root")"
done
. "$root/tools/script-lib.sh"

force=0
draft=""
for a in "$@"; do
  case "$a" in
    -f|--force) force=1 ;;
    --draft) draft=--draft ;;
    -h|--help|help) sed -n '2,/^set -euo/p' "$0" | grep '^#' | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "Không hiểu cờ: $a" >&2; exit 1 ;;
  esac
done

export CARGO_TARGET_DIR="$repo/target/release-build"
if [ "$force" = 1 ]; then
  cargo clean --manifest-path "$repo/Cargo.toml" --release -p swiftkey-core -p swiftkey-daemon -p swiftkey-ui || true
fi

cargo build --manifest-path "$repo/Cargo.toml" --release -p swiftkey-daemon -p swiftkey-ui
bash "$repo/packaging/linux/build-deb.sh" "$CARGO_TARGET_DIR/release" "$root/release/swiftkey" $draft
