//! An auto-reset event is both the session lock and a queued activation during startup.
use std::hash::{DefaultHasher, Hash, Hasher};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0},
    System::Threading::{CreateEventW, SetEvent, WaitForSingleObject, INFINITE},
    UI::WindowsAndMessaging::{AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId},
};

pub struct Activation(HANDLE);
// Ownership moves once to the waiter. Event handles are thread-independent.
unsafe impl Send for Activation {}
impl Drop for Activation {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub fn acquire() -> Option<Activation> {
    let mut profile = DefaultHasher::new();
    crate::profile::fixture_root()
        .expect("Invalid profile")
        .hash(&mut profile);
    let name: Vec<u16> = format!("Local\\app.codexdeck.desktop.{:x}\0", profile.finish())
        .encode_utf16()
        .collect();
    unsafe {
        let handle = CreateEventW(std::ptr::null(), 0, 0, name.as_ptr());
        let error = GetLastError();
        assert!(
            !handle.is_null(),
            "Cannot initialize activation event: {error}"
        );
        let event = Activation(handle);
        if error != ERROR_ALREADY_EXISTS {
            return Some(event);
        }
        for code in crate::language::tray_catalog()
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .chain(["zh-CN"])
        {
            let title = crate::language::app_title(code);
            let wide: Vec<u16> = title.encode_utf16().chain([0]).collect();
            let hwnd = FindWindowW(std::ptr::null(), wide.as_ptr());
            let mut pid = 0;
            if !hwnd.is_null() && GetWindowThreadProcessId(hwnd, &mut pid) != 0 && pid != 0 {
                AllowSetForegroundWindow(pid);
                break;
            }
        }
        SetEvent(event.0);
        None
    }
}

impl Activation {
    pub fn listen(self, app: tauri::AppHandle) {
        std::thread::spawn(move || {
            while self.wait() {
                let _ = crate::window::show_main_window_internal(&app);
            }
        });
    }

    fn wait(&self) -> bool {
        unsafe { WaitForSingleObject(self.0, INFINITE) == WAIT_OBJECT_0 }
    }
}
