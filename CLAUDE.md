# swiftkey — bộ gõ tiếng Việt Telex Zero-IBus cho Linux Wayland

Repo git riêng trong workspace `xdesktop` (luật chung `../GEMINI.md` / `../CLAUDE.md`, quyết định riêng `../.agents/rules/decisions-swiftkey.md` — S-*).
Triết lý (S-1): **Zero-IBus + chỉ hỗ trợ Telex + tự viết từ con số 0** để xoá hoàn toàn `preedit` (gạch chân chữ đang gõ làm kẹt `Enter` ở URL bar trình duyệt và bắt bấm thêm phím mồi ở App Center / GNOME Search).

## Bố cục (Cargo workspace — 2 tiến trình theo S-2)

| Crate | Loại | Việc | Không được mang |
| --- | --- | --- | --- |
| `crates/core` — `swiftkey-core` | lib | Cấu hình JSON (`config.json` camelCase), mô hình phím tắt `Hotkey` (hỗ trợ cả tổ hợp chỉ modifier như `Ctrl+Shift` lẫn phím thường + lịch sử kiểu `fastcast`), danh sách ứng dụng loại trừ (`excludedApps`) + đối chiếu focus, quét `.desktop` Linux, i18n (`vi`/`en`), khung IPC Unix socket, lõi `TelexEngine` + bảng XKB Unicode `~/.config/xkb/symbols/us` (134 ký tự tiếng Việt) | UI, GPU, D-Bus |
| `crates/daemon` — bin `swiftkey` | bin | Tiến trình nền siêu nhẹ (`RssAnon` ~850 kB, 2 luồng): IPC server, khay hệ thống SNI (`VI` / `EN` outline), cầu nối D-Bus nhận sự kiện đổi cửa sổ từ GNOME Focus Bridge (`swiftkey-focus@sandtechs.com`), luồng thời gian thực `swiftkey-input` (`libc::poll` trên `evdev` ↔ `TelexEngine` ↔ `/dev/uinput`, lọc click chuột bằng `EVIOCSMASK` 0% CPU lúc di chuột), bật `swiftkey-ui` | GPUI, `materiant`, GTK |
| `crates/ui` — bin `swiftkey-ui` | bin | Cửa sổ cấu hình (GPUI + `materiant` + `devtool`): trang Chung, trang Phím tắt (hộp thoại ghi phím tắt kiểu `fastcast`, hỗ trợ nhấn-nhả `Ctrl+Shift`), trang Ứng dụng loại trừ (công tắc nhanh `GNOME Overview` + `App Center`, hộp chọn App Đang mở / Vừa dùng / Đã cài đặt). Đóng cửa sổ ⇒ `exit(0)` (0 MB RAM nền) | `evdev`, `uinput`, D-Bus trực tiếp |

Kèm `packaging/gnome-extension/swiftkey-focus@sandtechs.com/`: GNOME Shell Extension tàng hình (~50 dòng JS, không giao diện) nghe `notify::focus-window` và `Main.overview`, đẩy tín hiệu D-Bus sang `swiftkey` trong < 1 ms.

## Luật riêng

- Mọi định danh tiếng Anh; chữ hiển thị qua `i18n/{vi,en}.toml` (có test đối chiếu đủ khoá hai bên), viết hoa chữ cái đầu (D-13), không thêm `...` / `…` trên nhãn nút.
- Cấu hình lưu nguyên tử (ghi `.tmp` rồi `rename`), khoá JSON `camelCase`, giá trị enum `snake_case`, thêm trường có `#[serde(default)]`.
- Trần cỡ tệp (D-31): `.rs` ≤ 500 dòng (không tính khối `#[cfg(test)]` cuối tệp), test ≤ 800, hàm mới ≤ 80.
- Mã chỉ một OS gọi ⇒ gắn cùng `#[cfg(target_os = …)]` như chỗ gọi.
- Cửa sổ UI mở bằng `gpui_kit::open_window` với `..materiant::window::window_options()`, gọi `devtool::init(cx)` sau `materiant::init(cx)` (D-25).

## Lệnh

```bash
bash swiftkey/start.sh              # bản debug: build swiftkey + swiftkey-ui, chạy daemon + mở cửa sổ cài đặt
bash swiftkey/start.sh daemon       # chỉ chạy daemon khay ở chế độ dev
bash swiftkey/start.sh settings     # mở thẳng cửa sổ swiftkey-ui (tự chạy độc lập được nếu chưa bật daemon)
bash start.sh swiftkey              # gọi từ gốc workspace
bash swiftkey/build.sh              # build bản phát hành vào ../release/swiftkey/
```

Kiểm xanh:
```bash
cargo build
cargo clippy --all-targets -- -D warnings
cargo test
cargo deny check licenses
node ../tools/check-size.mjs
```
