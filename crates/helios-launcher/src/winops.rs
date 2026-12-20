use gpui::Window;

#[cfg(windows)]
fn active_hwnd() -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    unsafe {
        let hwnd = GetActiveWindow();
        if hwnd.is_null() {
            GetForegroundWindow()
        } else {
            hwnd
        }
    }
}

/// Starts a native window move loop. GPUI 0.3's Windows backend leaves
/// PlatformWindow::start_window_move unimplemented, so we hand the click to
/// DefWindowProc as an HTCAPTION non-client press.
#[cfg(windows)]
pub fn start_window_drag(_window: &mut Window) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        PostMessageW, HTCAPTION, WM_NCLBUTTONDOWN,
    };
    unsafe {
        let hwnd = active_hwnd();
        if !hwnd.is_null() {
            ReleaseCapture();
            PostMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
        }
    }
}

#[cfg(not(windows))]
pub fn start_window_drag(window: &mut Window) {
    window.start_window_move();
}

/// Toggles maximize/restore. GPUI's Windows zoom() only ever maximizes, which
/// leaves the window stuck when the user clicks the maximize button again.
#[cfg(windows)]
pub fn toggle_maximize(_window: &mut Window) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsZoomed, ShowWindowAsync, SW_MAXIMIZE, SW_RESTORE,
    };
    unsafe {
        let hwnd = active_hwnd();
        if !hwnd.is_null() {
            if IsZoomed(hwnd) != 0 {
                ShowWindowAsync(hwnd, SW_RESTORE);
            } else {
                ShowWindowAsync(hwnd, SW_MAXIMIZE);
            }
        }
    }
}

#[cfg(not(windows))]
pub fn toggle_maximize(window: &mut Window) {
    window.zoom_window();
}


#[cfg(windows)]
static INSTANCE_HANDLE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

#[cfg(windows)]
fn focus_launcher_window() {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, EnumWindows, GetWindowTextW, IsIconic, IsWindowVisible,
        SetForegroundWindow, SetWindowPos, ShowWindow, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE,
        SWP_NOSIZE, SWP_SHOWWINDOW, SW_RESTORE, SW_SHOW,
    };
    unsafe extern "system" fn find_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let mut buf = [0u16; 128];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), 128);
        if n > 0 {
            let title = String::from_utf16_lossy(&buf[..n as usize]);
            if title == "ArkamonBR" {
                *(lparam as *mut HWND) = hwnd;
                return 0;
            }
        }
        1
    }
    unsafe {
        let mut hwnd: HWND = std::ptr::null_mut();
        EnumWindows(Some(find_proc), &mut hwnd as *mut HWND as LPARAM);
        if hwnd.is_null() {
            return;
        }
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        } else {
            ShowWindow(hwnd, SW_SHOW);
        }
        BringWindowToTop(hwnd);
        SetForegroundWindow(hwnd);
        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
        SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
        SetForegroundWindow(hwnd);
    }
}

/// Acquires the per-session single-instance mutex. Returns `false` when
/// another launcher instance is already running (it is brought to front).
#[cfg(windows)]
pub fn acquire_single_instance() -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name_str = std::env::var("ARK_SINGLE_INSTANCE_NAME")
        .unwrap_or_else(|_| "Local\\ArkamonBR-Launcher-SingleInstance".to_string());
    let name: Vec<u16> = std::ffi::OsStr::new(&name_str)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if handle.is_null() {
            return true;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(handle);
            focus_launcher_window();
            false
        } else {
            INSTANCE_HANDLE.store(handle as isize, std::sync::atomic::Ordering::SeqCst);
            true
        }
    }
}

/// Releases the single-instance mutex (used before spawning the restarted
/// process during a self-update so it can take over the lock).
#[cfg(windows)]
pub fn release_single_instance() {
    let h = INSTANCE_HANDLE.swap(0, std::sync::atomic::Ordering::SeqCst);
    if h != 0 {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(h as *mut core::ffi::c_void);
        }
    }
}

/// Whether a process with the given pid is still alive.
#[cfg(windows)]
pub fn process_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code: u32 = 0;
        let ok = GetExitCodeProcess(h, &mut code);
        CloseHandle(h);
        ok != 0 && code == 259
    }
}

#[cfg(not(windows))]
pub fn acquire_single_instance() -> bool {
    true
}
#[cfg(not(windows))]
pub fn release_single_instance() {}
#[cfg(not(windows))]
pub fn process_alive(_pid: u32) -> bool {
    false
}
