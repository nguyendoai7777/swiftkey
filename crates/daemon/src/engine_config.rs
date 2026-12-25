//! Ảnh chụp cấu hình mà luồng bàn phím (`hotkey_listener` trên Linux, `windows::input` trên Windows) cần cho từng phím.

use swiftkey_core::config::{SnippetEntry, TelexConfig};
use swiftkey_core::hotkey::Hotkey;

use crate::state::DaemonCore;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineRuntimeConfig {
    pub effective_vi: bool,
    /// Trong trận: chỉ bỏ dấu khi khung chat mở (`windows/game_chat.rs`).
    #[cfg(windows)]
    pub in_game: bool,
    /// Nhận cả phím do phần mềm khác phát (điều khiển từ xa).
    #[cfg(windows)]
    pub accept_remote_input: bool,
    pub shift_backspace: bool,
    /// Ô có thể đang kèm phần gợi ý bôi đen (thanh địa chỉ trình duyệt).
    #[cfg(target_os = "linux")]
    pub inline_completion: bool,
    /// Bố cục phím không phải `us`: phím tắt VI / EN không được bật bỏ dấu.
    #[cfg(target_os = "linux")]
    pub foreign_layout: bool,
    pub focus_window_key: String,
    pub telex: TelexConfig,
    pub target_hotkey: Option<Hotkey>,
    pub snippets_enabled: bool,
    pub snippet_hotkey: Option<Hotkey>,
    pub snippets: Vec<SnippetEntry>,
    pub suspended: bool,
    pub epoch: u64,
}

pub fn snapshot_config(core: &DaemonCore, epoch: u64) -> EngineRuntimeConfig {
    let focus_window_key = core
        .runtime
        .focus()
        .map(|f| swiftkey_core::config::normalize_app_id(f.primary_id()))
        .unwrap_or_default();
    EngineRuntimeConfig {
        effective_vi: core.engine_vietnamese(),
        #[cfg(windows)]
        in_game: core.runtime.is_in_game(),
        #[cfg(windows)]
        accept_remote_input: core.config.accept_remote_input,
        shift_backspace: core.use_shift_backspace(),
        #[cfg(target_os = "linux")]
        inline_completion: core.may_have_inline_completion(),
        #[cfg(target_os = "linux")]
        foreign_layout: core.foreign_layout,
        focus_window_key,
        telex: core.config.telex.clone(),
        target_hotkey: core.config.toggle_hotkey.current,
        // Gõ tắt cũng phát mã phím theo bảng `us`.
        snippets_enabled: core.config.snippets_enabled && !core.foreign_layout,
        snippet_hotkey: core.config.snippet_hotkey.current,
        snippets: core.config.snippets.clone(),
        suspended: core.hotkeys_suspended,
        epoch,
    }
}
