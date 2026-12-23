use std::mem::size_of;

use sling_core::UiLanguage;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, HICON, MF_CHECKED, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, PostMessageW, SetForegroundWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TrackPopupMenu, WM_APP, WM_NULL,
};
use windows::core::HSTRING;

use super::ShellCommand;
use crate::autostart::is_autostart_enabled;

pub(super) const TRAY_UID: u32 = 1;
pub(super) const WM_TRAY_CALLBACK: u32 = WM_APP + 1;

const MENU_TOGGLE: usize = 1001;
const MENU_GRID: usize = 1002;
const MENU_RESCAN: usize = 1003;
const MENU_SETTINGS: usize = 1004;
const MENU_AUTOSTART: usize = 1005;
const MENU_QUIT: usize = 1006;
const MENU_WELCOME: usize = 1007;

pub(super) fn menu_command_from_id(cmd_id: usize) -> Option<ShellCommand> {
    match cmd_id {
        MENU_TOGGLE => Some(ShellCommand::ToggleWindow),
        MENU_GRID => Some(ShellCommand::ToggleGrid),
        MENU_RESCAN => Some(ShellCommand::Rescan),
        MENU_SETTINGS => Some(ShellCommand::OpenSettings),
        MENU_WELCOME => Some(ShellCommand::OpenWelcome),
        MENU_AUTOSTART => Some(ShellCommand::ToggleAutostart),
        MENU_QUIT => Some(ShellCommand::Quit),
        _ => None,
    }
}

fn format_tray_tip(hotkey_label: &str) -> [u16; 128] {
    let text = format!("Sling Launcher ({hotkey_label})");
    let mut tip = [0u16; 128];
    for (dst, src) in tip.iter_mut().take(127).zip(text.encode_utf16()) {
        *dst = src;
    }
    tip
}

pub(super) unsafe fn add_tray_icon(hwnd: HWND, hotkey_label: &str) -> bool {
    // SAFETY: Valid HWND and standard NOTIFYICONDATAW struct with shared HICON.
    unsafe {
        let icon: HICON = crate::app_icon::load_tray_icon();
        let data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY_CALLBACK,
            hIcon: icon,
            szTip: format_tray_tip(hotkey_label),
            ..Default::default()
        };
        Shell_NotifyIconW(NIM_ADD, &data).as_bool()
    }
}

pub(super) unsafe fn update_tray_tooltip(hwnd: HWND, hotkey_label: &str) {
    // SAFETY: Updates existing tray icon tooltip matching (hwnd, TRAY_UID).
    unsafe {
        let data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            uFlags: NIF_TIP,
            szTip: format_tray_tip(hotkey_label),
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}

pub(super) unsafe fn remove_tray_icon(hwnd: HWND) {
    // SAFETY: Matches add_tray_icon's (hwnd, TRAY_UID).
    unsafe {
        let data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_DELETE, &data);
    }
}

pub(super) unsafe fn show_tray_menu(hwnd: HWND, lang: UiLanguage) {
    let (m_toggle, m_grid, m_rescan, m_settings, m_welcome, m_autostart, m_quit) = match lang {
        UiLanguage::ZhCn => (
            "显示 / 隐藏 Sling",
            "便携分类网格 (Ctrl+G)",
            "重新扫描目录",
            "设置 (Ctrl+,)",
            "欢迎向导",
            "开机自动启动",
            "退出 Sling",
        ),
        UiLanguage::EnUs => (
            "Show / Hide Sling",
            "Portable Category Grid (Ctrl+G)",
            "Rescan Directories",
            "Settings (Ctrl+,)",
            "Welcome Guide",
            "Launch at Startup",
            "Quit Sling",
        ),
    };
    // SAFETY: Standard Win32 TrackPopupMenu on the tray message window.
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let auto_flags = if is_autostart_enabled() {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING | MF_UNCHECKED
        };
        let _ = AppendMenuW(menu, MF_STRING, MENU_TOGGLE, &HSTRING::from(m_toggle));
        let _ = AppendMenuW(menu, MF_STRING, MENU_GRID, &HSTRING::from(m_grid));
        let _ = AppendMenuW(menu, MF_STRING, MENU_RESCAN, &HSTRING::from(m_rescan));
        let _ = AppendMenuW(menu, MF_STRING, MENU_SETTINGS, &HSTRING::from(m_settings));
        let _ = AppendMenuW(menu, MF_STRING, MENU_WELCOME, &HSTRING::from(m_welcome));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(
            menu,
            auto_flags,
            MENU_AUTOSTART,
            &HSTRING::from(m_autostart),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT, &HSTRING::from(m_quit));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        );
        // Microsoft KB135788: ensures clicking outside the popup menu dismisses it cleanly.
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
    }
}
