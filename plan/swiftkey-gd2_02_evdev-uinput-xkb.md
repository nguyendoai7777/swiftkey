# swiftkey-gd2_02 — Bảng XKB Unicode `~/.config/xkb`, luồng `evdev` ↔ `uinput` và gói `.deb`

| Thuộc tính | Giá trị |
|---|---|
| Trạng thái | ◐ (đã xong XKB `~/.config/xkb/symbols/us` + luồng `evdev` ↔ `uinput` trực tiếp; còn đóng gói `.deb`) |
| Model | opus |
| Repo | swiftkey |
| Cỡ | M (~750 dòng) |
| Phụ thuộc | `swiftkey-gd2_01` |
| Quyết định áp dụng | D-2, D-21, D-31, S-1, S-2, S-3 |
| Phụ thuộc mới | `libc` (MIT / Apache-2.0) |
| File đụng tới | `crates/core/src/xkb.rs`, `crates/daemon/src/{uinput_dev,evdev_keymap,hotkey_listener}.rs`, `packaging/linux/**` |

## 1. Làm gì
- Sinh tệp `~/.config/xkb/symbols/swiftkey_vn` + `rules/evdev` ánh xạ 134 ký tự tiếng Việt sang mã phím mở rộng, kích hoạt qua `gsettings` trên GNOME Wayland.
- Đọc bàn phím vật lý qua `evdev`, chạy Raw Pass-through 1:1 khi ở chế độ EN / ứng dụng loại trừ, chạy máy Telex và phát `KEY_BACKSPACE` + phím Unicode qua `/dev/uinput` khi ở chế độ VI; bắt tổ hợp chuyển nhanh (`Ctrl+Shift` hoặc phím custom) ngay trên luồng sự kiện.
- Đóng gói `swiftkey_<version>_linux_amd64.deb` kèm `/etc/udev/rules.d/99-swiftkey-uinput.rules` và GNOME Focus Bridge.

## 2. Không làm trong task này
- Chưa hỗ trợ compositor ngoài GNOME Wayland.
