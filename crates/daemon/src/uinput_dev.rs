//! Thiết bị bàn phím ảo `/dev/uinput` của `swiftkey` và các tiện ích `ioctl` an toàn cho `evdev` (`EVIOCGRAB`, `EVIOCGKEY`,
//! `EVIOCSMASK` lọc click chuột 0% CPU lúc di chuột). Tự nhả mọi phím đang giữ và huỷ thiết bị trong `Drop`.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::thread;
use std::time::Duration;

use crate::engine_config::EngineRuntimeConfig;
use swiftkey_core::xkb::{
    EVDEV_KEY_F19_LVL3, EVDEV_KEY_F24_LVL5, XkbKeyStroke, lookup_char_stroke,
};

use crate::evdev_keymap::HeldPhysMods;

const EV_SYN: u16 = 0x00;
pub const EV_KEY: u16 = 0x01;
const SYN_REPORT: u16 = 0;

pub const KEY_BACKSPACE: u16 = 14;
pub const KEY_LEFTSHIFT: u16 = 42;
pub const KEY_RIGHTSHIFT: u16 = 54;

const BUS_USB: u16 = 0x03;
const UI_DEV_CREATE: libc::c_ulong = 0x5501;
const UI_DEV_DESTROY: libc::c_ulong = 0x5502;
const UI_DEV_SETUP: libc::c_ulong = 0x405c_5503;
const UI_SET_EVBIT: libc::c_ulong = 0x4004_5564;
const UI_SET_KEYBIT: libc::c_ulong = 0x4004_5565;

const EVIOCGRAB: libc::c_ulong = 0x4004_4590;
// `_IOC(_IOC_READ, 'E', 0x18, 96)` đọc trạng thái 768 mã phím vật lý.
const EVIOCGKEY_96: libc::c_ulong = 0x8060_4518;
// `_IOC(_IOC_READ, 'E', 0x19, 8)` đọc trạng thái đèn LED (CapsLock = bit 1).
const EVIOCGLED_8: libc::c_ulong = 0x8008_4519;
// `_IOW('E', 0x93, struct input_mask)` (16 byte trên 64-bit) lọc sự kiện ngay trong nhân Linux.
#[cfg(target_pointer_width = "64")]
const EVIOCSMASK: libc::c_ulong = 0x4010_4593;

#[repr(C)]
struct InputId {
    bustype: u16,
    vendor: u16,
    product: u16,
    version: u16,
}

#[repr(C)]
struct UinputSetup {
    id: InputId,
    name: [u8; 80],
    ff_effects_max: u32,
}

const _: () = assert!(std::mem::size_of::<UinputSetup>() == 92);

#[repr(C)]
struct RawInputEvent {
    tv_sec: libc::time_t,
    tv_usec: libc::suseconds_t,
    type_: u16,
    code: u16,
    value: i32,
}

#[cfg(target_pointer_width = "64")]
#[repr(C)]
struct InputMask {
    type_: u32,
    codes_size: u32,
    codes_ptr: u64,
}

/// Ký tự gõ đè lên phần gợi ý bôi đen; hầu như không có trong địa chỉ nên không gọi ra gợi ý mới.
const COMPLETION_FILLER: char = '~';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EraseStyle {
    Backspace,
    /// Họ VS Code / Monaco: `Shift+Backspace` chạy thẳng `CoreEditingCommands.DeleteLeft` đồng bộ trong Renderer thay vì
    /// bị kẹt ở hook `Backspace` bất đồng bộ của extension.
    ShiftBackspace,
    /// Thanh địa chỉ: `Backspace` đầu tiên chỉ xoá phần gợi ý bôi đen (`lỗi` thành `loỗi`), nên gõ đè một ký tự rồi xoá cả nó.
    OverCompletion,
}

pub fn erase_style(cfg: &EngineRuntimeConfig) -> EraseStyle {
    if cfg.shift_backspace {
        EraseStyle::ShiftBackspace
    } else if cfg.inline_completion {
        EraseStyle::OverCompletion
    } else {
        EraseStyle::Backspace
    }
}

pub struct VirtualKeyboard {
    file: File,
    virt_down: [bool; 256],
}

