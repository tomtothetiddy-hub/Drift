use super::*;

const BASE: u32 = 0x111419;
const INK: u32 = 0xf2f5fc;
const DIM: u32 = 0xa6b1c4;
const ACCENT: u32 = 0x7ce9cf;
const HOVER: u32 = 0x344052;
const DEPRESSED: u32 = 0x21262e;

pub(super) struct Toolbar {
    pub bounds: Area,
    scale: f32,
    buttons: Vec<(Area, Action)>,
}
impl Toolbar {
    pub fn new(monitor: Area, scale: f32) -> Self {
        let scale = scale.min((monitor.w - 16) as f32 / 800.).max(0.5);
        let px = |x: i32| (x as f32 * scale).round() as i32;
        let bounds = area(monitor.x + (monitor.w - px(800)) / 2, monitor.y + px(18), px(800), px(116));
        let mut bar = Self { bounds, scale, buttons: vec![] };
        let mut x = 12;
        for ((t, _, _), w) in TOOLS.into_iter().zip([68, 63, 51, 66, 50, 52, 50, 53, 84, 52, 75, 68]) {
            bar.buttons.push((bar.at(x, 9, w, 31), Action::Tool(t)));
            x += w + 4;
        }
        for n in 0..COLORS.len() {
            bar.buttons.push((bar.at(13 + n as i32 * 32, 47, 31, 31), Action::Color(n)));
        }
        for (a, x, w) in [(Action::Width, 253, 98), (Action::Undo, 370, 73), (Action::Redo, 449, 73), (Action::Save, 542, 136), (Action::Cancel, 684, 104)] {
            bar.buttons.push((bar.at(x, 47, w, 31), a));
        }
        bar
    }
    pub fn px(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }
    fn at(&self, x: i32, y: i32, w: i32, h: i32) -> Area {
        area(self.bounds.x + self.px(x), self.bounds.y + self.px(y), self.px(w), self.px(h))
    }
    pub fn hit(&self, p: POINT) -> Option<Action> {
        self.buttons.iter().find_map(|(r, a)| r.contains(p).then_some(*a))
    }
    pub fn selection(&self, frame: &Canvas, r: Area) {
        if !r.valid() {
            return;
        }
        frame.outline(r, 3, 0x0a1722, false);
        frame.outline(r, 1, ACCENT, false);
        let d = self.px(4);
        for x in [r.x, r.rect().right - 1] {
            for y in [r.y, r.rect().bottom - 1] {
                frame.panel(area(x - d, y - d, 2 * d, 2 * d), 0, ACCENT);
            }
        }
        let w = self.px(148);
        let h = self.px(30);
        let x = (r.x + (r.w - w) / 2).clamp(0, (frame.bounds.w - w).max(0));
        let y = if r.y >= h + 10 { r.y - h - 8 } else { r.y + 8 };
        let label = area(x, y, w, h);
        frame.panel(label, 0, BASE);
        frame.label(label, &format!("{} × {} px", r.w, r.h), self.px(14), INK, true);
    }
}
impl Editor {
    pub(super) fn toolbar(&self) {
        let b = &self.bar;
        let f = &self.frame;
        f.panel(b.bounds, 0, 0x424954);
        f.panel(b.bounds.pad(-1), 0, BASE);
        let width = format!("Size   {} px", b.px(self.width));
        for &(r, action) in &b.buttons {
            let hover = self.hover == Some(action);
            let (label, selected, enabled) = match action {
                Action::Tool(t) => (TOOLS.iter().find(|(k, _, _)| *k == t).unwrap().1, self.tool == t, true),
                Action::Color(n) => {
                    let d = b.px(9);
                    let tile = area(r.x + r.w / 2 - d, r.y + r.h / 2 - d, 2 * d, 2 * d);
                    if n == self.color || hover {
                        f.panel(tile.pad(b.px(4)), 0, if n == self.color { INK } else { DIM });
                        f.panel(tile.pad(b.px(2)), 0, BASE);
                    }
                    f.panel(tile.pad(1), 0, 0x464e58);
                    f.panel(tile, 0, COLORS[n]);
                    continue;
                }
                Action::Width => (width.as_str(), false, true),
                Action::Undo => ("Undo", false, !self.history.undo.is_empty()),
                Action::Redo => ("Redo", false, !self.history.redo.is_empty()),
                Action::Save => ("Also save PNG", self.save, true),
                Action::Cancel => ("Cancel", false, true),
            };
            let bg = if selected {
                ACCENT
            } else if hover && enabled {
                HOVER
            } else if matches!(action, Action::Tool(_)) {
                BASE
            } else {
                DEPRESSED
            };
            if bg != BASE {
                f.panel(r, 0, bg);
            }
            let ink = if selected {
                BASE
            } else if !enabled {
                0x778297
            } else if action == Action::Cancel {
                0xffadb7
            } else {
                INK
            };
            f.label(r, label, b.px(14), ink, true);
        }
        f.panel(b.at(0, 85, 800, 1), 0, 0x303846);
        f.label(b.at(16, 86, 62, 29), "DRIFT", b.px(12), ACCENT, false);
        let hint = match self.hover {
            Some(Action::Tool(t)) => {
                let (_, name, key) = TOOLS.iter().find(|(k, _, _)| *k == t).unwrap();
                format!("{name}   [{}]     {}", *key as char, tip(t))
            }
            Some(Action::Color(n)) => format!("Ink color   [{}]     Choose a color for the next mark.", n + 1),
            Some(Action::Width) => "Click to change line width, text size and effect strength.".into(),
            Some(Action::Undo) => "Undo the last mark    Ctrl+Z".into(),
            Some(Action::Redo) => "Restore the last undone mark    Ctrl+Y".into(),
            Some(Action::Save) => "Ctrl+S    Choose a PNG destination after copying. Nothing is saved automatically.".into(),
            Some(Action::Cancel) => "Esc    Discard this capture and leave the clipboard alone.".into(),
            None if self.typing() => "Type a label. Press Enter to finish, then drag a region to copy.".into(),
            None if self.tool == Move => "Drag a mark   ·   Delete  Remove   ·   Ctrl+drag  Move from any tool   ·   S  Select".into(),
            None if self.tool == Select => "Drag to copy   ·   V  Move   ·   Enter  All screens   ·   Tab  Hide tools   ·   Esc  Cancel".into(),
            None => format!("{}    ·    Right-click to select    ·    Tab  Hide tools", tip(self.tool)),
        };
        f.label(b.at(78, 86, 705, 29), &hint, b.px(13), DIM, false);
    }
}
fn tip(t: Tool) -> &'static str {
    match t {
        Select => "Drag a box and release to copy it.",
        Move => "Drag a mark to move it. Delete removes it.",
        Pen => "Draw freehand.",
        Arrow => "Drag from the tail to the tip.",
        Box => "Drag a rectangle.",
        Oval => "Drag an ellipse.",
        Text => "Click where the label should start.",
        Number => "Click to add numbered steps.",
        Highlight => "Drag over a region to tint it.",
        Blur => "Blur a region. Use Redact for secrets.",
        Pixelate => "Mosaic a region. Use Redact for secrets.",
        Block => "Cover a region with solid black.",
    }
}
