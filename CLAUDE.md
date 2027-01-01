# swiftkey — bộ gõ tiếng Việt Telex Zero-IBus cho Linux Wayland, có bản Windows

Repo git riêng trong workspace `xdesktop` (luật chung `../GEMINI.md` / `../CLAUDE.md`, quyết định riêng `../.agents/rules/decisions-swiftkey.md` — S-*).
Triết lý (S-1): **Zero-IBus + chỉ hỗ trợ Telex + tự viết từ con số 0** để xoá hoàn toàn `preedit` (gạch chân chữ đang gõ làm kẹt `Enter` ở URL bar trình duyệt và bắt bấm thêm phím mồi ở App Center / GNOME Search).

## Bố cục (Cargo workspace — 2 tiến trình theo S-2)

| Crate | Loại | Việc | Không được mang |
| --- | --- | --- | --- |
| `crates/core` — `swiftkey-core` | lib | Cấu hình JSON (`config.json` camelCase), mô hình phím tắt `Hotkey` (hỗ trợ cả tổ hợp chỉ modifier như `Ctrl+Shift` lẫn phím thường + lịch sử kiểu `fastcast`), danh sách ứng dụng loại trừ (`excludedApps`) + đối chiếu focus, quét `.desktop` Linux, i18n (`vi`/`en`), khung IPC Unix socket, lõi `TelexEngine` + bảng XKB Unicode `~/.config/xkb/symbols/{us,gb}` (134 ký tự tiếng Việt) | UI, GPU, D-Bus |
| `crates/daemon` — bin `swiftkey` | bin | Tiến trình nền siêu nhẹ (`RssAnon` ~850 kB, 2 luồng): IPC server, khay hệ thống SNI (`VI` / `EN` outline), cầu nối D-Bus nhận sự kiện đổi cửa sổ từ GNOME Focus Bridge (`swiftkey-focus`), luồng thời gian thực `swiftkey-input` (`libc::poll` trên `evdev` ↔ `TelexEngine` ↔ `/dev/uinput`, lọc click chuột bằng `EVIOCSMASK` 0% CPU lúc di chuột), bật `swiftkey-ui` | GPUI, `materiant`, GTK |
| `crates/ui` — bin `swiftkey-ui` | bin | Cửa sổ cấu hình (GPUI + `materiant` + `devtool`): trang Chung, trang Phím tắt (hộp thoại ghi phím tắt kiểu `fastcast`, hỗ trợ nhấn-nhả `Ctrl+Shift`, thẻ Gõ tắt), trang Ứng dụng loại trừ (hộp chọn App Đang mở / Vừa dùng / Đã cài đặt). Đóng cửa sổ ⇒ `exit(0)` (0 MB RAM nền) | `evdev`, `uinput`, D-Bus trực tiếp |

Kèm `packaging/gnome-extension/swiftkey-focus/`: GNOME Shell Extension tàng hình (~50 dòng JS, không giao diện) nghe `notify::focus-window`, `Main.overview` và `Main.inputMethod`, đẩy tín hiệu D-Bus sang `swiftkey` trong < 1 ms.

## Windows (`crates/daemon/src/windows/`)

Daemon riêng cho Windows, dùng chung lõi Telex, `state.rs`, `engine_config.rs`, `evdev_keymap.rs` với Linux:

