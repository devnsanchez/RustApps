//! Read-only RustMeeter status after the native channel has verified its PID.
//! Use the same root marker as RustMeeter's instance.rs and ID as tray.rs.
use serde_json::{Value, json};
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Foundation::RECT,
        UI::{
            Shell::{NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect},
            WindowsAndMessaging::{
                FindWindowExW, GetPropW, GetWindowThreadProcessId, IsWindowVisible,
            },
        },
    },
    core::w,
};

pub fn read(pid: u32) -> Value {
    let mut previous = null_mut();
    // SAFETY: local output buffers and static UTF-16 names. Read only the
    // registered RustMeeter root for this PID. Never send window commands.
    unsafe {
        loop {
            let root = FindWindowExW(null_mut(), previous, null(), w!("RustMeeter"));
            if root.is_null() {
                return Value::Null;
            }
            previous = root;
            let mut owner = 0;
            GetWindowThreadProcessId(root, &mut owner);
            if owner != pid || GetPropW(root, w!("RustMeeter.Console.Root.1")) != root {
                continue;
            }
            let icon = NOTIFYICONIDENTIFIER {
                cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
                hWnd: root,
                uID: 1,
                ..Default::default()
            };
            let mut rect = RECT::default();
            let result = Shell_NotifyIconGetRect(&icon, &mut rect);
            let hidden = IsWindowVisible(root) == 0;
            if GetWindowThreadProcessId(root, &mut owner) == 0 || owner != pid {
                return Value::Null;
            }
            return json!({"console_hidden":hidden, "icon_confirmed":result >= 0});
        }
    }
}
