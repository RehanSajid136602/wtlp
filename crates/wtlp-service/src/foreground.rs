//! Event-driven foreground window watcher using `SetWinEventHook`
//! (`EVENT_SYSTEM_FOREGROUND` + `WINEVENT_OUTOFCONTEXT`).
//! Zero busy-wait polling: runs a standard Windows message pump on a dedicated thread
//! and emits the focused executable basename whenever focus changes.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;
use std::ptr;
use std::sync::OnceLock;
use std::thread::{self, JoinHandle};

use tokio::sync::mpsc::UnboundedSender;
use windows_sys::Win32::Foundation::{CloseHandle, HWND};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, GetWindowThreadProcessId, PostThreadMessageW,
    TranslateMessage, EVENT_SYSTEM_FOREGROUND, MSG, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
    WM_QUIT,
};

static FOREGROUND_TX: OnceLock<UnboundedSender<String>> = OnceLock::new();

pub struct ForegroundWatcher {
    thread_id: u32,
    join: Option<JoinHandle<()>>,
}

impl ForegroundWatcher {
    pub fn spawn(tx: UnboundedSender<String>) -> Option<Self> {
        let _ = FOREGROUND_TX.set(tx);
        let (tid_tx, tid_rx) = std::sync::mpsc::channel::<u32>();

        let join = thread::Builder::new()
            .name("wtlp-fg-hook".to_string())
            .spawn(move || unsafe {
                let tid = windows_sys::Win32::System::Threading::GetCurrentThreadId();
                let _ = tid_tx.send(tid);

                let hook: HWINEVENTHOOK = SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    ptr::null_mut(),
                    Some(win_event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                if hook.is_null() {
                    tracing::warn!("SetWinEventHook(EVENT_SYSTEM_FOREGROUND) failed");
                    return;
                }

                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                UnhookWinEvent(hook);
            })
            .ok()?;

        let thread_id = tid_rx.recv().ok()?;
        Some(Self {
            thread_id,
            join: Some(join),
        })
    }
}

impl Drop for ForegroundWatcher {
    fn drop(&mut self) {
        unsafe {
            PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
        }
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _ms_event_time: u32,
) {
    if event != EVENT_SYSTEM_FOREGROUND || hwnd.is_null() {
        return;
    }
    let Some(tx) = FOREGROUND_TX.get() else {
        return;
    };

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 {
        return;
    }

    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if handle.is_null() {
        return;
    }

    let mut buf = [0u16; 1024];
    let mut size = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size);
    CloseHandle(handle);

    if ok != 0 && size > 0 {
        let full = OsString::from_wide(&buf[..size as usize]);
        if let Some(name) = Path::new(&full).file_name() {
            let _ = tx.send(name.to_string_lossy().into_owned());
        }
    }
}