- `input.rs`: luồng hook `WH_KEYBOARD_LL` ⇒ `key_engine.rs` (thuần logic, có test) ⇒ `output.rs` (`SendInput` ký tự Unicode). Hook chuột chỉ gắn khi đang có từ gõ dở hoặc đang coi là chat trong game. Phím do phần mềm khác phát thì để nguyên, trừ khi bật công tắc `acceptRemoteInput` (S-6, mặc định tắt): khi đó nhận cả phím thiếu mã quét và ký tự Unicode `VK_PACKET` của phần mềm điều khiển từ xa (thử: `type_probe [x y] vk|unicode`, không đặt `SWIFTKEY_ACCEPT_INJECTED`).
- `tray.rs`: `Shell_NotifyIcon` trên luồng riêng (menu khay có vòng lặp riêng, không được chặn hook). `focus.rs`: cửa sổ đang focus.
- Menu chuột phải của khay do `swiftkey-ui --tray-menu x y` vẽ (`crates/ui/src/tray_menu.rs`, cùng dáng fastcast): popup trong suốt + `materiant::menu`, gửi lệnh qua IPC rồi thoát; đo 24/12/2026 hiện sau ~0,6 s (release, khởi động GPU chiếm ~0,35 s). Không bật được UI thì `tray.rs` dùng menu của hệ thống. Cỡ cửa sổ ước lượng dư (`CHAR_EM`, `KEY_CHIP`): thiếu là nhãn bị cắt "..." (cấm, D-34).
- Mã ứng dụng là tên exe **bỏ đuôi `.exe`**: lõi coi mã có đuôi `.exe` là game chạy qua Wine và tự chuyển EN.
- **Không bao giờ giữ lại phím gõ chữ** (S-5, luôn bật, không có công tắc): phím gốc luôn tới ứng dụng, Telex sửa sau bằng xoá lùi + gõ lại (`input.rs` `schedule_late`, số xoá lùi tính cả ký tự của phím gốc). Chỉ phím tắt của Swiftkey bị nuốt. Nhờ vậy không app / game nào mất phím, kể cả chưa biết tên. Đừng quay lại kiểu nuốt phím rồi phát thay.
- Nhận game chỉ là lớp **thêm** (không phải điều kiện để an toàn): game đã nhận ra thì ngoài khung chat không phát phím nào vào (`game_chat.rs`: Enter mở, Enter / Esc / bấm chuột đóng — thiếu bấm chuột thì một Enter lẻ làm rớt phím kỹ năng), phím tắt cũng đi thẳng. Nhận theo tên exe (`context_guard.rs`), thư mục cài, lớp cửa sổ (`focus.rs`). Game lạ: phím vẫn tới đủ, chỉ có thể kèm xoá lùi + ký tự Unicode thừa mà game thường bỏ qua. Cửa sổ đăng nhập Riot thì tự EN.
- IPC: named pipe `\\.\pipe\swiftkey[.dev]-<người dùng>`. Cấu hình ở `%APPDATA%\swiftkey[.dev]`, mở cùng Windows qua khoá `Run`.
- Bản cài: `build.ps1` ⇒ `packaging/windows/build-installer.ps1` (NSIS `swiftkey.nsi`, trang giấy phép `packaging/licenses/`). Icon sinh bằng `packaging/icons/gen-icons.mjs`; icon + VERSIONINFO nhúng vào hai exe qua `packaging/windows/resources.rs`. Thêm target ⇒ sửa cả `deny.toml` lẫn `about.toml`. Hai exe không có console (cả bản debug: tự mở cùng Windows mà có console thì hiện cửa sổ đen), chạy từ terminal thì mượn console của terminal đó để in.
- ⚠️ Exe nằm trong thư mục gắn nhãn toàn vẹn **Low** (`icacls <exe>` có `Low Mandatory Level`) thì chạy ở mức Low: Windows chặn hook và `SendInput` vào ứng dụng thường, daemon in cảnh báo lúc mở (`start.sh` build vào `target/` nên có thể dính; `icacls` nâng nhãn cần terminal quyền admin; bản cài không dính). Cửa sổ chạy quyền admin cũng không gõ được nếu daemon không có quyền đó.
- Gõ thử thật: `cargo build -p swiftkey-daemon --example type_probe`, chạy `swiftkey --autostart` với `SWIFTKEY_ACCEPT_INJECTED=1` (chỉ bản debug đọc) rồi `type_probe [x y]`; `type_probe [x y] game` thử kiểu trong trận (chép exe thành `TFTClient-Win64-Shipping.exe` để daemon nhận là game); thêm `fast` để gõ dồn. Mỗi ca cũng đếm phím chữ tới nơi. Đang có bản dev chạy thì chạy daemon thử riêng: đặt `SWIFTKEY_SOCKET` (pipe khác), `APPDATA`, `LOCALAPPDATA` về thư mục tạm.
- Sửa mã có `cfg` từ Windows: kiểm Linux bằng `cargo clippy --target x86_64-unknown-linux-gnu -p swiftkey-core -p swiftkey-daemon --all-targets -- -D warnings` (không gồm UI).

