use super::*;
use smooth_platform::{clipboard, image::Pixels, util};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::{Common::COMDLG_FILTERSPEC, FileSaveDialog, IFileSaveDialog, SIGDN_FILESYSPATH};

static OPEN: AtomicBool = AtomicBool::new(false);
struct Session;
impl Drop for Session {
    fn drop(&mut self) {
        OPEN.store(false, Ordering::Release);
    }
}
pub fn start(from_panel: bool, style: Style, sound_on: bool) {
    if OPEN.swap(true, Ordering::AcqRel) {
        return;
    }
    let session = Session;
    if let Err(e) = std::thread::Builder::new().name("screenshot".into()).spawn(move || {
        let _session = session;
        if from_panel {
            std::thread::sleep(std::time::Duration::from_millis(350));
        }
        if let Err(e) = capture(style, sound_on) {
            crate::install::failed(&e);
        }
    }) {
        crate::install::failed(&Error::new(E_FAIL, e.to_string()));
    }
}

const CLASS: PCWSTR = w!("DriftRegionCapture");
pub(super) struct Window(pub HWND);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.0, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.0);
        }
    }
}

// The message loop owns the editor. Synchronous window callbacks may only
// present its last completed frame or queue a cancellation.
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let src = HDC(GetWindowLongPtrW(h, GWLP_USERDATA) as _);
                if !src.is_invalid() {
                    let r = ps.rcPaint;
                    let _ = BitBlt(dc, r.left, r.top, r.right - r.left, r.bottom - r.top, Some(src), r.left, r.top, SRCCOPY);
                }
                let _ = EndPaint(h, &ps);
                return LRESULT(0);
            }
            WM_CLOSE | WM_DISPLAYCHANGE | WM_CANCELMODE => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            WM_ACTIVATE if w.0 & 0xffff == WA_INACTIVE as usize && GetWindowLongPtrW(h, GWLP_USERDATA) != 0 => PostQuitMessage(0),
            _ => {}
        }
        DefWindowProcW(h, msg, w, l)
    }
}

fn capture(style: Style, sound_on: bool) -> Result<()> {
    let (mut editor, window) = unsafe {
        let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        let image = Canvas::new(w, h)?;
        preview::dismiss();
        image.freeze(left, top)?;
        let (x, y) = util::cursor();
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(mon, &mut info).ok()?;
        let r = info.rcMonitor;
        let monitor = area(r.left - left, r.top - top, r.right - r.left, r.bottom - r.top);
        let (mut dpi, mut dy) = (96, 96);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy);
        let mut editor = Editor::new(image, monitor, dpi as f32 / 96., style)?;
        editor.render();
        let instance = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: instance, lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, CLASS, w!("Drift Capture"), WS_POPUP, left, top, w, h, None, None, Some(instance), None)?;
        let window = Window(hwnd);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, editor.frame.dc.0 as isize);
        SetWindowPos(hwnd, Some(HWND_TOPMOST), left, top, w, h, SWP_SHOWWINDOW)?;
        crate::win::focus(util::id(hwnd));
        let _ = UpdateWindow(hwnd);
        (editor, window)
    };
    let result = run(window.0, &mut editor)?;
    if let Some(r) = result {
        let pixels = clipboard::Clip::Image(editor.image.crop(r));
        smooth_platform::keys::note_snip();
        let copied = clipboard::write(util::id(window.0), &pixels);
        let save = editor.save;
        drop(window);
        drop(editor);
        if let clipboard::Clip::Image(p) = pixels {
            let image = std::sync::Arc::new(p);
            if copied {
                if sound_on {
                    sound::play();
                }
                preview::show(image.clone(), style);
            }
            if save {
                save_as(&image)?;
            }
        }
        if !copied {
            return Err(Error::new(E_FAIL, "Could not copy the screenshot. The clipboard is busy."));
        }
    }
    Ok(())
}

