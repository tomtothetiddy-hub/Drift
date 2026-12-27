//! Anti-aliased paths and type on the same device contexts as the native-pixel capture.
use super::*;
use std::ptr::null_mut;
use std::sync::OnceLock;
use windows::Win32::Graphics::GdiPlus as gp;

pub(super) fn init() -> Result<()> {
    // Keep GDI+ available for the lifetime of the shell, including simultaneous previews.
    static TOKEN: OnceLock<usize> = OnceLock::new();
    let token = TOKEN.get_or_init(|| unsafe {
        let input = gp::GdiplusStartupInput { GdiplusVersion: 1, SuppressExternalCodecs: true.into(), ..Default::default() };
        let mut token = 0;
        if gp::GdiplusStartup(&mut token, &input, null_mut()) == gp::Ok {
            token
        } else {
            0
        }
    });
    if *token == 0 {
        Err(Error::new(E_FAIL, "Could not initialize the screenshot renderer."))
    } else {
        Ok(())
    }
}

struct Graphics(*mut gp::GpGraphics);
impl Drop for Graphics {
    fn drop(&mut self) {
        unsafe {
            gp::GdipDeleteGraphics(self.0);
        }
    }
}
impl Graphics {
    fn from(dc: HDC) -> Self {
        unsafe {
            let mut g = null_mut();
            gp::GdipCreateFromHDC(dc, &mut g);
            gp::GdipSetPageUnit(g, gp::UnitPixel);
            gp::GdipSetSmoothingMode(g, gp::SmoothingModeAntiAlias8x8);
            gp::GdipSetTextRenderingHint(g, gp::TextRenderingHintAntiAliasGridFit);
            Self(g)
        }
    }
}
impl Canvas {
    pub fn round(&self, r: Area, radius: i32, c: Color) {
        if !r.valid() || c.a <= 0. {
            return;
        }
        let d = (radius * 2).min(r.w).min(r.h).max(1);
        unsafe {
            let g = Graphics::from(self.dc);
            let mut path = null_mut();
            gp::GdipCreatePath(gp::FillModeWinding, &mut path);
            let (x, y) = (r.rect().right - d, r.rect().bottom - d);
            for (left, top, angle) in [(r.x, r.y, 180.), (x, r.y, 270.), (x, y, 0.), (r.x, y, 90.)] {
                gp::GdipAddPathArcI(path, left, top, d, d, angle, 90.);
            }
            gp::GdipClosePathFigure(path);
            let mut brush = null_mut();
            gp::GdipCreateSolidFill(hex(c) | (((c.a * 255.).round() as u32) << 24), &mut brush);
            gp::GdipFillPath(g.0, brush.cast(), path);
            gp::GdipDeleteBrush(brush.cast());
            gp::GdipDeletePath(path);
        }
    }

    fn stroke(&self, color: u32, width: i32, paint: impl FnOnce(*mut gp::GpGraphics, *mut gp::GpPen)) {
        unsafe {
            let g = Graphics::from(self.dc);
            let mut pen = null_mut();
            gp::GdipCreatePen1(color | 0xff000000, width as f32, gp::UnitPixel, &mut pen);
            gp::GdipSetPenLineJoin(pen, gp::LineJoinRound);
            gp::GdipSetPenLineCap197819(pen, gp::LineCapRound, gp::LineCapRound, gp::DashCapFlat);
            paint(g.0, pen);
            gp::GdipDeletePen(pen);
        }
    }
    pub fn line(&self, points: &[POINT], width: i32, color: u32) {
        let path: Vec<_> = points.iter().map(|p| gp::Point { X: p.x, Y: p.y }).collect();
        self.stroke(color, width, |g, pen| unsafe {
            gp::GdipDrawLinesI(g, pen, path.as_ptr(), path.len() as i32);
        });
    }
    pub fn outline(&self, r: Area, width: i32, color: u32, oval: bool) {
        self.stroke(color, width, |g, pen| unsafe {
            if oval {
                gp::GdipDrawEllipseI(g, pen, r.x, r.y, r.w, r.h);
            } else {
                gp::GdipDrawRectangleI(g, pen, r.x, r.y, r.w, r.h);
            }
        });
    }
    pub fn dot(&self, r: Area, c: u32) {
        unsafe {
            let g = Graphics::from(self.dc);
            let mut brush = null_mut();
            gp::GdipCreateSolidFill(c | 0xff000000, &mut brush);
            gp::GdipFillEllipseI(g.0, brush.cast(), r.x, r.y, r.w, r.h);
            gp::GdipDeleteBrush(brush.cast());
        }
    }
    pub fn label(&self, r: Area, s: &str, px: i32, c: u32, center: bool) {
        self.text(r, s, px, Some(c), center, false);
    }
    pub fn icon(&self, r: Area, glyph: char, px: i32, c: Color) {
        self.text(r, &glyph.to_string(), px, Some(hex(c)), true, true);
    }
    pub fn text_width(&self, s: &str, px: i32) -> i32 {
        self.text(area(0, 0, 32768, px * 2), s, px, None, false, false)
    }
    fn text(&self, r: Area, s: &str, px: i32, color: Option<u32>, center: bool, icon: bool) -> i32 {
        unsafe {
            let g = Graphics::from(self.dc);
            let mut family = null_mut();
            let mut font = null_mut();
            let mut format = null_mut();
            let (name, fallback) = if icon { (w!("Segoe Fluent Icons"), w!("Segoe MDL2 Assets")) } else { (w!("Segoe UI Semibold"), w!("Segoe UI")) };
            if gp::GdipCreateFontFamilyFromName(name, null_mut(), &mut family) != gp::Ok {
                gp::GdipCreateFontFamilyFromName(fallback, null_mut(), &mut family);
            }
            gp::GdipCreateFont(family, px as f32, gp::FontStyleRegular.0, gp::UnitPixel, &mut font);
            gp::GdipCreateStringFormat(gp::StringFormatFlagsNoWrap.0, 0, &mut format);
            gp::GdipSetStringFormatLineAlign(format, gp::StringAlignmentCenter);
            if center {
                gp::GdipSetStringFormatAlign(format, gp::StringAlignmentCenter);
            }
            let rect = gp::RectF { X: r.x as f32, Y: r.y as f32, Width: r.w as f32, Height: r.h as f32 };
            let text = HSTRING::from(s);
            let mut bounds = gp::RectF::default();
            if let Some(c) = color {
                let mut brush = null_mut();
                gp::GdipCreateSolidFill(c | 0xff000000, &mut brush);
                gp::GdipDrawString(g.0, &text, text.len() as i32, font, &rect, format, brush.cast());
                gp::GdipDeleteBrush(brush.cast());
            } else {
                gp::GdipMeasureString(g.0, &text, text.len() as i32, font, &rect, format, &mut bounds, null_mut(), null_mut());
            }
            gp::GdipDeleteStringFormat(format);
            gp::GdipDeleteFont(font);
            gp::GdipDeleteFontFamily(family);
            bounds.Width.ceil() as i32
        }
    }
}
