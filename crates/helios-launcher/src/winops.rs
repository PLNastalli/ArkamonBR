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
