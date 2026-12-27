//! A non-activating notification and a resizable in-memory image viewer. Each
//! viewer owns its original capture, independent of the clipboard and later shots.
use super::*;
use smooth_platform::{image::Pixels, util};
use std::cell::RefCell;
use std::sync::Arc;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;

const CARD: PCWSTR = w!("DriftCapturePreview");
const VIEWER: PCWSTR = w!("DriftImageViewer");
const TITLE: PCWSTR = w!("Drift screenshot");
const DARK: u32 = 0x111419;

pub(super) fn dismiss() {
    unsafe {
        if let Ok(h) = FindWindowW(CARD, TITLE) {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == std::process::id() {
                let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                let _ = windows::Win32::Graphics::Dwm::DwmFlush();
            }
        }
    }
}
pub(super) fn show(image: Arc<Pixels>) {
    let (x, y) = util::cursor();
    let _ = std::thread::Builder::new().name("capture preview".into()).spawn(move || {
        if let Err(e) = present(image, POINT { x, y }) {
            eprintln!("Capture preview: {e}");
        }
    });
}

fn fit(p: &Pixels, b: Area, zoom: f32, offset: POINT) -> Area {
    let scale = (b.w as f32 / p.w as f32).min(b.h as f32 / p.h as f32).min(1.) * zoom;
    let w = ((p.w as f32 * scale).round() as i32).max(1);
    let h = ((p.h as f32 * scale).round() as i32).max(1);
    let dx = ((w - b.w) / 2).max(0);
    let dy = ((h - b.h) / 2).max(0);
    area(b.x + (b.w - w) / 2 + offset.x.clamp(-dx, dx), b.y + (b.h - h) / 2 + offset.y.clamp(-dy, dy), w, h)
}
fn blit(dc: HDC, p: &Pixels, r: Area) {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: p.w as i32, biHeight: -(p.h as i32), biPlanes: 1, biBitCount: 32, ..Default::default() },
        ..Default::default()
    };
    unsafe {
        SetStretchBltMode(dc, if r.w < p.w as i32 { HALFTONE } else { COLORONCOLOR });
        let _ = SetBrushOrgEx(dc, 0, 0, None);
        StretchDIBits(dc, r.x, r.y, r.w, r.h, 0, 0, p.w as i32, p.h as i32, Some(p.bgra.as_ptr().cast()), &info, DIB_RGB_COLORS, SRCCOPY);
    }
}

fn thumbnail(image: &Pixels, scale: f32) -> Result<(Canvas, Area)> {
    let px = |x: i32| (x as f32 * scale).round() as i32;
    let card = Canvas::new(px(326), px(192))?;
    card.panel(card.bounds, 0, 0x505965);
    card.panel(card.bounds.pad(-1), 0, DARK);
    let slot = area(px(9), px(9), px(308), px(130));
    card.panel(slot, 0, 0x090b10);
    blit(card.dc, image, fit(image, slot, 1., POINT::default()));
    let info = area(px(14), px(142), px(258), px(23));
    card.label(info, "Screenshot copied", px(14), 0x7ce9cf, false);
    card.label(info.offset(0, px(19)), &format!("{} × {} px    ·    Click to view", image.w, image.h), px(12), 0xc5cdd9, false);
    let close = area(px(278), px(144), px(40), px(40));
    card.label(close, "×", px(21), 0xdde3ed, true);
    Ok((card, close))
}
struct View {
    image: Arc<Pixels>,
    card: Option<Canvas>,
    zoom: f32,
    offset: POINT,
}
thread_local! {
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let mut rect = RECT::default();
                let _ = GetClientRect(h, &mut rect);
                VIEW.with_borrow(|state| {
                    let Some(v) = state else { return };
                    if let Some(card) = &v.card {
                        card.paint_to(dc, card.bounds);
                    } else {
                        SetDCBrushColor(dc, COLORREF(DARK.swap_bytes() >> 8));
                        FillRect(dc, &rect, HBRUSH(GetStockObject(DC_BRUSH).0));
                        let r = fit(&v.image, area(0, 0, rect.right, rect.bottom), v.zoom, v.offset);
                        blit(dc, &v.image, r);
                    }
                });
                let _ = EndPaint(h, &ps);
                return LRESULT(0);
            }
            WM_CLOSE => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            WM_SIZE => {
                let _ = InvalidateRect(Some(h), None, false);
            }
            _ => {}
        }
        DefWindowProcW(h, msg, w, l)
    }
}

