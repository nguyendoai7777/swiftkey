#!/usr/bin/env bash
# Mở swiftkey bản debug để xem tay: build `swiftkey` (daemon khay) + `swiftkey-ui` (cửa sổ cấu hình).
#   bash swiftkey/start.sh              chạy daemon nền + mở cửa sổ cấu hình (theo dõi mã)
#   bash swiftkey/start.sh daemon       chỉ chạy daemon khay
#   bash swiftkey/start.sh settings     chỉ mở cửa sổ swiftkey-ui
#   bash swiftkey/start.sh --no-watch   build rồi chạy một lần
#   bash swiftkey/start.sh --plans      chưa chia gói Free/Pro ⇒ in rỗng
set -euo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$repo"
until [ -f "$root/tools/script-lib.sh" ]; do
  [ "$root" != / ] || { echo "Không thấy gốc workspace xdesktop (tools/script-lib.sh) phía trên $repo" >&2; exit 1; }
  root="$(dirname "$root")"
done
. "$root/tools/script-lib.sh"
repo="$(xd_path "$repo")"
if ! command -v node >/dev/null 2>&1; then
  for d in "${HOME}/.local/share/fnm/aliases/default/bin" "${HOME}/.nvm/versions/node/"*/bin; do
    [ -x "$d/node" ] && export PATH="$d:$PATH" && break
  done
fi

xd_parse_watch "$@"
mode="both"
for a in "${xd_args[@]+"${xd_args[@]}"}"; do
  case "$a" in
    --plans) exit 0 ;;
    daemon|settings|both) mode="$a" ;;
    -h|--help|help) sed -n '2,/^set -euo/p' "$0" | grep '^#' | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "Không hiểu tham số: $a" >&2; exit 1 ;;
  esac
done

export CARGO_TARGET_DIR="$root/swiftkey/target/$(xd_target_name "$repo" swiftkey)"
dev="$root/swiftkey/target/dev"
mkdir -p "$dev"
export SWIFTKEY_DATA_DIR="$dev/data" SWIFTKEY_CONFIG_FILE="$dev/config.json"
export SWIFTKEY_GNOME_EXT_SRC="$repo/packaging/gnome-extension/swiftkey-focus@sandtechs.com"
echo "swiftkey từ $repo (chế độ: $mode, dữ liệu dev: $dev)"

swiftkey_dev_desktop_entry() {
  local dir="${XDG_DATA_HOME:-$HOME/.local/share}/applications" marker="X-Xdesktop-Dev=true"
  local file="$dir/swiftkey.dev.desktop"
  if [ -f "$file" ] && ! grep -qx "$marker" "$file"; then return 0; fi
  mkdir -p "$dir"
  cat > "$file.tmp" <<ENTRY
[Desktop Entry]
Type=Application
Name=Swiftkey (dev)
Exec=$CARGO_TARGET_DIR/debug/swiftkey-ui
Icon=preferences-desktop-keyboard
Terminal=false
Categories=Utility;Settings;
StartupWMClass=swiftkey.dev
$marker
ENTRY
  mv "$file.tmp" "$file"
}
[ "$(uname -s)" = Linux ] && swiftkey_dev_desktop_entry

m="$root/materiant"
watch_paths="$repo/crates|$repo/i18n|$repo/Cargo.toml|$m/src|$m/devtool|$m/assets|$m/vendor|$m/Cargo.toml"

case "$mode" in
  settings)
    xd_run_app --scope swiftkey.dev "$CARGO_TARGET_DIR/debug/swiftkey-ui" \
      "$watch_paths" \
      -- --manifest-path "$repo/Cargo.toml" -p swiftkey-ui
    ;;
  daemon)
    xd_run_app --scope swiftkey.dev --tree --also "$CARGO_TARGET_DIR/debug/swiftkey-ui" "$CARGO_TARGET_DIR/debug/swiftkey" \
      "$watch_paths" --replace --autostart \
      -- --manifest-path "$repo/Cargo.toml" -p swiftkey-daemon -p swiftkey-ui
    ;;
  both)
    xd_run_app --scope swiftkey.dev --tree --also "$CARGO_TARGET_DIR/debug/swiftkey-ui" "$CARGO_TARGET_DIR/debug/swiftkey" \
      "$watch_paths" --replace \
      -- --manifest-path "$repo/Cargo.toml" -p swiftkey-daemon -p swiftkey-ui
    ;;
esac