impl VirtualKeyboard {
    pub fn open() -> io::Result<Self> {
        let file = OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open("/dev/uinput")?;
        let fd = file.as_raw_fd();

        // SAFETY: Các hằng `UI_SET_*` và `UI_DEV_*` đúng đặc tả `<linux/uinput.h>` trên fd hợp lệ vừa mở.
        unsafe {
            check_ioctl(libc::ioctl(fd, UI_SET_EVBIT, libc::c_int::from(EV_KEY)))?;
            check_ioctl(libc::ioctl(fd, UI_SET_EVBIT, libc::c_int::from(EV_SYN)))?;
            for key in 1..=248_i32 {
                check_ioctl(libc::ioctl(fd, UI_SET_KEYBIT, key))?;
            }

            let mut setup = UinputSetup {
                id: InputId {
                    bustype: BUS_USB,
                    vendor: 0x1209,
                    product: 0x571f,
                    version: 1,
                },
                name: [0u8; 80],
                ff_effects_max: 0,
            };
            let dev_name = b"Swiftkey Virtual Keyboard";
            setup.name[..dev_name.len()].copy_from_slice(dev_name);

            check_ioctl(libc::ioctl(fd, UI_DEV_SETUP, &setup))?;
            check_ioctl(libc::ioctl(fd, UI_DEV_CREATE))?;
        }

        // Chờ ngắn để `udev` + `libinput` trong `mutter` nhận diện bàn phím ảo trước khi bắt bàn phím thật.
        thread::sleep(Duration::from_millis(80));
        Ok(Self { file, virt_down: [false; 256] })
    }

    pub fn forward_key(&mut self, code: u16, value: i32) {
        let idx = usize::from(code);
        if idx >= self.virt_down.len() {
            return;
        }
        match value {
            1 => {
                self.virt_down[idx] = true;
                self.write_key_frame(code, 1);
            }
            2 if self.virt_down[idx] => {
                self.write_key_frame(code, 2);
            }
            0 if self.virt_down[idx] => {
                self.virt_down[idx] = false;
                self.write_key_frame(code, 0);
            }
            _ => {}
        }
    }

    /// Xoá lùi `backspaces` ký tự rồi phát chuỗi kết quả `text` (tự động nhả tạm và khôi phục `Ctrl`/`Alt`/`Shift`/`Meta`).
    /// Cách xoá theo loại ô: `EraseStyle`.
    pub fn emit_telex_transform(
        &mut self,
        backspaces: u8,
        text: &str,
        phys_mods: HeldPhysMods,
        capslock: bool,
        erase: EraseStyle,
    ) {
        // Nhả các phím chữ đang kẹt do gõ lướt (rollover) và tạm nhả toàn bộ phím bổ trợ ảo (như `Ctrl` lúc bấm `Ctrl+F1`)
        // để `Backspace` và chuỗi ký tự không bị biến thành `Ctrl+Backspace` hay phím tắt ứng dụng.
        let mut released_any_mod = false;
        let mut released_chord_mod = false;
        for code in 1..self.virt_down.len() {
            if self.virt_down[code] {
                let k = code as u16;
                if is_modifier_code(k) {
                    released_any_mod = true;
                    if !matches!(k, KEY_LEFTSHIFT | KEY_RIGHTSHIFT) {
                        released_chord_mod = true;
                    }
                }
                self.virt_down[code] = false;
                self.write_key_frame(k, 0);
            }
        }
        if released_chord_mod {
            // Chờ đủ nhịp để `mutter` + Wayland IPC + trình dựng Electron/Chromium hạ cờ `Ctrl` hoàn toàn
            // trước khi phát `Backspace` / `Shift+Backspace` (nếu còn kẹt `Ctrl`, `Ctrl+Shift+Backspace` sẽ bị nuốt).
            thread::sleep(Duration::from_micros(8000));
        } else if released_any_mod {
            thread::sleep(Duration::from_micros(450));
        }

        let mut queued_events = 0usize;
        if backspaces > 0 {
            if erase == EraseStyle::ShiftBackspace {
                self.write_key_frame(KEY_LEFTSHIFT, 1);
                queued_events += 2;
                thread::sleep(Duration::from_micros(650));
                for _ in 0..backspaces {
                    self.tap_raw_key(KEY_BACKSPACE);
                    queued_events += 4;
                    Self::pace_evdev_ring(&mut queued_events);
                }
                self.write_key_frame(KEY_LEFTSHIFT, 0);
                queued_events += 2;
                thread::sleep(Duration::from_micros(1200));
            } else {
                let mut presses = backspaces;
                if erase == EraseStyle::OverCompletion
                    && let Some(stroke) = lookup_char_stroke(COMPLETION_FILLER)
                {
                    queued_events += self.emit_xkb_stroke(stroke, capslock);
                    presses = presses.saturating_add(1);
                }
                for _ in 0..presses {
                    self.tap_raw_key(KEY_BACKSPACE);
                    queued_events += 4;
                    Self::pace_evdev_ring(&mut queued_events);
                }
                thread::sleep(Duration::from_micros(900));
            }
        }

        for ch in text.chars() {
            if let Some(stroke) = lookup_char_stroke(ch) {
                queued_events += self.emit_xkb_stroke(stroke, capslock);
                Self::pace_evdev_ring(&mut queued_events);
            }
        }

        // Chỉ khôi phục `Shift` nếu người dùng đang giữ `Shift` gõ chữ HOA; không tự nhấn đè lại `Ctrl`/`Alt`/`Meta`
        // ngay sát đuôi cụm từ vừa bung (nếu họ giữ tiếp `Ctrl` để bấm tổ hợp khác, `ensure_phys_mods` sẽ bật lại).
        for (code, held) in [
            (KEY_LEFTSHIFT, phys_mods.lshift),
            (KEY_RIGHTSHIFT, phys_mods.rshift),
        ] {
            if held {
                self.virt_down[usize::from(code)] = true;
                self.write_key_frame(code, 1);
            }
        }
    }

