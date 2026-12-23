# swiftkey-gd1_01 — Khung workspace, lõi cấu hình / phím tắt / IPC và daemon khay

| Thuộc tính | Giá trị |
|---|---|
| Trạng thái | ✅ (22/12/2026) |
| Model | opus |
| Repo | swiftkey |
| Cỡ | M (~750 dòng) |
| Phụ thuộc | — |
| Quyết định áp dụng | D-2, D-3, D-13, D-18, D-31, S-1, S-2, S-3 |
| Phụ thuộc mới | `serde`, `serde_json`, `toml`, `log`, `tokio` (`rt`), `zbus` (MIT / Apache-2.0) |
| File đụng tới | `Cargo.toml`, `deny.toml`, `i18n/{vi,en}.toml`, `crates/core/**`, `crates/daemon/**`, `packaging/gnome-extension/**` (MỚI) |

## 1. Làm gì
- Khởi tạo Cargo workspace 3 crate (`swiftkey-core`, `swiftkey-daemon`, `swiftkey-ui`), `i18n/{vi,en}.toml` đồng bộ khoá.
- Xây dựng `swiftkey-core`: cấu hình nguyên tử `config.json` (camelCase), mô hình `Hotkey` hỗ trợ cả tổ hợp chỉ phím bổ trợ (`Ctrl+Shift` mặc định) lẫn phím chính + lịch sử ghi đè như `fastcast`, danh sách ứng dụng loại trừ (`excludedApps` + `excludeGnomeOverview` + `excludeAppCenter`), bộ quét `.desktop` + icon Linux, IPC Unix socket.
- Xây dựng `swiftkey-daemon` (bin `swiftkey`): vòng sự kiện đơn luồng nhẹ (~3 MB RAM), máy trạng thái tự động chuyển `VI ↔ EN` khi đổi focus sang ứng dụng loại trừ và khôi phục khi rời đi, khay hệ thống SNI (`VI` / `EN`), cầu nối D-Bus nhận tín hiệu từ GNOME Focus Bridge (`swiftkey-focus@sandtechs.com`).

## 2. Không làm trong task này
- Chưa grab bàn phím `evdev` / `uinput` (làm ở `swiftkey-gd2_02`).
- Giao diện `swiftkey-ui` chi tiết nằm ở `swiftkey-gd1_02`.

## 6. Nghiệm thu
- C1 `[opus-unit]`: Parse / format `Hotkey` với `Ctrl+Shift`, `Alt+Shift`, `Ctrl+Space`, từ chối phím đơn `A` hoặc 1 modifier đơn `Ctrl`; lưu lịch sử và `reset_default` đúng.
- C2 `[opus-unit]`: Đối chiếu focus với `GNOME Overview`, `App Center` (`snap-store`, `org.gnome.Software`, `firmware-updater`), và `excludedApps` theo cả `id` lẫn `wmClass`; rời app loại trừ thì khôi phục trạng thái `VI` trước đó.
- C3 `[opus-unit]`: Bộ khoá `vi.toml` và `en.toml` khớp nhau 100%; IPC round-trip qua Unix socket tạm.
