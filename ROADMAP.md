# Lộ trình swiftkey

Quy ước task: `../.agents/rules/tasking-convention.md`. Việc treo: `plan/_backlog.md`. Quyết định riêng: `../.agents/rules/decisions-swiftkey.md` (S-*).

## GĐ1 — Khung 2 tiến trình, UI Config, Phím tắt & Tự chuyển EN theo App (S-1, S-2, S-3)

Mục tiêu: dựng xong khung `swiftkey` (daemon siêu nhẹ + khay SNI + GNOME Focus Bridge) và toàn bộ giao diện `swiftkey-ui` (cấu hình chung, tuỳ biến phím tắt kiểu `fastcast` hỗ trợ `Ctrl+Shift`, quản lý danh sách ứng dụng loại trừ tự chuyển về EN và loại bỏ preedit).

| Task | Mô tả | Phụ thuộc |
| --- | --- | --- |
| `plan/swiftkey-gd1_01_workspace-core-and-daemon.md` | Khung Cargo workspace (`core`, `daemon`, `ui`), cấu hình JSON, mô hình phím tắt `Hotkey` (`Ctrl+Shift` + lịch sử), quét `.desktop`, IPC Unix socket, khay SNI, GNOME Focus Bridge | — |
| `plan/swiftkey-gd1_02_config-ui-and-app-picker.md` | Giao diện `swiftkey-ui` (`GPUI` + `materiant`): trang Chung, hộp ghi phím tắt kiểu `fastcast`, trang Ứng dụng loại trừ (`GNOME Overview`, `App Center`) và hộp chọn App (Vừa dùng / Đang mở / Đã cài đặt) | `swiftkey-gd1_01` |

## GĐ2 — Máy trạng thái Telex từ con số 0 & Pipeline `evdev` + `uinput` + XKB Unicode (S-1)

Mục tiêu: hoàn thiện lõi gõ Telex thuần không qua IBus, ánh xạ 134 ký tự tiếng Việt trong `~/.config/xkb/` và đóng gói `.deb`.

| Task | Mô tả | Phụ thuộc |
| --- | --- | --- |
| `plan/swiftkey-gd2_01_telex-engine.md` | Máy trạng thái Telex thuần viết từ 0 trong `swiftkey-core` (bỏ dấu tự do, hoàn tác dấu lặp, chuẩn `oà`/`òa`, tự ngắt Telex khi gặp URL / đường dẫn / từ tiếng Anh) | `swiftkey-gd1_02` |
| `plan/swiftkey-gd2_02_evdev-uinput-xkb.md` | Sinh cấu hình `~/.config/xkb/` (134 ký tự tiếng Việt), luồng `evdev` → Telex / Raw Pass-through → `uinput`, bắt phím tắt `Ctrl+Shift` toàn cục ở tầng `evdev`, đóng gói `.deb` kèm udev rule | `swiftkey-gd2_01` |
