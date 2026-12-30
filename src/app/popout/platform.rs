/// Find this process's pop-out window by its generation-scoped title.
#[cfg(target_os = "windows")]
fn find_popout_window(tab_id: u64, generation: u64) -> Option<windows::Win32::Foundation::HWND> {
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId};
    use windows::core::PCWSTR;

    let title = format!("Pop-out · JPEG Viewer · Tab {tab_id} · Instance {generation}");
    let title = title.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let mut previous = None;
    loop {
        // SAFETY: the title is NUL-terminated and outlives each call.
        let hwnd =
            unsafe { FindWindowExW(None, previous, PCWSTR::null(), PCWSTR(title.as_ptr())).ok()? };
        let mut process = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut process)) };
        if process == unsafe { GetCurrentProcessId() } {
            return Some(hwnd);
        }
        previous = Some(hwnd);
    }
}

/// winit gives every undecorated window a drop shadow by adding a one-pixel
/// non-client margin, and ignores egui's `has_shadow` on Windows. Subclass the
/// pop-out so that margin (and with it the shadow) can be removed.
#[cfg(target_os = "windows")]
fn set_popout_frameless_shadow(hwnd: windows::Win32::Foundation::HWND, remove: bool) {
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        IsZoomed, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        SetWindowPos, WM_NCCALCSIZE,
    };

    unsafe extern "system" fn frame_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        remove: usize,
    ) -> LRESULT {
        // Returning zero leaves the client area equal to the whole window.
        // Maximized windows stay with winit, which fits them to the work area.
        if message == WM_NCCALCSIZE
            && wparam.0 != 0
            && remove != 0
            && !unsafe { IsZoomed(hwnd) }.as_bool()
        {
            return LRESULT(0);
        }
        unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
    }

    // SAFETY: called on the thread that owns `hwnd`; the callback is static and
    // carries only an integer flag.
    unsafe {
        let _ = SetWindowSubclass(hwnd, Some(frame_proc), 0x4A50, usize::from(remove));
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

#[cfg(target_os = "windows")]
pub(super) fn enable_popout_dwm_transparency(tab_id: u64, generation: u64) -> bool {
    use windows::Win32::Graphics::Dwm::{
        DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND, DwmEnableBlurBehindWindow,
    };
    use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject};
    use windows::core::BOOL;

    // eframe 0.38's native renderer can clear the transparent attribute while
    // finalizing child viewports on Windows. Register this top-level HWND with
    // DWM's alpha-compositing path after it has been created and shown. An empty
    // blur region enables per-pixel alpha without adding the dark blur effect.
    unsafe {
        let Some(hwnd) = find_popout_window(tab_id, generation) else {
            return false;
        };
        let region = CreateRectRgn(0, 0, -1, -1);
        if region.is_invalid() {
            return false;
        }
        let blur_behind = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: BOOL(1),
            hRgnBlur: region,
            fTransitionOnMaximized: BOOL(0),
        };
        let applied = DwmEnableBlurBehindWindow(hwnd, &blur_behind).is_ok();
        let _ = DeleteObject(region.into());
        applied
    }
}

#[cfg(target_os = "windows")]
pub(super) fn apply_popout_native_window_effects(
    tab_id: u64,
    generation: u64,
    remove_effects: bool,
    remove_decorations: bool,
) -> bool {
    use std::ffi::c_void;
    use std::mem::{size_of, size_of_val};
    use windows::Win32::Graphics::Dwm::{
        DWM_SYSTEMBACKDROP_TYPE, DWM_WINDOW_CORNER_PREFERENCE, DWMSBT_AUTO, DWMSBT_NONE,
        DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT, DWMWA_COLOR_NONE, DWMWA_SYSTEMBACKDROP_TYPE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT, DWMWCP_DONOTROUND, DwmSetWindowAttribute,
    };

    // SAFETY: `FindWindowW` resolves the exact, generation-scoped top-level
    // pop-out. Each attribute pointer refers to an initialized local value that
    // remains alive for the duration of the synchronous DWM call.
    unsafe {
        let Some(hwnd) = find_popout_window(tab_id, generation) else {
            return false;
        };

        let corner: DWM_WINDOW_CORNER_PREFERENCE = if remove_effects {
            DWMWCP_DONOTROUND
        } else {
            DWMWCP_DEFAULT
        };
        let border = if remove_effects {
            DWMWA_COLOR_NONE
        } else {
            DWMWA_COLOR_DEFAULT
        };
        let backdrop: DWM_SYSTEMBACKDROP_TYPE = if remove_effects {
            DWMSBT_NONE
        } else {
            DWMSBT_AUTO
        };
        let corner_result = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const DWM_WINDOW_CORNER_PREFERENCE).cast::<c_void>(),
            size_of_val(&corner) as u32,
        );
        let border_result = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&border as *const u32).cast::<c_void>(),
            size_of::<u32>() as u32,
        );
        let backdrop_result = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&backdrop as *const DWM_SYSTEMBACKDROP_TYPE).cast::<c_void>(),
            size_of_val(&backdrop) as u32,
        );

        set_popout_frameless_shadow(hwnd, remove_effects && remove_decorations);

        // These attributes are not available on every supported Windows build.
        let _ = (corner_result, border_result, backdrop_result);
        true
    }
}

#[cfg(not(target_os = "windows"))]
pub(super) fn apply_popout_native_window_effects(
    _tab_id: u64,
    _generation: u64,
    _remove_effects: bool,
    _remove_decorations: bool,
) -> bool {
    // Other platforms receive egui/winit's has_shadow and undecorated-window hints.
    true
}

#[cfg(target_os = "windows")]
pub(super) fn detach_popout_owner(tab_id: u64, generation: u64) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        GW_OWNER, GWLP_HWNDPARENT, GetWindow, SetWindowLongPtrW,
    };

    // Find by our unique tab-scoped title. Deferred viewports are created as
    // top-level owned windows; Win32 hides owned windows when their owner is
    // minimized. Clearing GWLP_HWNDPARENT makes the pop-out an independent
    // top-level window while keeping it in the same process and UI lifecycle.
    unsafe {
        let Some(hwnd) = find_popout_window(tab_id, generation) else {
            return false;
        };
        let owner_is_detached = || GetWindow(hwnd, GW_OWNER).is_ok_and(|owner| owner.is_invalid());
        if owner_is_detached() {
            return true;
        }
        let _previous_owner = SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, 0);
        owner_is_detached()
    }
}

#[cfg(not(target_os = "windows"))]
pub(super) fn detach_popout_owner(_tab_id: u64, _generation: u64) -> bool {
    // The native parent-owner minimize behavior addressed above is Windows
    // specific. Deferred viewports already repaint independently elsewhere.
    true
}

#[cfg(target_os = "windows")]
pub(super) fn enforce_bottom_z_order(tab_id: u64, generation: u64) {
    use windows::Win32::UI::WindowsAndMessaging::{
        HWND_BOTTOM, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
    };

    unsafe {
        if let Some(hwnd) = find_popout_window(tab_id, generation) {
            {
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_BOTTOM),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub(super) fn enforce_bottom_z_order(_tab_id: u64, _generation: u64) {
    // Other window managers receive egui's WindowLevel::AlwaysOnBottom hint.
}