## Bản cài Linux (`packaging/linux/`)

`build-deb.sh` đóng `/usr/bin/{swiftkey,swiftkey-ui}`, mục menu `swiftkey.desktop` (`swiftkey --replace`: bấm icon là bản vừa cài thay daemon cũ), icon, GNOME Focus Bridge ở `/usr/share/swiftkey/` và trang giấy phép. Tên tệp cố định `swiftkey_<version>_linux_<arch>.deb`, build lại thì ghi đè; version bên trong gói là `<version>+dev<mốc giờ>` (đúng tag `v<version>` thì trần), nên bản vừa build luôn cài đè được như fastcast. Quyền thiết bị do app xin lúc chạy (`setup.rs`), gói không tự cấp.

Bảng chữ tiếng Việt nằm trong cả `us` lẫn `gb` (`~/.config/xkb/symbols/`, `SUPPORTED_LAYOUTS` ở `core/src/xkb.rs`), nên hai bố cục này gõ được mà không cần biết đang ở bố cục nào; ký tự khác phím giữa US và UK (`@ " # ~ \ |`) phát qua tầng riêng. Bố cục khác nữa (vd tiếng Đức) thì phím đi thẳng: bố cục đang dùng do extension báo (`NotifyLayout` / `GetLayout`); đừng dựa vào `mru-sources` của `gsettings`: GNOME không ghi khoá đó trên máy không có IBus. Sửa `extension.js` thì phải đăng xuất rồi đăng nhập lại GNOME mới nạp bản mới.

Thanh địa chỉ trình duyệt tự điền gợi ý đang bôi đen: `Backspace` đầu chỉ xoá phần đó (`lỗi` thành `loỗi`). Vì vậy ở ô có thể có gợi ý (`may_have_inline_completion`), trước khi xoá lùi thì gõ đè một ký tự `~` rồi xoá cả nó (`EraseStyle::OverCompletion`). Chrome khai ô URL qua text-input nên extension báo được (`NotifyUrlField`); Firefox không khai nên áp cho cả app. Thử lại bằng `gnome-shell --headless` + D-Bus `org.gnome.Mutter.RemoteDesktop` (`NotifyKeyboardKeycode`), không đụng phiên đang dùng.

Bỏ dấu cho từ cũ khi con trỏ quay về cuối từ (`nhanh|` + `s` ⇒ `nhánh`), lõi ở `core/src/telex/caret.rs`, hai nguồn vị trí: (1) đếm phím `←` `→`, `Ctrl` + mũi tên trên câu vừa gõ, chạy ở mọi app kể cả X11 (Lark); (2) app báo chữ quanh con trỏ (text-input ⇒ extension `NotifyCaret`: chỉ phần chữ liền bên trái và một ký tự bên phải, bỏ ô mật khẩu), được cả bấm chuột. Báo cáo tới trễ hơn phím gõ nên chỉ nhận khi `caret_moved` (con trỏ vừa dời, chưa gõ gì). Không rõ vị trí thì `clear`: xoá lùi nhầm chỗ tệ hơn là không bỏ dấu. Windows chưa nối phần này.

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
bash swiftkey/build.sh              # build bản cài .deb vào ../release/swiftkey/
```

Kiểm xanh:
```bash
cargo build
cargo clippy --all-targets -- -D warnings
cargo test
cargo deny check licenses
node ../tools/check-size.mjs
```