fn run(h: HWND, editor: &mut Editor) -> Result<Option<Area>> {
    unsafe {
        let mut msg = MSG::default();
        let cross = LoadCursorW(None, IDC_CROSS)?;
        let hand = LoadCursorW(None, IDC_HAND)?;
        let moving = LoadCursorW(None, IDC_SIZEALL)?;
        let mut high = None;
        let mut animating = false;
        let mut animate = |editor: &mut Editor| -> Result<()> {
            let active = editor.bar.tick(Instant::now(), editor.tool, editor.hover) && !editor.hidden && !editor.dragging();
            if active != animating {
                if active {
                    if SetTimer(Some(h), 1, 16, None) == 0 {
                        return Err(Error::from_thread());
                    }
                } else {
                    let _ = KillTimer(Some(h), 1);
                }
                animating = active;
            }
            Ok(())
        };
        animate(editor)?;
        SetCursor(Some(cross));
        loop {
            let ret = GetMessageW(&mut msg, None, 0, 0).0;
            if ret < 0 {
                return Err(Error::from_thread());
            }
            if ret == 0 {
                return Ok(None);
            }
            let raw = msg.lParam.0;
            let p = POINT { x: (raw as i16 as i32).clamp(0, editor.image.bounds.w), y: ((raw >> 16) as i16 as i32).clamp(0, editor.image.bounds.h) };
            let outcome = match msg.message {
                WM_TIMER if msg.wParam.0 == 1 => {
                    editor.invalidate(editor.bar.bounds);
                    Outcome::Continue
                }
                WM_LBUTTONDOWN => {
                    let result = editor.press(p, crate::win::held(VK_CONTROL));
                    if editor.dragging() {
                        SetCapture(h);
                    }
                    result
                }
                WM_MOUSEMOVE => {
                    editor.motion(p);
                    SetCursor(Some(if editor.hit(p).is_some() {
                        hand
                    } else if editor.moving.is_some() || (editor.tool == Move || crate::win::held(VK_CONTROL)) && editor.object_at(p).is_some() {
                        moving
                    } else {
                        cross
                    }));
                    Outcome::Continue
                }
                WM_LBUTTONUP => {
                    let result = editor.up(p);
                    if GetCapture() == h {
                        let _ = ReleaseCapture();
                    }
                    result
                }
                WM_RBUTTONDOWN => {
                    if GetCapture() == h {
                        let _ = ReleaseCapture();
                    }
                    editor.action(Action::Tool(Select))
                }
                WM_KEYDOWN => {
                    let v = VIRTUAL_KEY(msg.wParam.0 as u16);
                    if editor.typing() {
                        let _ = TranslateMessage(&msg);
                    }
                    editor.key(v, crate::win::held(VK_CONTROL), crate::win::held(VK_SHIFT))
                }
                WM_CHAR => {
                    let code = msg.wParam.0 as u16;
                    if (0xd800..=0xdbff).contains(&code) {
                        high = Some(code);
                    } else {
                        for ch in char::decode_utf16(high.take().into_iter().chain([code])).flatten() {
                            editor.character(ch);
                        }
                    }
                    Outcome::Continue
                }
                _ => {
                    DispatchMessageW(&msg);
                    Outcome::Continue
                }
            };
            match outcome {
                Outcome::Cancel => return Ok(None),
                Outcome::Copy(r) => return Ok(Some(r)),
                Outcome::Continue => {}
            }
            animate(editor)?;
            let r = editor.render();
            if r.valid() {
                let _ = InvalidateRect(Some(h), Some(&r.rect()), false);
                let _ = UpdateWindow(h);
            }
        }
    }
}

pub(super) fn save_as(p: &Pixels) -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = choose_path().and_then(|path| match path {
            Some(path) => smooth_platform::image::save_png(std::path::Path::new(&path), p),
            None => Ok(()),
        });
        CoUninitialize();
        result
    }
}
fn choose_path() -> Result<Option<String>> {
    unsafe {
        let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_ALL)?;
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("PNG image"), pszSpec: w!("*.png") }])?;
        dialog.SetDefaultExtension(w!("png"))?;
        dialog.SetFileName(w!("Screenshot.png"))?;
        if let Err(e) = dialog.Show(None) {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                return Ok(None);
            }
            return Err(e);
        }
        Ok(Some(util::take(dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?)))
    }
}
