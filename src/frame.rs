//! Let Windows handle moving, snapping and resizing the custom title bar.
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::ScreenToClient,
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GetClientRect, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT,
            HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IsZoomed, WM_NCDESTROY, WM_NCHITTEST,
        },
    },
};
use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

// Shared with the egui layout. Dimensions are in logical points.
pub const HEIGHT: f32 = 52.0;
pub const BUTTON_WIDTH: f32 = 46.0;

pub fn install(window: &Window, scale: f32) -> Result<(), Box<dyn std::error::Error>> {
    let RawWindowHandle::Win32(handle) = window.window_handle()?.as_raw() else {
        return Err("Không lấy được cửa sổ Windows.".into());
    };
    // Reusing the same callback and ID updates the scale without stacking callbacks.
    // The UI thread owns the window. No pointer to Rust state crosses the callback.
    let hwnd = handle.hwnd.get() as HWND;
    if unsafe { SetWindowSubclass(hwnd, Some(frame_proc), 1, scale.to_bits() as usize) } == 0 {
        return Err("Không thiết lập được thanh tiêu đề.".into());
    }
    Ok(())
}

unsafe extern "system" fn frame_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    if msg == WM_NCHITTEST {
        // Screen coordinates can be negative on secondary monitors.
        let mut pt = POINT {
            x: l as i16 as i32,
            y: (l >> 16) as i16 as i32,
        };
        let mut rect = RECT::default();
        if unsafe { ScreenToClient(hwnd, &mut pt) != 0 && GetClientRect(hwnd, &mut rect) != 0 } {
            let scale = f32::from_bits(data as u32);
            let maximized = unsafe { IsZoomed(hwnd) != 0 };
            return hit_test(pt.x, pt.y, rect.right, rect.bottom, scale, maximized) as LRESULT;
        }
    } else if msg == WM_NCDESTROY {
        unsafe { RemoveWindowSubclass(hwnd, Some(frame_proc), id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

fn hit_test(x: i32, y: i32, width: i32, height: i32, scale: f32, maximized: bool) -> u32 {
    let px = |points: f32| (points * scale).round() as i32;
    if !maximized {
        let edge = px(6.0);
        let left = x < edge;
        let right = x >= width - edge;
        let top = y < edge;
        let bottom = y >= height - edge;
        match (left, right, top, bottom) {
            (true, _, true, _) => return HTTOPLEFT,
            (_, true, true, _) => return HTTOPRIGHT,
            (true, _, _, true) => return HTBOTTOMLEFT,
            (_, true, _, true) => return HTBOTTOMRIGHT,
            (true, _, _, _) => return HTLEFT,
            (_, true, _, _) => return HTRIGHT,
            (_, _, true, _) => return HTTOP,
            (_, _, _, true) => return HTBOTTOM,
            _ => {}
        }
    }
    if y < px(HEIGHT) && x < width - px(3.0 * BUTTON_WIDTH) {
        HTCAPTION
    } else {
        HTCLIENT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caption_excludes_controls_and_navigation_at_multiple_scales() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let px = |v: f32| (v * scale).round() as i32;
            let width = px(448.0);
            let hit = |x, y| hit_test(x, y, width, px(390.0), scale, false);
            let start = width - px(3.0 * BUTTON_WIDTH);
            assert_eq!(hit(start - 1, px(25.0)), HTCAPTION);
            assert_eq!(hit(start, px(25.0)), HTCLIENT);
            assert_eq!(hit(px(40.0), px(HEIGHT)), HTCLIENT);
            assert_eq!(hit(px(40.0), px(HEIGHT) - 1), HTCAPTION);
        }
    }

    #[test]
    fn resize_edges_take_priority_only_when_restored() {
        for (x, y, zone) in [
            (0, -1, HTTOPLEFT),
            (400, 0, HTTOP),
            (819, 0, HTTOPRIGHT),
            (0, 220, HTLEFT),
            (819, 220, HTRIGHT),
            (0, 549, HTBOTTOMLEFT),
            (400, 549, HTBOTTOM),
            (819, 549, HTBOTTOMRIGHT),
        ] {
            assert_eq!(hit_test(x, y, 820, 550, 1.0, false), zone);
            assert!(matches!(
                hit_test(x, y, 820, 550, 1.0, true),
                HTCLIENT | HTCAPTION
            ));
        }
        assert_eq!(hit_test(819, 0, 820, 550, 1.0, true), HTCLIENT);
    }
}