    /// Đảm bảo các phím bổ trợ vật lý đang giữ được đồng bộ xuống bàn phím ảo trước khi chuyển tiếp tổ hợp phím mới.
    pub fn ensure_phys_mods(&mut self, phys_mods: HeldPhysMods) {
        let mut restored = false;
        for (code, held) in [
            (29_u16, phys_mods.lctrl),
            (97, phys_mods.rctrl),
            (KEY_LEFTSHIFT, phys_mods.lshift),
            (KEY_RIGHTSHIFT, phys_mods.rshift),
            (56, phys_mods.lalt),
            (100, phys_mods.ralt),
            (125, phys_mods.lmeta),
            (126, phys_mods.rmeta),
        ] {
            let idx = usize::from(code);
            if held && !self.virt_down[idx] {
                self.virt_down[idx] = true;
                self.write_key_frame(code, 1);
                restored = true;
            }
        }
        if restored {
            thread::sleep(Duration::from_micros(1200));
        }
    }

    /// Ngăn tràn vòng đệm nhân `evdev` (`EVDEV_MIN_BUFFER_SIZE = 64` sự kiện cho thiết bị `uinput`):
    /// nếu vượt 64 sự kiện chưa kịp xả sẽ sinh `SYN_DROPPED` xoá trắng toàn bộ câu gõ tắt.
    fn pace_evdev_ring(queued_events: &mut usize) {
        if *queued_events >= 32 {
            thread::sleep(Duration::from_micros(3500));
            *queued_events = 0;
        }
    }

    pub fn release_all(&mut self) {
        for code in 1..self.virt_down.len() {
            if self.virt_down[code] {
                self.virt_down[code] = false;
                self.write_key_frame(code as u16, 0);
            }
        }
    }

    fn tap_raw_key(&mut self, code: u16) {
        self.write_key_frame(code, 1);
        thread::sleep(Duration::from_micros(650));
        self.write_key_frame(code, 0);
        thread::sleep(Duration::from_micros(650));
    }

    fn emit_xkb_stroke(&mut self, stroke: XkbKeyStroke, capslock: bool) -> usize {
        let need_shift = if stroke.alphabetic_type {
            stroke.shift ^ capslock
        } else {
            stroke.shift
        };
        let mut events = 4usize;
        if stroke.level3 {
            self.write_key_frame(EVDEV_KEY_F19_LVL3, 1);
            events += 4;
        }
        if stroke.level5 {
            self.write_key_frame(EVDEV_KEY_F24_LVL5, 1);
            events += 4;
        }
        if need_shift {
            self.write_key_frame(KEY_LEFTSHIFT, 1);
            events += 4;
        }
        if stroke.level3 || stroke.level5 || need_shift {
            thread::sleep(Duration::from_micros(450));
        }

        self.write_key_frame(stroke.evdev_code, 1);
        thread::sleep(Duration::from_micros(650));
        self.write_key_frame(stroke.evdev_code, 0);

        if need_shift {
            self.write_key_frame(KEY_LEFTSHIFT, 0);
        }
        if stroke.level5 {
            self.write_key_frame(EVDEV_KEY_F24_LVL5, 0);
        }
        if stroke.level3 {
            self.write_key_frame(EVDEV_KEY_F19_LVL3, 0);
        }
        thread::sleep(Duration::from_micros(650));
        events
    }

