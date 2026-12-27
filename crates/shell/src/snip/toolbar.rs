use super::*;
use smooth_platform::image::Pixels;

const WIDTH: i32 = 764;
const HEIGHT: i32 = 114;
const MARGIN: i32 = 21;

pub(super) struct Toolbar {
    // Includes shadow, motion travel and the shortcut bubble. Only the panel consumes clicks.
    pub bounds: Area,
    pub style: Style,
    scale: f32,
    panel: Area,
    buttons: Vec<(Area, Action)>,
    glass: Option<Pixels>,
    enter: Animated,
    focus: Animated,
    active: Tool,
    tip: Animated,
    hover: Option<Action>,
    now: Instant,
}

impl Toolbar {
    pub fn new(monitor: Area, dpi: f32, style: Style, frozen: &mut Canvas) -> Self {
        let scale = (dpi * style.size).min((monitor.w - 8) as f32 / (WIDTH + 2 * MARGIN) as f32).max(0.1);
        let px = |x: i32| (x as f32 * scale).round() as i32;
        let panel = area(monitor.x + (monitor.w - px(WIDTH)) / 2, monitor.y + px(22), px(WIDTH), px(HEIGHT));
        let bounds = panel.pad(px(MARGIN)).union(panel.offset(0, px(44)));
        let glass = if style.solid {
            None
        } else {
            // Sample only the frozen desktop, once. Blur before tinting to keep the controls legible.
            let mut bg = frozen.crop(panel.clip(frozen.bounds)).shrink(96, 14);
            bg.blur(4);
            let tint = style.pal.tint.0;
            let mix = tint.a.max(if style.pal.dark { 0.85 } else { 0.86 });
            for pixel in bg.bgra.as_chunks_mut::<4>().0 {
                for (channel, v) in pixel.iter_mut().zip([tint.b, tint.g, tint.r]) {
                    *channel = (*channel as f32 * (1. - mix) + 255. * v * mix).round() as u8;
                }
            }
            Some(bg)
        };
        let at = |x, y, w, h| area(panel.x + px(x), panel.y + px(y), px(w), px(h));
        let mut buttons = Vec::new();
        for (i, (t, _, _)) in TOOLS.into_iter().enumerate() {
            buttons.push((at(12 + i as i32 * 62, 12, 58, 54), Action::Tool(t)));
        }
        for n in 0..COLORS.len() {
            buttons.push((at(12 + n as i32 * 33, 74, 33, 32), Action::Color(n)));
        }
        for (a, x, w) in [(Action::Width, 255, 86), (Action::Undo, 450, 40), (Action::Redo, 494, 40), (Action::Save, 552, 154), (Action::Cancel, 714, 38)] {
            buttons.push((at(x, 74, w, 32), a));
        }
        let now = Instant::now();
        let mut enter = Animated::new(0.);
        enter.go(now, 1., style.motion.panel());
        Self { bounds, style, scale, panel, buttons, glass, enter, focus: Animated::new(1.), active: Select, tip: Animated::new(0.), hover: None, now }
    }
    pub fn px(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }
    fn dy(&self) -> i32 {
        ((self.enter.value(self.now) - 1.) * self.px(12) as f32).round() as i32
    }
    pub fn panel(&self) -> Area {
        self.panel.offset(0, self.dy())
    }
    pub fn hit(&self, p: POINT) -> Option<Action> {
        let p = POINT { y: p.y - self.dy(), ..p };
        self.buttons.iter().find_map(|(r, a)| r.contains(p).then_some(*a))
    }
    pub fn tick(&mut self, now: Instant, tool: Tool, hover: Option<Action>) -> bool {
        self.now = now;
        if tool != self.active {
            self.active = tool;
            self.focus.set(0.);
            self.focus.go(now, 1., self.style.motion.follow());
        }
        if self.hover != hover {
            self.hover = hover;
            self.tip.set(0.);
            if hover.is_some() {
                self.tip.go(now + self.style.motion.popover(), 1., self.style.motion.follow());
            }
        }
        [&self.enter, &self.focus, &self.tip].iter().any(|a| !a.settled(now))
    }
    pub fn selection(&self, frame: &Canvas, r: Area) {
        if !r.valid() {
            return;
        }
        let c = self.style.pal;
        frame.outline(r, 3, hex(c.solid), false);
        frame.outline(r, 1, hex(c.accent), false);
        let d = self.px(4);
        for x in [r.x, r.rect().right - 1] {
            for y in [r.y, r.rect().bottom - 1] {
                let knob = area(x - d, y - d, 2 * d, 2 * d);
                frame.dot(knob.pad(1), hex(c.solid));
                frame.dot(knob, hex(c.accent));
            }
        }
        let w = self.px(140);
        let h = self.px(30);
        let x = (r.x + (r.w - w) / 2).clamp(0, (frame.bounds.w - w).max(0));
        let y = if r.y >= h + 10 { r.y - h - 8 } else { r.y + 8 };
        let label = area(x, y, w, h);
        frame.round(label, h / 2, c.solid);
        frame.label(label, &format!("{} × {} px", r.w, r.h), self.px(13), hex(c.text), true);
    }
    fn backdrop(&self, f: &Canvas) {
        let r = self.panel();
        let c = self.style.pal;
        let radius = self.px(23);
        for i in 1..=10 {
            let spread = self.px(i);
            f.round(r.offset(0, self.px(4)).pad(spread), radius + spread, Color::BLACK.alpha(0.045 - i as f32 * 0.004));
        }
        if let Some(bg) = &self.glass {
            let edge = smooth_core::color::rgb(u32::from_le_bytes([bg.bgra[0], bg.bgra[1], bg.bgra[2], 0]));
            f.round(r, radius, edge);
            let inner = r.pad(-1);
            preview::rounded_blit(f.dc, bg, inner, inner, radius - 1);
        } else {
            f.round(r, radius, c.solid);
        }
    }
}

