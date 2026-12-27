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
const SAVE: char = '\u{E74E}';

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
pub(super) fn show(image: Arc<Pixels>, style: Style) {
    let (x, y) = util::cursor();
    let _ = std::thread::Builder::new().name("capture preview".into()).spawn(move || {
        if let Err(e) = present(image, POINT { x, y }, style) {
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

pub(super) fn rounded_blit(dc: HDC, image: &Pixels, slot: Area, dest: Area, radius: i32) {
    unsafe {
        let clip = CreateRoundRectRgn(slot.x, slot.y, slot.rect().right + 1, slot.rect().bottom + 1, radius * 2, radius * 2);
        SelectClipRgn(dc, Some(clip));
        blit(dc, image, dest);
        SelectClipRgn(dc, None);
        let _ = DeleteObject(clip.into());
    }
}

fn thumbnail(image: &Pixels, scale: f32, c: Palette) -> Result<(Canvas, Area)> {
    let px = |x: i32| (x as f32 * scale).round() as i32;
    let card = Canvas::new(px(324), px(204))?;
    card.panel(card.bounds, 0, hex(c.solid));
    let slot = area(px(10), px(10), px(304), px(132));
    card.round(slot, px(14), c.well);
    rounded_blit(card.dc, image, slot, fit(image, slot, 1., POINT::default()), px(14));
    let badge = area(px(16), px(157), px(32), px(32));
    card.dot(badge, hex(c.accent));
    card.icon(badge, g::CHECK, px(16), c.on_accent);
    let info = area(px(56), px(152), px(210), px(22));
    card.label(info, tr("Screenshot copied"), px(14), hex(c.text), false);
    card.label(info.offset(0, px(19)), &format!("{} × {} px", image.w, image.h), px(12), hex(c.solid.mix(c.text, 0.68)), false);
    let close = area(px(272), px(154), px(38), px(38));
    card.round(close.pad(-px(3)), px(12), c.card);
    card.icon(close, g::CLOSE, px(14), c.text);
    Ok((card, close))
}

#[derive(Clone, Copy, PartialEq)]
enum Control {
    Out,
    Reset,
    In,
    Save,
}

struct Footer {
    surface: Canvas,
    scale: f32,
    controls: [(Area, Control); 4],
}

impl Footer {
    fn new(scale: f32) -> Result<Self> {
        let px = |v: i32| (v as f32 * scale).round() as i32;
        let surface = Canvas::new(px(304), px(54))?;
        let button = |x, w| area(px(x), px(8), px(w), px(36));
        let controls = [(button(4, 36), Control::Out), (button(44, 68), Control::Reset), (button(116, 36), Control::In), (button(172, 128), Control::Save)];
        Ok(Self { surface, scale, controls })
    }
    fn draw(&self, c: Palette, zoom: f32, hover: Option<Control>) {
        let px = |v: i32| (v as f32 * self.scale).round() as i32;
        let f = &self.surface;
        f.panel(f.bounds, 0, hex(c.solid));
        for (r, control) in self.controls {
            let hot = Some(control) == hover;
            let mut fill = if control == Control::Save { c.accent } else { c.card };
            if hot {
                fill = if control == Control::Save { c.accent.mix(c.on_accent, 0.12) } else { c.raised };
            }
            f.round(r, px(12), fill);
            match control {
                Control::Out => f.icon(r, '\u{E738}', px(14), c.text),
                Control::In => f.icon(r, g::ADD, px(14), c.text),
                Control::Reset => {
                    let label = if zoom == 1. { tr("Fit").into() } else { format!("{zoom:.2}×") };
                    f.label(r, &label, px(13), hex(c.text), true);
                }
                Control::Save => {
                    f.icon(area(r.x + px(7), r.y, px(28), r.h), SAVE, px(15), c.on_accent);
                    f.label(area(r.x + px(32), r.y, r.w - px(40), r.h), tr("Save PNG"), px(13), hex(c.on_accent), true);
                }
            }
        }
    }
    fn position(&self, r: RECT) -> Area {
        let b = self.surface.bounds;
        b.offset((r.right - b.w) / 2, r.bottom - b.h)
    }
    fn hit(&self, r: RECT, p: POINT) -> Option<Control> {
        let b = self.position(r);
        self.controls.iter().find_map(|(a, c)| a.offset(b.x, b.y).contains(p).then_some(*c))
    }
}

struct View {
    image: Arc<Pixels>,
    card: Option<Canvas>,
    pal: Palette,
    footer: Footer,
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
                        SetDCBrushColor(dc, COLORREF(hex(v.pal.solid).swap_bytes() >> 8));
                        FillRect(dc, &rect, HBRUSH(GetStockObject(DC_BRUSH).0));
                        let footer = v.footer.position(rect);
                        if ps.rcPaint.top < footer.y {
                            let r = fit(&v.image, area(0, 0, rect.right, footer.y.max(1)), v.zoom, v.offset);
                            let saved = SaveDC(dc);
                            IntersectClipRect(dc, 0, 0, rect.right, footer.y);
                            blit(dc, &v.image, r);
                            let _ = RestoreDC(dc, saved);
                        }
                        let _ = BitBlt(dc, footer.x, footer.y, footer.w, footer.h, Some(v.footer.surface.dc), 0, 0, SRCCOPY);
                    }
                });
                let _ = EndPaint(h, &ps);
                return LRESULT(0);
            }
            WM_CLOSE => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            WM_GETMINMAXINFO => {
                VIEW.with_borrow(|state| {
                    if let Some(v) = state.as_ref().filter(|v| v.card.is_none()) {
                        let info = &mut *(l.0 as *mut MINMAXINFO);
                        info.ptMinTrackSize = POINT { x: v.footer.surface.bounds.w + (36. * v.footer.scale) as i32, y: (215. * v.footer.scale) as i32 };
                    }
                });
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

fn present(image: Arc<Pixels>, at: POINT, style: Style) -> Result<()> {
    unsafe {
        let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(monitor, &mut info).ok()?;
        let work = info.rcWork;
        let (mut x, mut y) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        let scale = (x as f32 / 96. * style.size).min((work.right - work.left) as f32 / 400.).min((work.bottom - work.top) as f32 / 310.);
        let px = |v: i32| (v as f32 * scale).round() as i32;
        let instance = GetModuleHandleW(None)?.into();
        for (name, cursor) in [(CARD, IDC_HAND), (VIEWER, IDC_ARROW)] {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hCursor: LoadCursorW(None, cursor)?, hInstance: instance, lpszClassName: name, ..Default::default() });
        }
        let (card, close) = thumbnail(&image, scale, style.pal)?;
        let r = card.bounds;
        VIEW.set(Some(View { image: image.clone(), card: Some(card), pal: style.pal, footer: Footer::new(scale)?, zoom: 1., offset: POINT::default() }));
        let popup = window::Window(CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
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
        crate::win::region(util::id(popup.0), &[(0, 0, r.w, r.h, px(21))]);
        let mut reveal = Animated::new(0.);
        reveal.go(Instant::now(), 1., style.motion.panel());
        let animate = |value: f32| -> Result<()> {
            SetLayeredWindowAttributes(popup.0, COLORREF(0), (255. * value.clamp(0., 1.)) as u8, LWA_ALPHA)?;
            SetWindowPos(popup.0, None, work.right - r.w - px(18), work.bottom - r.h - px(68) + ((1. - value) * px(24) as f32).round() as i32, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER)
        };
        animate(reveal.value(Instant::now()))?;
        if !style.motion.reduced && SetTimer(Some(popup.0), 2, 16, None) == 0 {
            return Err(Error::from_thread());
        }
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
                WM_TIMER if msg.wParam.0 == 2 => {
                    let now = Instant::now();
                    animate(reveal.value(now))?;
                    if reveal.settled(now) {
                        if reveal.target() == 0. {
                            return Ok(());
                        }
                        let _ = KillTimer(Some(popup.0), 2);
                    }
                }
                WM_TIMER if msg.wParam.0 == 1 && !style.motion.reduced => {
                    let _ = KillTimer(Some(popup.0), 1);
                    reveal.go(Instant::now(), 0., style.motion.retreat());
                    if SetTimer(Some(popup.0), 2, 16, None) == 0 {
                        return Err(Error::from_thread());
                    }
                }
                WM_TIMER | WM_RBUTTONUP => return Ok(()),
                WM_LBUTTONUP if close.contains(point(msg.lParam)) => return Ok(()),
                WM_LBUTTONUP => break,
                _ => {
                    DispatchMessageW(&msg);
                }
            }
        }
        drop(popup);
        VIEW.with_borrow_mut(|v| {
            let view = v.as_mut().unwrap();
            view.card = None;
            view.footer.draw(view.pal, view.zoom, None);
        });
        let width = work.right - work.left;
        let height = work.bottom - work.top;
        let w = (image.w as i32 + px(32)).max(px(560)).min(width * 9 / 10);
        let h = (image.h as i32 + px(110)).max(px(360)).min(height * 9 / 10);
        let title = HSTRING::from(format!("{}  ·  {} × {} px  ·  Drift", tr("Screenshot"), image.w, image.h));
        let viewer =
            window::Window(CreateWindowExW(WS_EX_APPWINDOW, VIEWER, &title, WS_OVERLAPPEDWINDOW, work.left + (width - w) / 2, work.top + (height - h) / 2, w, h, None, None, Some(instance), None)?);
        use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
        let dark = i32::from(style.pal.dark);
        let _ = DwmSetWindowAttribute(viewer.0, DWMWA_USE_IMMERSIVE_DARK_MODE, (&dark as *const i32).cast(), size_of::<i32>() as u32);
        let _ = ShowWindow(viewer.0, SW_SHOW);
        crate::win::focus(util::id(viewer.0));
        let mut drag = None;
        let mut hover = None;
        let hand = LoadCursorW(None, IDC_HAND)?;
        let arrow = LoadCursorW(None, IDC_ARROW)?;
        let pan = LoadCursorW(None, IDC_SIZEALL)?;
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let mut client = RECT::default();
            GetClientRect(viewer.0, &mut client)?;
            let p = point(msg.lParam);
            let hit = VIEW.with_borrow(|v| v.as_ref().unwrap().footer.hit(client, p));
            if msg.message == WM_MOUSEMOVE && drag.is_none() {
                let footer = VIEW.with_borrow(|v| v.as_ref().unwrap().footer.position(client));
                SetCursor(Some(if hit.is_some() {
                    hand
                } else if p.y < footer.y {
                    pan
                } else {
                    arrow
                }));
                if hit != hover {
                    hover = hit;
                    VIEW.with_borrow(|v| {
                        let view = v.as_ref().unwrap();
                        view.footer.draw(view.pal, view.zoom, hover);
                    });
                    let _ = InvalidateRect(Some(viewer.0), Some(&footer.rect()), false);
                }
            }
            match msg.message {
                WM_KEYDOWN if msg.wParam.0 == VK_ESCAPE.0 as usize => break,
                WM_KEYDOWN if msg.wParam.0 == VK_S.0 as usize && crate::win::held(VK_CONTROL) => {
                    window::save_as(&image)?;
                }
                WM_LBUTTONDOWN if hit == Some(Control::Save) => window::save_as(&image)?,
                WM_LBUTTONDOWN | WM_MOUSEWHEEL | WM_RBUTTONUP if msg.message != WM_LBUTTONDOWN || hit.is_some() => {
                    let control = match msg.message {
                        WM_MOUSEWHEEL if (msg.wParam.0 >> 16) as i16 > 0 => Control::In,
                        WM_MOUSEWHEEL => Control::Out,
                        WM_RBUTTONUP => Control::Reset,
                        _ => hit.unwrap(),
                    };
                    VIEW.with_borrow_mut(|v| {
                        let view = v.as_mut().unwrap();
                        view.zoom = match control {
                            Control::In => (view.zoom * 1.25).min(32.),
                            Control::Out => (view.zoom * 0.8).max(1.),
                            _ => 1.,
                        };
                        view.footer.draw(view.pal, view.zoom, hover);
                        if view.zoom == 1. {
                            view.offset = POINT::default();
                        }
                    });
                    let _ = InvalidateRect(Some(viewer.0), None, false);
                }
                WM_LBUTTONDOWN => {
                    if VIEW.with_borrow(|v| p.y >= v.as_ref().unwrap().footer.position(client).y) {
                        continue;
                    }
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
                WM_LBUTTONUP if drag.is_some() => {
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
    let mut footer = Footer::new(1.).unwrap();
    footer.draw(tests::style().pal, 1., None);
    let client = area(0, 0, 600, 440).rect();
    assert!(matches!(footer.hit(client, POINT { x: 380, y: 410 }), Some(Control::Save)));
    assert!(matches!(footer.hit(client, POINT { x: 220, y: 411 }), Some(Control::Reset)));
    assert!(footer.hit(client, POINT { x: 220, y: 300 }).is_none());
    let (mut card, close) = thumbnail(&p, 1., tests::style().pal).unwrap();
    assert!(card.bounds.contains(POINT { x: close.x, y: close.y }));
    assert_eq!(card.crop(area(160, 65, 1, 1)).bgra, [0x9f, 0xdb, 0x24, 255]);
    if let Some(path) = std::env::var_os("DRIFT_TEST_CARD_PNG") {
        unsafe {
            windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED).ok().unwrap();
        }
        let path = std::path::Path::new(&path);
        smooth_platform::image::save_png(path, &card.crop(card.bounds)).unwrap();
        smooth_platform::image::save_png(&path.with_extension("footer.png"), &footer.surface.crop(footer.surface.bounds)).unwrap();
    }
}
