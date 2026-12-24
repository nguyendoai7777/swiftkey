//! Gõ thử thật trên Windows: mở một ô nhập, phát phím Telex bằng `SendInput`, đọc lại chữ trong ô.
//!
//! Chạy daemon bản debug với `SWIFTKEY_ACCEPT_INJECTED=1` trước, rồi `type_probe [x y]` (toạ độ cửa sổ). Chỉ phát phím khi
//! cửa sổ thử đang focus, mất focus là dừng. Thêm `unicode` / `vk` để giả lập phần mềm điều khiển từ xa. Hai exe phải cùng mức toàn vẹn (cùng nằm trong một thư mục build).

#[cfg(not(windows))]
fn main() {
    eprintln!("type_probe is Windows only");
}

#[cfg(windows)]
fn main() {
    std::process::exit(probe::run());
}

#[cfg(windows)]
mod probe {
    use std::cell::Cell;
    use std::mem::size_of;
    use std::ptr::{null, null_mut};
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, KEYEVENTF_UNICODE,
        MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput, SetFocus, VK_CONTROL, VK_ESCAPE, VK_RETURN, VK_SHIFT, VkKeyScanW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, ES_AUTOHSCROLL, GetForegroundWindow,
        GetWindowTextW, MSG, PM_REMOVE, PeekMessageW, SW_MINIMIZE, SW_RESTORE,
        SetForegroundWindow, SetWindowTextW, ShowWindow, TranslateMessage, WM_KEYDOWN, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };

    const KEY_GAP: Duration = Duration::from_millis(30);
    /// `type_probe fast`: gõ dồn, nhanh hơn độ trễ phát chuỗi thay thế của daemon.
    fn key_gap() -> Duration {
        if std::env::args().any(|a| a == "fast") { Duration::from_millis(2) } else { KEY_GAP }
    }

    const CASES: [(&str, &str); 4] = [
        ("tieengs vieetj", "tiếng việt"),
        ("dduwowngf", "đường"),
        ("Hoaf Binhf", "Hoà Bình"),
        ("ass", "as"),
    ];

    thread_local! {
        static LETTERS_SEEN: Cell<usize> = const { Cell::new(0) };
    }

    pub fn run() -> i32 {
        let at: Vec<i32> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
        let (x, y) = (at.first().copied().unwrap_or(100), at.get(1).copied().unwrap_or(100));
        let hwnd = open_edit(x, y);
        pump(Duration::from_millis(500));

        let mut failed = 0;
        if std::env::args().any(|a| a == "game") {
            failed = run_as_game(hwnd);
            // SAFETY: cửa sổ của luồng này.
            unsafe { DestroyWindow(hwnd) };
            return failed;
        }
        for (keys, want) in CASES {
            failed += check_delivery(hwnd, keys, want, || type_text(hwnd, keys));
        }
        // Ctrl+Shift sang EN rồi về lại VI.
        failed += check(hwnd, "Ctrl+Shift as", "as", || chord(hwnd) && type_text(hwnd, "as"));
        failed += check(hwnd, "Ctrl+Shift as", "á", || chord(hwnd) && type_text(hwnd, "as"));
        // SAFETY: cửa sổ của luồng này.
        unsafe { DestroyWindow(hwnd) };
        failed
    }

    /// Như trong trận: ngoài khung chat chữ ra thô, sau Enter thì có dấu, và lúc nào cũng nhận đủ phím.
    fn run_as_game(hwnd: HWND) -> i32 {
        let mut failed = check(hwnd, "skills", "ddereefasaw", || type_text(hwnd, "ddereefasaw"));
        for (keys, want) in CASES {
            failed += check_delivery(hwnd, keys, want, || {
                send(hwnd, VK_RETURN, false) && send(hwnd, VK_RETURN, true) && type_text(hwnd, keys)
            });
        }
        failed
    }

    /// Như `check`, thêm điều kiện: mọi phím chữ đã bấm đều tới ứng dụng (bộ gõ không giữ lại phím nào).
    fn check_delivery(hwnd: HWND, keys: &str, want: &str, typed: impl FnOnce() -> bool) -> i32 {
        LETTERS_SEEN.set(0);
        let failed = check(hwnd, keys, want, typed);
        let sent = keys.bytes().filter(u8::is_ascii_alphabetic).count();
        let seen = LETTERS_SEEN.get();
        println!("     keys delivered {seen}/{sent}");
        failed + i32::from(seen != sent && !mode("unicode"))
    }

    fn check(hwnd: HWND, label: &str, want: &str, typed: impl FnOnce() -> bool) -> i32 {
        // Xoá ô bằng lệnh thì daemon không biết ⇒ bấm Esc cho nó quên từ cũ.
        send(hwnd, VK_ESCAPE, false);
        send(hwnd, VK_ESCAPE, true);
        // SAFETY: chuỗi rỗng kết thúc NUL.
        unsafe { SetWindowTextW(hwnd, [0u16].as_ptr()) };
        let sent = typed();
        pump(Duration::from_millis(250));
        let got = read_text(hwnd);
        let ok = sent && got == want;
        let note = if sent { "" } else { " (window lost focus)" };
        println!("{} {label} => {got:?}, want {want:?}{note}", if ok { "ok  " } else { "FAIL" });
        i32::from(!ok)
    }

    fn open_edit(x: i32, y: i32) -> HWND {
        let class: Vec<u16> = "EDIT\0".encode_utf16().collect();
        let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE | ES_AUTOHSCROLL as u32;
        // SAFETY: lớp `EDIT` có sẵn; mọi lệnh chạy trên luồng tạo cửa sổ.
        unsafe {
            let hwnd = CreateWindowExW(
                0, class.as_ptr(), null(), style, x, y, 480, 120, null_mut(), null_mut(), null_mut(), null(),
            );
            // Mở từ script nền thì Windows không cho lấy focus trực tiếp; khôi phục từ thu nhỏ thì được.
            ShowWindow(hwnd, SW_MINIMIZE);
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
            SetFocus(hwnd);
            hwnd
        }
    }

    fn pump(time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end {
            // SAFETY: `msg` sống suốt vòng lặp.
            unsafe {
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&raw mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if msg.message == WM_KEYDOWN && (0x41..=0x5a).contains(&msg.wParam) {
                        LETTERS_SEEN.set(LETTERS_SEEN.get() + 1);
                    }
                    TranslateMessage(&raw const msg);
                    DispatchMessageW(&raw const msg);
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn read_text(hwnd: HWND) -> String {
        let mut buf = [0u16; 256];
        // SAFETY: `buf` đúng độ dài truyền vào.
        let len = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        String::from_utf16_lossy(&buf[..len as usize])
    }

    /// Giả lập phần mềm điều khiển từ xa: `type_probe unicode` gửi ký tự thẳng (`VK_PACKET`), `type_probe vk` gửi phím không
    /// kèm mã quét.
    fn mode(name: &str) -> bool {
        std::env::args().any(|a| a == name)
    }

    fn type_text(hwnd: HWND, text: &str) -> bool {
        text.encode_utf16().all(|unit| {
            if mode("unicode") {
                return send_unicode(hwnd, unit, false) && send_unicode(hwnd, unit, true);
            }
            // SAFETY: chỉ tra bảng phím.
            let key = unsafe { VkKeyScanW(unit) } as u16;
            let shifted = key & 0x100 != 0;
            (!shifted || send(hwnd, VK_SHIFT, false))
                && send(hwnd, key & 0xff, false)
                && send(hwnd, key & 0xff, true)
                && (!shifted || send(hwnd, VK_SHIFT, true))
        })
    }

    fn chord(hwnd: HWND) -> bool {
        send(hwnd, VK_CONTROL, false)
            && send(hwnd, VK_SHIFT, false)
            && send(hwnd, VK_SHIFT, true)
            && send(hwnd, VK_CONTROL, true)
    }

    /// Nhấn chỉ khi cửa sổ thử còn focus; nhả thì luôn gửi để không kẹt phím.
    fn send(hwnd: HWND, vk: u16, up: bool) -> bool {
        // SAFETY: `input` khởi tạo đủ, cỡ phần tử đúng `INPUT`.
        unsafe {
            let focused = GetForegroundWindow() == hwnd;
            if !focused && !up {
                return false;
            }
            let flags = if up { KEYEVENTF_KEYUP } else { 0 };
            if mode("vk") {
                emit(vk, 0, flags)
            } else {
                let scan = MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) as u16;
                emit(0, scan, flags | KEYEVENTF_SCANCODE)
            }
        }
    }

    fn send_unicode(hwnd: HWND, unit: u16, up: bool) -> bool {
        // SAFETY: chỉ đọc cửa sổ đang focus.
        if unsafe { GetForegroundWindow() } != hwnd && !up {
            return false;
        }
        emit(0, unit, KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { 0 })
    }

    fn emit(vk: u16, scan: u16, flags: u32) -> bool {
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 },
            },
        };
        // SAFETY: `input` khởi tạo đủ, cỡ phần tử đúng `INPUT`.
        let sent = unsafe { SendInput(1, &raw const input, size_of::<INPUT>() as i32) } == 1;
        pump(key_gap());
        sent
    }
}
