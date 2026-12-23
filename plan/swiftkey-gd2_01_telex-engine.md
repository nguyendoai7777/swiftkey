# swiftkey-gd2_01 — Máy trạng thái Telex thuần viết từ con số 0

| Thuộc tính | Giá trị |
|---|---|
| Trạng thái | ✅ (22/12/2026) |
| Model | opus |
| Repo | swiftkey |
| Cỡ | M (~650 dòng) |
| Phụ thuộc | `swiftkey-gd1_02` |
| Quyết định áp dụng | D-31, S-1 |
| Phụ thuộc mới | — |
| File đụng tới | `crates/core/src/telex/**` (MỚI) |

## 0. Bàn giao từ swiftkey-gd1_02 (22/12/2026)

<!-- handoff: swiftkey-gd1_02 -->

- **Đã có sẵn để dùng**:
  - `crates/core/src/config.rs`: `TelexConfig { modern_tone, free_tone, auto_restore_english, bypass_urls }`, `RuntimeMode` (tự chuyển EN khi khớp `excludedApps` / `GNOME Overview` / `App Center` và khôi phục khi rời đi).
  - `crates/core/src/hotkey.rs`: `Hotkey` (mặc định `Ctrl+Shift`), `HotkeyBinding` kèm lịch sử.
  - `crates/daemon/src/main.rs` & `state.rs`: daemon đơn luồng (`RssAnon` ~436 kB, binary release 3.0 MB), khay SNI, cầu nối D-Bus `com.sandtechs.Swiftkey` ↔ `swiftkey-focus@sandtechs.com`.
  - `crates/ui/`: hoàn chỉnh 3 trang (`Chung`, `Phím tắt`, `Ứng dụng loại trừ`) và `AppPicker` (`VirtualList` + `LruImageCache`).
- **Soát lại khi làm**: giữ trần cỡ tệp ≤ 500 dòng (`node ../tools/check-size.mjs`), 100% unit test cho mọi tổ hợp nguyên âm + thanh điệu Telex.

## 1. Làm gì
- Tự viết bộ máy Telex thuần (không VNI, không phụ thuộc ngoài) xuất lệnh `(backspaces: u8, replacement: &str)` trực tiếp không qua `preedit`.
- Hỗ trợ bỏ dấu tự do trong âm tiết, đổi vị trí dấu theo âm cuối (`tiến`, `hoàn`), chọn kiểu dấu `oà/òa`, gõ đúp phím dấu để khôi phục chữ gốc (`aa` → `â` → `aa`), tự huỷ biến đổi khi phát hiện URL / đường dẫn / chuỗi tiếng Anh không hợp lệ.

## 2. Không làm trong task này
- Chưa nối thiết bị phần cứng `evdev` (làm ở `swiftkey-gd2_02`).
