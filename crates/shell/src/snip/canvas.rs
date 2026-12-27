//! A top-down, physical-pixel surface. GDI draws the marks; only effects and the
//! final crop need CPU access. Never read from the desktop after the first blit.
use super::*;
use smooth_platform::image::Pixels;

pub(super) struct Canvas {
    pub dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    pub bounds: Area,
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

fn rgb(c: u32) -> COLORREF {
    COLORREF(c.swap_bytes() >> 8)
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Result<Self> {
        ink::init()?;
        if w <= 0 || h <= 0 || (w as i64 * h as i64) > 128 * 1024 * 1024 {
            return Err(E_INVALIDARG.into());
        }
        unsafe {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, bitmap.into());
            if old.is_invalid() {
                let _ = DeleteDC(dc);
                let _ = DeleteObject(bitmap.into());
                return Err(E_OUTOFMEMORY.into());
            }
            SetBkMode(dc, TRANSPARENT);
            Ok(Self { dc, bitmap, old, bits: bits.cast(), bounds: area(0, 0, w, h) })
        }
    }

    pub fn freeze(&self, left: i32, top: i32) -> Result<()> {
        unsafe {
            let screen = GetDC(None);
            let result = BitBlt(self.dc, 0, 0, self.bounds.w, self.bounds.h, Some(screen), left, top, SRCCOPY | CAPTUREBLT);
            ReleaseDC(None, screen);
            result
        }
    }
    pub fn paint_to(&self, dc: HDC, r: Area) {
        unsafe {
            let _ = BitBlt(dc, r.x, r.y, r.w, r.h, Some(self.dc), r.x, r.y, SRCCOPY);
        }
    }

    // GDI may batch commands and leaves alpha undefined. Flush before borrowing and
    // supply opaque alpha to clipboard consumers, regardless of the source window.
    fn rows(&mut self, r: Area) -> impl Iterator<Item = &mut [u8]> {
        assert_eq!(r.clip(self.bounds), r);
        let stride = self.bounds.w as usize * 4;
        let buf = unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits.add(stride * r.y as usize), stride * r.h as usize)
        };
        buf.chunks_exact_mut(stride).map(move |row| &mut row[4 * r.x as usize..4 * (r.x + r.w) as usize])
    }
    pub fn crop(&mut self, r: Area) -> Pixels {
        let mut bgra = Vec::with_capacity((r.w * r.h * 4) as usize);
        for row in self.rows(r) {
            bgra.extend_from_slice(row);
        }
        for a in bgra.iter_mut().skip(3).step_by(4) {
            *a = 255;
        }
        Pixels { w: r.w as u32, h: r.h as u32, bgra }
    }
    pub fn panel(&self, r: Area, radius: i32, c: u32) {
        unsafe {
            let pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
            let brush = SelectObject(self.dc, GetStockObject(DC_BRUSH));
            SetDCBrushColor(self.dc, rgb(c));
            if radius == 0 {
                FillRect(self.dc, &r.rect(), HBRUSH(GetStockObject(DC_BRUSH).0));
            } else {
                let _ = RoundRect(self.dc, r.x, r.y, r.x + r.w, r.y + r.h, 2 * radius, 2 * radius);
            }
            SelectObject(self.dc, brush);
            SelectObject(self.dc, pen);
        }
    }
    pub fn arrow(&self, a: POINT, b: POINT, width: i32, color: u32) {
        let dx = (b.x - a.x) as f32;
        let dy = (b.y - a.y) as f32;
        let length = dx.hypot(dy).max(1.);
        let factor = (width as f32 * 4.5 + 7.).min(length * 0.7) / length;
        let wing = |sign: f32| POINT { x: b.x - ((dx + sign * dy * 0.53) * factor) as i32, y: b.y - ((dy - sign * dx * 0.53) * factor) as i32 };
        self.line(&[a, b, wing(-1.), b, wing(1.)], width, color);
    }

    fn effect(&mut self, r: Area, tool: Tool, color: u32, width: i32) {
        if tool == Tool::Highlight {
            let tint = color.to_le_bytes();
            for row in self.rows(r) {
                for p in row.as_chunks_mut::<4>().0 {
                    for i in 0..3 {
                        p[i] = ((p[i] as u16 * 3 + tint[i] as u16 * 2) / 5) as u8;
                    }
                }
            }
            return;
        }
        // Work at block resolution. Blur a smaller copy for a bounded cost on 4K monitors.
        let size = if tool == Tool::Blur { 4 } else { width * 2 + 6 } as u32;
        let original = self.crop(r);
        let mut small = original.shrink(original.w.div_ceil(size), original.h.div_ceil(size));
        if tool == Tool::Blur {
            small.blur((width / 2 + 2) as usize);
        }
        for (y, row) in self.rows(r).enumerate() {
            let line = (y * small.h as usize / r.h as usize) * small.w as usize;
            for (x, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let start = (line + x * small.w as usize / r.w as usize) * 4;
                p.copy_from_slice(&small.bgra[start..start + 4]);
            }
        }
    }
    pub fn draw(&mut self, m: &Mark) {
        let (a, b) = (m.first(), m.last());
        let r = between(a, b).clip(self.bounds);
        let (w, c) = (m.width, m.color);
        match m.tool {
            Tool::Pen if m.points.len() == 1 => self.dot(area(a.x - w / 2, a.y - w / 2, w, w), c),
            Tool::Pen => self.line(&m.points, w, c),
            Tool::Arrow => self.arrow(a, b, w, c),
            Tool::Box | Tool::Oval => self.outline(r, w, c, m.tool == Tool::Oval),
            Tool::Block => self.panel(r, 0, 0x000000),
            Tool::Highlight | Tool::Blur | Tool::Pixelate if r.valid() => self.effect(r, m.tool, c, w),
            Tool::Text => {
                let size = m.text_size();
                let label = area(a.x, a.y, self.bounds.w - a.x, size * 2);
                self.label(label.offset(1, 1), &m.text, size, 0x0b1018, false);
                self.label(label, &m.text, size, c, false);
            }
            Tool::Number => {
                let radius = m.text_size();
                let disc = area(a.x - radius, a.y - radius, 2 * radius, 2 * radius);
                self.dot(disc.pad(2), 0xffffff);
                self.dot(disc, c);
                let ink = if matches!(c, 0x161923 | 0xff4864 | 0x448aff) { 0xffffff } else { 0x111521 };
                self.label(disc, &m.text, radius, ink, true);
            }
            _ => {}
        }
    }
}