fn present(image: Arc<Pixels>, at: POINT) -> Result<()> {
    unsafe {
        let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(monitor, &mut info).ok()?;
        let work = info.rcWork;
        let (mut x, mut y) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        let scale = x as f32 / 96.;
        let px = |v: i32| (v as f32 * scale).round() as i32;
        let instance = GetModuleHandleW(None)?.into();
        for (name, cursor) in [(CARD, IDC_HAND), (VIEWER, IDC_ARROW)] {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hCursor: LoadCursorW(None, cursor)?, hInstance: instance, lpszClassName: name, ..Default::default() });
        }
        let (card, close) = thumbnail(&image, scale)?;
        let r = card.bounds;
        VIEW.set(Some(View { image: image.clone(), card: Some(card), zoom: 1., offset: POINT::default() }));
        let popup = window::Window(CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            CARD,
            TITLE,
            WS_POPUP,
            work.right - r.w - px(18),
            work.bottom - r.h - px(68),
            r.w,
            r.h,
            None,
            None,
            Some(instance),
            None,
        )?);
        let _ = SetWindowDisplayAffinity(popup.0, WDA_EXCLUDEFROMCAPTURE);
        if SetTimer(Some(popup.0), 1, 6000, None) == 0 {
            return Err(Error::from_thread());
        }
        let _ = ShowWindow(popup.0, SW_SHOWNOACTIVATE);
        let mut msg = MSG::default();
        loop {
            if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                return Ok(());
            }
            match msg.message {
                WM_TIMER | WM_RBUTTONUP => return Ok(()),
                WM_LBUTTONUP if close.contains(point(msg.lParam)) => return Ok(()),
                WM_LBUTTONUP => break,
                _ => {
                    DispatchMessageW(&msg);
                }
            }
        }
        drop(popup);
        VIEW.with_borrow_mut(|v| v.as_mut().unwrap().card = None);
        let width = work.right - work.left;
        let height = work.bottom - work.top;
        let w = (image.w as i32 + px(32)).max(px(560)).min(width * 9 / 10);
        let h = (image.h as i32 + px(60)).max(px(360)).min(height * 9 / 10);
        let title = HSTRING::from(format!("Drift   ·   {} × {}   ·   Scroll to zoom    /    Drag to pan    /    Ctrl+S to save", image.w, image.h));
        let viewer =
            window::Window(CreateWindowExW(WS_EX_APPWINDOW, VIEWER, &title, WS_OVERLAPPEDWINDOW, work.left + (width - w) / 2, work.top + (height - h) / 2, w, h, None, None, Some(instance), None)?);
        let _ = ShowWindow(viewer.0, SW_SHOW);
        crate::win::focus(util::id(viewer.0));
        let mut drag = None;
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            match msg.message {
                WM_KEYDOWN if msg.wParam.0 == VK_ESCAPE.0 as usize => break,
                WM_KEYDOWN if msg.wParam.0 == VK_S.0 as usize && crate::win::held(VK_CONTROL) => {
                    window::save_as(&image)?;
                }
                WM_MOUSEWHEEL | WM_RBUTTONUP => {
                    VIEW.with_borrow_mut(|v| {
                        let view = v.as_mut().unwrap();
                        view.zoom = if msg.message == WM_RBUTTONUP { 1. } else { (view.zoom * if (msg.wParam.0 >> 16) as i16 > 0 { 1.25 } else { 0.8 }).clamp(1., 32.) };
                        if view.zoom == 1. {
                            view.offset = POINT::default();
                        }
                    });
                    let _ = InvalidateRect(Some(viewer.0), None, false);
                }
                WM_LBUTTONDOWN => {
                    drag = Some((point(msg.lParam), VIEW.with_borrow(|v| v.as_ref().unwrap().offset)));
                    SetCapture(viewer.0);
                }
                WM_MOUSEMOVE if GetCapture() == viewer.0 => {
                    if let Some((start, offset)) = drag {
                        let p = point(msg.lParam);
                        VIEW.with_borrow_mut(|v| v.as_mut().unwrap().offset = POINT { x: offset.x + p.x - start.x, y: offset.y + p.y - start.y });
                        let _ = InvalidateRect(Some(viewer.0), None, false);
                    }
                }
                WM_LBUTTONUP => {
                    drag = None;
                    let _ = ReleaseCapture();
                }
                _ => {
                    DispatchMessageW(&msg);
                }
            }
        }
        Ok(())
    }
}
fn point(l: LPARAM) -> POINT {
    POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 }
}

#[cfg(test)]
#[test]
fn preview_fits_and_zooms_without_changing_the_image() {
    let p = Pixels { w: 480, h: 240, bgra: [0x9f, 0xdb, 0x24, 255].repeat(480 * 240) };
    let slot = area(0, 0, 160, 160);
    assert_eq!(fit(&p, slot, 1., POINT::default()), area(0, 40, 160, 80));
    assert_eq!(fit(&p, slot, 2., POINT { x: -400, y: 180 }), area(-160, 0, 320, 160));
    let (mut card, close) = thumbnail(&p, 1.).unwrap();
    assert!(card.bounds.contains(POINT { x: close.x, y: close.y }));
    assert_eq!(card.crop(area(160, 65, 1, 1)).bgra, [0x9f, 0xdb, 0x24, 255]);
    if let Some(path) = std::env::var_os("DRIFT_TEST_CARD_PNG") {
        unsafe {
            windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED).ok().unwrap();
        }
        smooth_platform::image::save_png(std::path::Path::new(&path), &card.crop(card.bounds)).unwrap();
    }
}
