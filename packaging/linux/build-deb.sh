#!/usr/bin/env bash
# Đóng gói `.deb` cho swiftkey. Gói tên `swiftkey`, nên cài bản có version cao hơn là đè lên bản đang cài.
#   bash packaging/linux/build-deb.sh <thư mục chứa exe release> <thư mục ra> [--draft]
# `--draft`: bỏ trang giấy phép khi thiếu cargo-about (tên tệp có `_draft`, không phát hành).
set -euo pipefail

bin="${1:?thiếu thư mục chứa exe}"
out="${2:?thiếu thư mục ra}"
draft="${3:-}"
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

for tool in dpkg-deb dpkg-shlibdeps; do
  command -v "$tool" >/dev/null || { echo "Thiếu $tool: sudo apt-get install dpkg-dev" >&2; exit 1; }
done

# Version gói: `<version>+<số commit>.<lần build>`. Build lại cùng một commit cũng phải ra số lớn hơn, không thì trình cài
# đặt coi là đã cài rồi. Lần build = số lớn nhất trong các bản đã đóng gói ở thư mục ra và bản đang cài trên máy, cộng 1.
version="$(sed -n '/^\[workspace.package\]/,/^\[workspace.dependencies\]/s/^version = "\(.*\)"/\1/p' "$repo/Cargo.toml")"
[ -n "$version" ] || { echo "Không đọc được version trong Cargo.toml" >&2; exit 1; }
version="$version+$(git -C "$repo" rev-list --count HEAD)"
arch="$(dpkg --print-architecture)"
last=0
while read -r built; do
  n="${built#"$version".}"
  if [ "$n" != "$built" ] && [[ "$n" =~ ^[0-9]+$ ]] && [ "$n" -gt "$last" ]; then last="$n"; fi
done < <(
  dpkg-query -W -f='${Version}\n' swiftkey 2>/dev/null || true
  for file in "$out"/swiftkey_*_linux_"$arch"*.deb; do
    name="${file##*/swiftkey_}"
    echo "${name%%_linux_*}"
  done
)
version="$version.$((last + 1))"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
# dpkg-shlibdeps chỉ chịu exe nằm trong thư mục gói đã có `DEBIAN/` (ở đây là `debian/swiftkey/`).
pkg="$work/debian/swiftkey"
share="$pkg/usr/share"

install -Dm755 "$bin/swiftkey" "$pkg/usr/bin/swiftkey"
install -Dm755 "$bin/swiftkey-ui" "$pkg/usr/bin/swiftkey-ui"
install -Dm644 "$repo/packaging/linux/swiftkey.desktop" "$share/applications/swiftkey.desktop"
for icon in "$repo"/packaging/linux/icons/*.png; do
  install -Dm644 "$icon" "$share/icons/hicolor/$(basename "$icon" .png)/apps/swiftkey.png"
done
for file in metadata.json extension.js; do
  install -Dm644 "$repo/packaging/gnome-extension/swiftkey-focus/$file" \
    "$share/swiftkey/gnome-extension/swiftkey-focus/$file"
done

suffix=""
if [ "$draft" = --draft ] && ! command -v cargo-about >/dev/null; then
  suffix="_draft"
else
  command -v cargo-about >/dev/null || { echo "Thiếu cargo-about: cargo install cargo-about --locked --features cli (hoặc --draft)" >&2; exit 1; }
  node "$repo/packaging/licenses/gen-licenses.mjs" "$share/doc/swiftkey"
fi

# Thư viện link trực tiếp do dpkg-shlibdeps tìm; phần còn lại GPUI nạp lúc chạy (dlopen) và lệnh cấp quyền.
touch "$work/debian/control"
mkdir -p "$pkg/DEBIAN"
# Cảnh báo "diversions" là của chính libc6 trên Ubuntu usr-merge, không sửa được từ gói này; cảnh báo khác vẫn in.
if ! (cd "$work" && dpkg-shlibdeps -O debian/swiftkey/usr/bin/swiftkey debian/swiftkey/usr/bin/swiftkey-ui) \
    >"$work/shlibs" 2>"$work/shlibs.log"; then
  cat "$work/shlibs.log" >&2
  exit 1
fi
grep -Ev 'diversions involved|diversion by libc6' "$work/shlibs.log" >&2 || true
linked="$(sed -n 's/^shlibs:Depends=//p' "$work/shlibs")"

chmod -R u=rwX,go=rX "$pkg"
cat > "$pkg/DEBIAN/control" <<CONTROL
Package: swiftkey
Version: $version
Section: utils
Priority: optional
Architecture: $arch
Maintainer: Sandtechs <https://sandtechs.com>
Homepage: https://sandtechs.com
Installed-Size: $(du -sk "$pkg/usr" | cut -f1)
Depends: $linked, libvulkan1, libwayland-client0, libfontconfig1, pkexec, acl
Recommends: mesa-vulkan-drivers
Description: Vietnamese Telex input method for Linux Wayland
 Types Vietnamese directly, without IBus and without preedit underline.
CONTROL

mkdir -p "$out"
deb="swiftkey_${version}_linux_${arch}${suffix}.deb"
dpkg-deb --root-owner-group --build "$pkg" "$out/$deb" >/dev/null
(cd "$out" && sha256sum "$deb" > "$deb.sha256")
echo "Đã đóng gói $out/$deb"
