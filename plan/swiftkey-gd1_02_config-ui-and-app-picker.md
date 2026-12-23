# swiftkey-gd1_02 — Giao diện cấu hình GPUI + materiant, ghi phím tắt và menu chọn ứng dụng

| Thuộc tính | Giá trị |
|---|---|
| Trạng thái | ✅ (22/12/2026) |
| Model | opus |
| Repo | swiftkey |
| Cỡ | M (~800 dòng) |
| Phụ thuộc | `swiftkey-gd1_01` |
| Quyết định áp dụng | D-6, D-13, D-16, D-17, D-20, D-25, D-31, S-2, S-3 |
| Phụ thuộc mới | `materiant`, `devtool` (nội bộ workspace) |
| File đụng tới | `crates/ui/**`, `start.sh`, `build.sh` (MỚI) |

## 1. Làm gì
- Xây dựng cửa sổ `swiftkey-ui` (`GPUI` + `materiant` + `devtool`, đóng cửa sổ = `exit(0)` trả sạch RAM về 0 MB).
- Trang **Chung & Telex**: bật/tắt tiếng Việt, ngôn ngữ giao diện (`Tiếng Việt` / `English`), giao diện (`Sáng` / `Tối` / `Hệ thống`), tuỳ chọn Telex (đặt dấu mới `oà, uý`, tự khôi phục từ tiếng Anh, bỏ qua URL/đường dẫn), thẻ kiểm tra trạng thái hệ thống (`/dev/uinput`, GNOME Focus Bridge kèm nút cài đặt nhanh).
- Trang **Phím tắt**: dòng chuyển nhanh `VI / EN` (mặc định `Ctrl+Shift`), hộp thoại ghi phím tắt kiểu `fastcast` (bắt được cả nhấn-nhả `Ctrl+Shift`, `Alt+Shift` lẫn `Ctrl+Space`…, kiểm phím hệ thống giữ, menu `⋯` gồm Gỡ · Lịch sử · Về mặc định).
- Trang **Ứng dụng loại trừ (Tự chuyển EN)**: 2 công tắc ghim sẵn (`Tìm kiếm hệ thống GNOME Overview` & `App Center`), danh sách ứng dụng đã thêm (icon, tên, mã `wmClass`, bật/tắt từng dòng, xoá), hộp thoại **`+ Thêm ứng dụng`** dùng `VirtualList` + `LruImageCache` lọc theo nguồn (Tất cả / Đang mở & Vừa dùng / Đã cài đặt).

## 2. Không làm trong task này
- Chưa xử lý gõ tắt (Macro) hay thống kê số từ gõ.

## 6. Nghiệm thu
- C1 `[opus-unit]`: Bộ ghi phím `recorder` bắt đúng tổ hợp modifier-only khi nhấn-nhả ≥ 2 phím bổ trợ (`Ctrl+Shift`) và bắt đúng tổ hợp `Ctrl+Space` khi nhấn thêm phím thường.
- C2 `[opus-run]`: Build sạch `cargo build`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo deny check licenses`, `node ../tools/check-size.mjs`.
