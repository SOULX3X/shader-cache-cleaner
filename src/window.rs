//! Keep the standard overlapped-window styles and let Windows own move, sizing,
//! non-client button tracking, the system menu, keyboard commands and snapping.
use eframe::egui::{self, *};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    ptr::null_mut,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{Dwm::*, Gdi::*},
    System::SystemInformation::GetWindowsDirectoryW,
    UI::{
        Controls::MARGINS,
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::*,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

const BAR: f32 = 32.;
const BUTTON: f32 = 46.;
const ID: usize = 0x534343;
pub fn windows_dir() -> Option<PathBuf> {
    let mut data = [0u16; 512];
    // SAFETY: writable wide-character buffer with the declared capacity.
    let len = unsafe { GetWindowsDirectoryW(data.as_mut_ptr(), data.len() as u32) } as usize;
    (1..data.len())
        .contains(&len)
        .then(|| PathBuf::from(OsString::from_wide(&data[..len])))
}

#[derive(Default)]
struct State {
    hover: AtomicU32,
    pressed: AtomicU32,
    scale: AtomicU32,
}
fn hit(x: i32, y: i32, width: i32, height: i32, scale: f32, maximized: bool) -> u32 {
    let edge = if maximized {
        0
    } else {
        (6. * scale).round() as i32
    };
    match (x < edge, x >= width - edge, y < edge, y >= height - edge) {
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
    if y >= (BAR * scale).round() as i32 {
        return HTCLIENT;
    }
    let right = (width - x) as f32 / scale;
    if right <= BUTTON {
        HTCLOSE
    } else if right <= BUTTON * 2. {
        HTMAXBUTTON
    } else if right <= BUTTON * 3. {
        HTMINBUTTON
    } else if (x as f32) < 32. * scale {
        HTSYSMENU
    } else {
        HTCAPTION
    }
}

fn unpack(lp: LPARAM) -> POINT {
    POINT {
        x: lp as i16 as i32,
        y: (lp >> 16) as i16 as i32,
    }
}
fn classify(hwnd: HWND, mut point: POINT, screen: bool, state: &State) -> u32 {
    // SAFETY: the window is live for this callback. All pointers are local.
    unsafe {
        let mut r = RECT::default();
        if (screen && ScreenToClient(hwnd, &mut point) == 0) || GetClientRect(hwnd, &mut r) == 0 {
            return HTCLIENT;
        }
        let scale = f32::from_bits(state.scale.load(Ordering::Relaxed));
        let scale = if scale > 0. {
            scale
        } else {
            GetDpiForWindow(hwnd).max(96) as f32 / 96.
        };
        if point.x < 0 || point.y < 0 || point.x >= r.right || point.y >= r.bottom {
            return HTNOWHERE;
        }
        hit(
            point.x,
            point.y,
            r.right,
            r.bottom,
            scale,
            IsZoomed(hwnd) != 0,
        )
    }
}

fn refresh(hwnd: HWND, state: &State, hot: u32) {
    if state.hover.swap(hot, Ordering::Relaxed) != hot {
        // SAFETY: a null update rectangle invalidates this window only.
        unsafe {
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
    }
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: install gives Windows one strong reference until WM_NCDESTROY.
    // The subclass only runs on the owning event thread. Never borrow the
    // state across a call that could synchronously destroy the HWND.
    unsafe {
        let state = &*(data as *const State);
        match msg {
            WM_NCCALCSIZE if wp != 0 && lp != 0 => {
                if IsZoomed(hwnd) != 0 {
                    // WM_NCCALCSIZE with nonzero wParam supplies NCCALCSIZE_PARAMS.
                    let proposed = &mut (*(lp as *mut NCCALCSIZE_PARAMS)).rgrc[0];
                    let monitor = MonitorFromRect(proposed, MONITOR_DEFAULTTONEAREST);
                    let mut info = MONITORINFO {
                        cbSize: size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    if GetMonitorInfoW(monitor, &mut info) != 0 {
                        *proposed = info.rcWork;
                    }
                }
                return 0;
            }
            WM_NCHITTEST => return classify(hwnd, unpack(lp), true, state) as LRESULT,
            WM_NCRBUTTONDOWN if wp as u32 == HTCAPTION => return 0,
            WM_NCRBUTTONUP if wp as u32 == HTCAPTION => {
                // The application owns its caption, so route the context click
                // to the system-owned menu at the signed screen coordinates.
                let menu = GetSystemMenu(hwnd, 0);
                if !menu.is_null() {
                    let pt = unpack(lp);
                    let zoomed = IsZoomed(hwnd) != 0;
                    for (command, enabled) in [
                        (SC_RESTORE, zoomed),
                        (SC_MAXIMIZE, !zoomed),
                        (SC_MOVE, !zoomed),
                        (SC_SIZE, !zoomed),
                    ] {
                        EnableMenuItem(
                            menu,
                            command,
                            MF_BYCOMMAND | if enabled { MF_ENABLED } else { MF_GRAYED },
                        );
                    }
                    let cmd = TrackPopupMenu(
                        menu,
                        TPM_RETURNCMD | TPM_RIGHTBUTTON,
                        pt.x,
                        pt.y,
                        0,
                        hwnd,
                        std::ptr::null(),
                    );
                    if cmd > 0 {
                        PostMessageW(hwnd, WM_SYSCOMMAND, cmd as usize, 0);
                    }
                }
                return 0;
            }
            WM_NCMOUSEMOVE => {
                refresh(hwnd, state, wp as u32);
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE | TME_NONCLIENT,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut track);
                // Forward non-client hover for the system's Windows 11 snap menu.
            }
            WM_NCMOUSELEAVE => refresh(hwnd, state, 0),
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK
                if matches!(wp as u32, HTMAXBUTTON | HTMINBUTTON | HTCLOSE) =>
            {
                state.pressed.store(wp as u32, Ordering::Relaxed);
                InvalidateRect(hwnd, std::ptr::null(), 0);
                SetCapture(hwnd);
                return 0;
            }
            WM_MOUSEMOVE if state.pressed.load(Ordering::Relaxed) != 0 => {
                refresh(hwnd, state, classify(hwnd, unpack(lp), false, state));
                return 0;
            }
            WM_LBUTTONUP if state.pressed.load(Ordering::Relaxed) != 0 => {
                let pressed = state.pressed.swap(0, Ordering::Relaxed);
                let current = classify(hwnd, unpack(lp), false, state);
                refresh(hwnd, state, 0);
                ReleaseCapture();
                if current == pressed {
                    let command = match pressed {
                        HTCLOSE => SC_CLOSE,
                        HTMINBUTTON => SC_MINIMIZE,
                        _ if IsZoomed(hwnd) != 0 => SC_RESTORE,
                        _ => SC_MAXIMIZE,
                    };
                    PostMessageW(hwnd, WM_SYSCOMMAND, command as usize, 0);
                }
                return 0;
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                if state.pressed.swap(0, Ordering::Relaxed) != 0 {
                    refresh(hwnd, state, 0);
                }
            }
            WM_DPICHANGED => state.scale.store(0, Ordering::Relaxed),
            WM_NCDESTROY => {
                RemoveWindowSubclass(hwnd, Some(subclass), id);
                drop(Arc::from_raw(data as *const State));
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

fn attribute(hwnd: HWND, key: i32, value: i32) -> bool {
    // SAFETY: all attributes used here accept a four-byte BOOL or enumeration.
    unsafe { DwmSetWindowAttribute(hwnd, key as u32, (&raw const value).cast(), 4) >= 0 }
}

#[derive(Default)]
pub struct Chrome {
    hwnd: usize,
    state: Arc<State>,
    dark: Option<bool>,
    mica: bool,
}
impl Chrome {
    pub fn backdrop(&self, bg: Color32) -> Color32 {
        if self.mica {
            bg.gamma_multiply(0.96)
        } else {
            bg
        }
    }
    pub fn install(cc: &eframe::CreationContext<'_>) -> Self {
        let mut this = Self::default();
        let Ok(handle) = cc.window_handle() else {
            return this;
        };
        let RawWindowHandle::Win32(raw) = handle.as_raw() else {
            return this;
        };
        let hwnd = raw.hwnd.get() as HWND;
        let data = Arc::into_raw(this.state.clone());
        // SAFETY: eframe owns this live HWND on the current thread. On failure
        // release our extra reference and keep all original window decorations.
        unsafe {
            if SetWindowSubclass(hwnd, Some(subclass), ID, data as usize) == 0 {
                drop(Arc::from_raw(data));
                return this;
            }
            this.hwnd = hwnd as usize;
            let margin = MARGINS {
                cyTopHeight: 1,
                ..Default::default()
            };
            let extended = DwmExtendFrameIntoClientArea(hwnd, &margin) >= 0;
            attribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
            this.mica = extended && attribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW);
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );
        }
        this
    }
    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        icon: TextureId,
        bg: Color32,
        fg: Color32,
        hover: Color32,
    ) {
        if self.hwnd == 0 {
            return;
        }
        let hwnd = self.hwnd as HWND;
        self.state
            .scale
            .store(ctx.pixels_per_point().to_bits(), Ordering::Relaxed);
        let dark = ctx.style().visuals.dark_mode;
        if self.dark != Some(dark) {
            self.dark = Some(dark);
            attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, dark as i32);
            if self.mica {
                // Extend behind the content. Paint an opaque caption to cover
                // legacy non-client glyphs composited by some Windows themes.
                let m = MARGINS {
                    cxLeftWidth: -1,
                    cxRightWidth: -1,
                    cyTopHeight: -1,
                    cyBottomHeight: -1,
                };
                // SAFETY: the window and borrowed margins remain valid here.
                self.mica = unsafe { DwmExtendFrameIntoClientArea(hwnd, &m) >= 0 };
            }
        }
        let fill = bg;
        TopBottomPanel::top("native-caption")
            .exact_height(BAR)
            .frame(Frame::new().fill(fill))
            .show(ctx, |ui| {
                let r = ui.max_rect();
                let p = ui.painter();
                let y = r.center().y;
                p.image(
                    icon,
                    Rect::from_center_size(pos2(17., y), vec2(16., 16.)),
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
                p.text(
                    pos2(33., y),
                    Align2::LEFT_CENTER,
                    "Shader Cache Cleaner",
                    FontId::proportional(12.),
                    fg,
                );
                let hot = self.state.hover.load(Ordering::Relaxed);
                let down = self.state.pressed.load(Ordering::Relaxed);
                // SAFETY: draw runs only while eframe owns the window.
                let zoomed = unsafe { IsZoomed(hwnd) != 0 };
                for (i, button) in [HTCLOSE, HTMAXBUTTON, HTMINBUTTON].into_iter().enumerate() {
                    let x = r.right() - BUTTON * (i as f32 + 0.5);
                    let area = Rect::from_center_size(pos2(x, y), vec2(BUTTON, BAR));
                    let mut tint = fg;
                    if hot == button {
                        let mut fill = if button == HTCLOSE {
                            tint = Color32::WHITE;
                            Color32::from_rgb(196, 43, 28)
                        } else {
                            hover
                        };
                        if down == hot {
                            fill = fill.gamma_multiply(0.8);
                        }
                        p.rect_filled(area, 0, fill);
                    }
                    let stroke = Stroke::new(1_f32, tint);
                    let line = |a, b, c, d| {
                        p.line_segment([pos2(x + a, y + b), pos2(x + c, y + d)], stroke)
                    };
                    match button {
                        HTCLOSE => {
                            line(-5., -5., 5., 5.);
                            line(-5., 5., 5., -5.);
                        }
                        HTMINBUTTON => {
                            line(-5., 0., 5., 0.);
                        }
                        _ => {
                            let square = if zoomed {
                                line(-3., -4., -3., -5.);
                                line(-3., -5., 5., -5.);
                                line(5., -5., 5., 3.);
                                line(5., 3., 4., 3.);
                                Rect::from_min_max(pos2(x - 5., y - 3.), pos2(x + 3., y + 5.))
                            } else {
                                Rect::from_center_size(pos2(x, y), vec2(10., 10.))
                            };
                            p.rect_stroke(square, 1, stroke, StrokeKind::Middle);
                        }
                    }
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn caption_edges_and_buttons_at_supported_scales() {
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            let w = (900. * scale) as i32;
            let h = (600. * scale) as i32;
            for (x, y, expected) in [
                (0, 0, HTTOPLEFT),
                (w - 1, h - 1, HTBOTTOMRIGHT),
                (w - 1, 0, HTTOPRIGHT),
                (0, h - 1, HTBOTTOMLEFT),
                (0, 55, HTLEFT),
                (w - 1, 55, HTRIGHT),
                (55, 0, HTTOP),
                (55, h - 1, HTBOTTOM),
            ] {
                assert_eq!(hit(x, y, w, h, scale, false), expected);
            }
            for (offset, button) in [
                (23., HTCLOSE),
                (69., HTMAXBUTTON),
                (115., HTMINBUTTON),
                (180., HTCAPTION),
            ] {
                assert_eq!(
                    hit(
                        w - (scale * offset) as i32,
                        (16. * scale) as i32,
                        w,
                        h,
                        scale,
                        false
                    ),
                    button
                );
            }
            assert_eq!(hit(w - 1, 0, w, h, scale, true), HTCLOSE);
        }
    }
}