fn glyph(t: Tool) -> char {
    match t {
        Move => '\u{E7C2}',
        Pen => g::EDIT,
        Arrow => '\u{E74A}',
        Text => g::TEXT,
        Highlight => '\u{E7E6}',
        Blur => '\u{E81E}',
        Select | Pixelate | Box | Oval | Block | Number => unreachable!(),
    }
}

impl Editor {
    pub(super) fn toolbar(&self) {
        let b = &self.bar;
        let f = &self.frame;
        let c = b.style.pal;
        let px = |v| b.px(v);
        let dim = c.solid.mix(c.text, 0.73);
        b.backdrop(f);
        for &(base, action) in &b.buttons {
            let r = base.offset(0, b.dy());
            let hover = self.hover == Some(action);
            let cx = r.x + r.w / 2;
            let cy = r.y + r.h / 2;
            let enabled = match action {
                Action::Undo => !self.history.undo.is_empty(),
                Action::Redo => !self.history.redo.is_empty(),
                _ => true,
            };
            let ink = if enabled { c.text } else { c.solid.mix(c.text, 0.38) };
            let fill = if hover && enabled { c.raised } else { c.card };
            match action {
                Action::Tool(t) => {
                    let selected = self.tool == t;
                    let ink = if selected { c.on_accent } else { c.text };
                    let inset = if selected { ((1. - b.focus.value(b.now)) * px(4) as f32).round() as i32 } else { 0 };
                    f.round(r.pad(-inset), px(13), if selected { c.accent } else { fill });
                    let icon = area(cx - px(8), r.y + px(9) + inset, px(16), px(16));
                    match t {
                        Select => {
                            let d = px(7);
                            for sx in [-1, 1] {
                                for sy in [-1, 1] {
                                    let x = cx + d * sx;
                                    let y = icon.y + icon.h / 2 + d * sy;
                                    f.line(&[POINT { x: x - sx * px(4), y }, POINT { x, y }, POINT { x, y: y - sy * px(4) }], px(2), hex(ink));
                                }
                            }
                        }
                        Pixelate => {
                            for x in 0..3 {
                                for y in 0..3 {
                                    f.round(area(icon.x + px(1 + 5 * x), icon.y + px(1 + 5 * y), px(4), px(4)), px(1), ink.alpha(if (x + y) % 2 == 0 { 1. } else { 0.48 }));
                                }
                            }
                        }
                        Box | Oval => f.outline(icon.pad(-px(1)), px(1).max(1), hex(ink), t == Oval),
                        Number => {
                            f.outline(icon, px(1).max(1), hex(ink), true);
                            f.label(icon.pad(px(2)), "1", px(11), hex(ink), true);
                        }
                        Block => f.round(icon.pad(-px(1)), px(3), ink),
                        _ => f.icon(icon.pad(px(6)), glyph(t), px(17), ink),
                    }
                    let (_, name, _) = TOOLS.iter().find(|(k, _, _)| *k == t).unwrap();
                    f.label(area(r.x, r.y + px(28), r.w, px(20)), tr(name), px(11), hex(if selected { ink } else { dim }), true);
                }
                Action::Color(n) => {
                    let d = px(if hover { 11 } else { 10 });
                    let dot = area(cx - d, cy - d, 2 * d, 2 * d);
                    if n == self.color {
                        f.outline(dot.pad(px(3)), px(2), hex(c.text), true);
                    }
                    f.dot(dot.pad(1), hex(c.solid.mix(c.text, 0.32)));
                    f.dot(dot, COLORS[n]);
                }
                Action::Width => {
                    f.round(r, px(12), fill);
                    let d = px(self.width);
                    f.round(area(r.x + px(12), cy - d / 2, px(21), d), d, ink);
                    f.label(area(r.x + px(35), r.y, r.w - px(38), r.h), &format!("{} px", d), px(12), hex(ink), true);
                }
                Action::Save => {
                    f.round(r, px(12), if self.save { c.accent } else { fill });
                    let ink = if self.save { c.on_accent } else { ink };
                    f.icon(area(r.x + px(7), r.y, px(28), r.h), if self.save { g::CHECK } else { '\u{E74E}' }, px(15), ink);
                    f.label(area(r.x + px(32), r.y, r.w - px(40), r.h), tr("Also save PNG"), px(13), hex(ink), true);
                }
                Action::Undo | Action::Redo | Action::Cancel => {
                    let icon = match action {
                        Action::Undo => '\u{E7A7}',
                        Action::Redo => '\u{E7A6}',
                        _ => g::CLOSE,
                    };
                    f.round(r, px(12), fill);
                    f.icon(r, icon, px(15), if hover && action == Action::Cancel { c.bad } else { ink });
                }
            }
            if hover && b.tip.value(b.now) > 0.05 {
                let text = match action {
                    Action::Tool(t) => {
                        let (_, name, key) = TOOLS.iter().find(|(k, _, _)| *k == t).unwrap();
                        let hint = match t {
                            Select => tr("Drag to copy"),
                            Move => tr("Drag a mark to move it"),
                            Blur | Pixelate => tr("Use Redact for private details"),
                            _ => tr(name),
                        };
                        format!("{}   {}", hint, *key as char)
                    }
                    Action::Color(n) => format!("{}   {}", tr("Ink colour"), n + 1),
                    Action::Width => tr("Line width").into(),
                    Action::Undo => format!("{}   Ctrl+Z", tr("Undo")),
                    Action::Redo => format!("{}   Ctrl+Y", tr("Redo")),
                    Action::Save => format!("{}   Ctrl+S", tr("Also save PNG")),
                    Action::Cancel => format!("{}   Esc", tr("Cancel")),
                };
                let w = (f.text_width(&text, px(12)) + px(26)).min(b.panel().w);
                let panel = b.panel();
                let x = (cx - w / 2).clamp(panel.x, panel.rect().right - w);
                let y = panel.rect().bottom + px(5) + (b.tip.value(b.now) * px(4) as f32) as i32;
                let bubble = area(x, y, w, px(30));
                f.round(bubble, px(12), c.solid);
                f.label(bubble, &text, px(12), hex(c.text), true);
            }
        }
    }
}