    fn write_key_frame(&mut self, code: u16, value: i32) {
        let events = [
            RawInputEvent { tv_sec: 0, tv_usec: 0, type_: EV_KEY, code, value },
            RawInputEvent { tv_sec: 0, tv_usec: 0, type_: EV_SYN, code: SYN_REPORT, value: 0 },
        ];
        // SAFETY: `RawInputEvent` là `#[repr(C)]` POD thuần không có byte đệm ẩn trên Linux.
        let bytes = unsafe {
            std::slice::from_raw_parts(
                events.as_ptr().cast::<u8>(),
                std::mem::size_of_val(&events),
            )
        };
        let _ = self.file.write_all(bytes);
    }
}

impl Drop for VirtualKeyboard {
    fn drop(&mut self) {
        self.release_all();
        // SAFETY: Đóng thiết bị ảo trên fd hợp lệ của chính `VirtualKeyboard`.
        unsafe {
            let _ = libc::ioctl(self.file.as_raw_fd(), UI_DEV_DESTROY);
        }
    }
}

fn is_modifier_code(code: u16) -> bool {
    matches!(code, 29 | 97 | 42 | 54 | 56 | 100 | 125 | 126)
}

fn check_ioctl(ret: libc::c_int) -> io::Result<()> {
    if ret < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Chờ mọi phím vật lý trên `file` được nhả hết (tối đa 1,2 giây) rồi bật `EVIOCGRAB(1)` để không bị sót `KEY_UP`.
pub fn wait_idle_and_grab(file: &File) -> io::Result<()> {
    let fd = file.as_raw_fd();
    let mut key_bits = [0u8; 96];
    for _ in 0..80 {
        key_bits.fill(0);
        // SAFETY: `key_bits` dài đúng 96 byte khớp `EVIOCGKEY_96`.
        let rc = unsafe { libc::ioctl(fd, EVIOCGKEY_96, key_bits.as_mut_ptr()) };
        if rc < 0 || key_bits.iter().all(|&b| b == 0) {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    // SAFETY: `EVIOCGRAB` nhận số nguyên `1` để giữ độc quyền trên `fd` (nhân tự nhả ngay khi `fd` đóng).
    check_ioctl(unsafe { libc::ioctl(fd, EVIOCGRAB, 1_i32) })
}

/// Đọc trạng thái đèn `LED_CAPSL` (bit `0`) ban đầu của bàn phím vật lý.
pub fn query_capslock_led(file: &File) -> bool {
    let mut leds = [0u8; 8];
    // SAFETY: `leds` dài đúng 8 byte khớp `EVIOCGLED_8`.
    let rc = unsafe { libc::ioctl(file.as_raw_fd(), EVIOCGLED_8, leds.as_mut_ptr()) };
    rc >= 0 && (leds[0] & 0x02) != 0
}

/// Lọc thiết bị chuột chỉ gửi `EV_KEY` (nhấn nút chuột) và chặn sạch `EV_REL` / `EV_ABS` ngay trong nhân Linux (0% CPU khi di chuột).
pub fn filter_pointer_buttons_only(file: &File) {
    #[cfg(target_pointer_width = "64")]
    {
        let fd = file.as_raw_fd();
        for ev_type in [0x02_u32, 0x03_u32, 0x04_u32] {
            // `EV_REL = 2`, `EV_ABS = 3`, `EV_MSC = 4`: đặt mặt nạ rỗng để nhân bỏ qua toàn bộ chuyển động con trỏ.
            let zero_bits = [0u64; 2];
            let mask = InputMask {
                type_: ev_type,
                codes_size: std::mem::size_of_val(&zero_bits) as u32,
                codes_ptr: zero_bits.as_ptr() as u64,
            };
            // SAFETY: `mask` và `zero_bits` sống trong suốt lệnh gọi `ioctl(EVIOCSMASK)`.
            unsafe {
                let _ = libc::ioctl(fd, EVIOCSMASK, &mask);
            }
        }
    }
    #[cfg(not(target_pointer_width = "64"))]
    let _ = file;
}
