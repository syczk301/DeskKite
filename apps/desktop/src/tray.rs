// One tray icon per desktop window. All callbacks run on the GUI thread.
// Shell callbacks never borrow GPUI state during native event dispatch.
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::Cell,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};
const CALLBACK: u32 = WM_APP + 0x451;
const RESTORE: u32 = WM_APP + 0x452;
const ID: u32 = 1;
const PROP: *const u16 = w!("DeskKite.Desktop.Window.2");
thread_local! {
    static OWNER:Cell<HWND>=const{Cell::new(null_mut())};
    static QUIT:Cell<bool>=const{Cell::new(false)};
    static RECEIVING:Cell<bool>=const{Cell::new(false)};
    static CREATED:Cell<u32>=const{Cell::new(0)};
}
fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut n = NOTIFYICONDATAW::default();
    n.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    n.hWnd = hwnd;
    n.uID = ID;
    n.uCallbackMessage = CALLBACK;
    n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    n.hIcon = unsafe { LoadIconW(GetModuleHandleW(null()), 1usize as _) };
    let tip = if RECEIVING.get() {
        "DeskKite · 远程设备已接入"
    } else {
        "DeskKite · 单击打开，右键退出"
    };
    for (dst, ch) in n.szTip.iter_mut().zip(tip.encode_utf16()) {
        *dst = ch;
    }
    n
}
fn register(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    let n = data(hwnd);
    let ok = !n.hIcon.is_null()
        && unsafe { Shell_NotifyIconW(NIM_MODIFY, &n) != 0 || Shell_NotifyIconW(NIM_ADD, &n) != 0 };
    ok
}
pub(super) fn attach(w: &gpui::Window) {
    let Ok(handle) = HasWindowHandle::window_handle(w) else {
        return;
    };
    let RawWindowHandle::Win32(native) = handle.as_raw() else {
        return;
    };
    let hwnd = native.hwnd.get() as HWND;
    unsafe {
        if SetWindowSubclass(hwnd, Some(callback), 1, 0) == 0 {
            return;
        }
        OWNER.set(hwnd);
        CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        SetPropW(hwnd, PROP, 1usize as _);
        let module = GetModuleHandleW(null());
        for (which, side) in [(ICON_SMALL, 16), (ICON_BIG, 32)] {
            let icon = LoadImageW(module, 1usize as _, IMAGE_ICON, side, side, LR_SHARED);
            if !icon.is_null() {
                SendMessageW(hwnd, WM_SETICON, which as usize, icon as isize);
            }
        }
    }
    register(hwnd);
}
pub(super) fn hide() -> bool {
    let hwnd = OWNER.get();
    // A missing Explorer/tray must never leave the user with an unreachable app.
    register(hwnd) && unsafe { ShowWindowAsync(hwnd, SW_HIDE) != 0 }
}
pub(super) fn status(receiving: bool) {
    if RECEIVING.replace(receiving) != receiving {
        register(OWNER.get());
    }
}
pub(super) fn take_exit() -> bool {
    QUIT.replace(false)
}
pub(super) fn show() {
    let hwnd = OWNER.get();
    if !hwnd.is_null() {
        unsafe {
            PostMessageW(hwnd, RESTORE, 0, 0);
        }
    }
}
fn bring_forward(hwnd: HWND) {
    unsafe {
        ShowWindow(
            hwnd,
            if IsIconic(hwnd) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        SetForegroundWindow(hwnd);
    }
}
fn menu(hwnd: HWND) {
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt) == 0 {
            return;
        }
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        AppendMenuW(menu, MF_STRING, 1, w!("打开 DeskKite"));
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, 2, w!("退出 DeskKite"));
        SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(menu);
        PostMessageW(hwnd, WM_NULL, 0, 0);
        match command {
            1 => bring_forward(hwnd),
            2 => {
                bring_forward(hwnd);
                QUIT.set(true);
            }
            _ => {}
        }
    }
}
unsafe extern "system" fn callback(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    match msg {
        CALLBACK if wp == ID as usize => {
            match lp as u32 {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => bring_forward(hwnd),
                WM_RBUTTONUP | WM_CONTEXTMENU => menu(hwnd),
                _ => {}
            }
            return 0;
        }
        RESTORE => {
            bring_forward(hwnd);
            return 0;
        }
        WM_NCDESTROY => unsafe {
            RemovePropW(hwnd, PROP);
            Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
            RemoveWindowSubclass(hwnd, Some(callback), 1);
            OWNER.set(null_mut());
        },
        _ if msg != 0 && msg == CREATED.get() => {
            if !register(hwnd) {
                bring_forward(hwnd);
            }
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

pub(super) fn reopen_existing() -> bool {
    unsafe extern "system" fn find(hwnd: HWND, out: LPARAM) -> i32 {
        unsafe {
            if !GetPropW(hwnd, PROP).is_null() {
                *(out as *mut HWND) = hwnd;
                return 0;
            }
        }
        1
    }
    let mut hwnd: HWND = null_mut();
    unsafe {
        EnumWindows(Some(find), (&mut hwnd as *mut HWND) as isize);
        !hwnd.is_null() && PostMessageW(hwnd, RESTORE, 0, 0) != 0
    }
}
