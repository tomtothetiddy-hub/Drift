//! The original desktop is immutable. Editable annotations are vector objects in
//! paint order. The flattened cache excludes handles, the toolbar and previews.
mod canvas;
mod ink;
mod objects;
mod preview;
mod sound;
use objects::{History, Moving};
mod toolbar;
mod window;

use crate::ui::g;
use canvas::Canvas;
use smooth_core::{
    color::{Color, Palette},
    i18n::tr,
};
use smooth_motion::{Animated, Motion};
use std::time::Instant;

use std::collections::VecDeque;
use std::rc::Rc;
use toolbar::Toolbar;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub use window::start;

#[derive(Clone, Copy)]
pub struct Style {
    pub pal: Palette,
    pub motion: Motion,
    pub solid: bool,
    pub size: f32,
}

fn hex(c: Color) -> u32 {
    let byte = |v: f32| (v * 255.).round() as u32;
    byte(c.r) << 16 | byte(c.g) << 8 | byte(c.b)
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Area {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
fn area(x: i32, y: i32, w: i32, h: i32) -> Area {
    Area { x, y, w, h }
}
fn between(a: POINT, b: POINT) -> Area {
    area(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs())
}
impl Area {
    fn rect(self) -> RECT {
        RECT { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
    fn valid(self) -> bool {
        self.w > 0 && self.h > 0
    }
    fn contains(self, p: POINT) -> bool {
        p.x >= self.x && p.y >= self.y && p.x < self.x + self.w && p.y < self.y + self.h
    }
    fn pad(self, n: i32) -> Area {
        area(self.x - n, self.y - n, self.w + 2 * n, self.h + 2 * n)
    }
    fn offset(self, x: i32, y: i32) -> Area {
        area(self.x + x, self.y + y, self.w, self.h)
    }
    fn clip(self, r: Area) -> Area {
        let (x, y) = (self.x.max(r.x), self.y.max(r.y));
        area(x, y, (self.rect().right.min(r.rect().right) - x).max(0), (self.rect().bottom.min(r.rect().bottom) - y).max(0))
    }
    fn union(self, r: Area) -> Area {
        if !self.valid() {
            return r;
        }
        if !r.valid() {
            return self;
        }
        let (x, y) = (self.x.min(r.x), self.y.min(r.y));
        area(x, y, self.rect().right.max(r.rect().right) - x, self.rect().bottom.max(r.rect().bottom) - y)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tool {
    Select,
    Move,
    Pen,
    Arrow,
    Box,
    Oval,
    Text,
    Number,
    Highlight,
    Blur,
    Pixelate,
    Block,
}
use Tool::*;
const TOOLS: [(Tool, &str, u8); 12] = [
    (Select, "Select", b'S'),
    (Move, "Move", b'V'),
    (Pen, "Pen", b'P'),
    (Arrow, "Arrow", b'A'),
    (Box, "Box", b'R'),
    (Oval, "Oval", b'O'),
    (Text, "Text", b'T'),
    (Number, "Step", b'N'),
    (Highlight, "Highlight", b'H'),
    (Blur, "Blur", b'B'),
    (Pixelate, "Pixelate", b'M'),
    (Block, "Redact", b'X'),
];
const COLORS: [u32; 7] = [0xff4864, 0xff993d, 0xffdf55, 0x53eca8, 0x448aff, 0xffffff, 0x161923];

#[derive(Clone)]
struct Mark {
    tool: Tool,
    color: u32,
    width: i32,
    points: Vec<POINT>,
    text: String,
}
impl Mark {
    fn first(&self) -> POINT {
        self.points[0]
    }
    fn last(&self) -> POINT {
        *self.points.last().unwrap()
    }
    fn text_size(&self) -> i32 {
        14 + self.width * 3
    }
    fn bounds(&self, bounds: Area) -> Area {
        let p = self.first();
        let size = self.text_size();
        match self.tool {
            Text => area(p.x, p.y, bounds.w - p.x, size * 2 + 2),
            Number => area(p.x, p.y, 1, 1).pad(size + 3),
            Pen => self.points.iter().fold(Area::default(), |r, q| r.union(area(q.x, q.y, 1, 1))).pad(self.width + 1),
            Arrow => between(p, self.last()).pad(self.width * 6 + 12),
            Box | Oval => between(p, self.last()).pad(self.width + 2),
            _ => between(p, self.last()),
        }
        .clip(bounds)
    }
    fn update(&mut self, p: POINT) {
        if self.tool == Text || self.tool == Number || self.last() == p {
            return;
        }
        if self.tool != Pen {
            self.points.truncate(1);
        }
        self.points.push(p);
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Action {
    Tool(Tool),
    Color(usize),
    Width,
    Undo,
    Redo,
    Cancel,
    Save,
}
enum Outcome {
    Continue,
    Cancel,
    Copy(Area),
}
struct Editor {
    frozen: Canvas,
    moving: Option<Moving>,
    selected: Option<usize>,
    image: Canvas,
    frame: Canvas,
    bar: Toolbar,
    tool: Tool,
    color: usize,
    width: i32,
    save: bool,
    hidden: bool,
    hover: Option<Action>,
    draft: Option<Mark>,
    history: History,
    dirty: Area,
}
impl Editor {
    fn new(image: Canvas, monitor: Area, scale: f32, style: Style) -> Result<Self> {
        let dirty = image.bounds;
        let frame = Canvas::new(dirty.w, dirty.h)?;
        let mut frozen = Canvas::new(dirty.w, dirty.h)?;
        image.paint_to(frozen.dc, dirty);
        let bar = Toolbar::new(monitor, scale, style, &mut frozen);
        Ok(Self { frozen, moving: None, selected: None, image, frame, bar, tool: Select, color: 0, width: 4, save: false, hidden: false, hover: None, draft: None, history: History::default(), dirty })
    }
    fn dragging(&self) -> bool {
        self.moving.is_some() || self.draft.as_ref().is_some_and(|m| m.tool != Text)
    }
    fn typing(&self) -> bool {
        self.draft.as_ref().is_some_and(|m| m.tool == Text)
    }
    fn hit(&self, p: POINT) -> Option<Action> {
        if self.hidden || self.dragging() {
            None
        } else {
            self.bar.hit(p)
        }
    }
    fn invalidate(&mut self, r: Area) {
        self.dirty = self.dirty.union(r);
    }
    fn preview(&self) -> Area {
        let Some(m) = &self.draft else { return Area::default() };
        if m.tool == Select {
            between(m.first(), m.last()).pad(self.bar.px(90))
        } else {
            m.bounds(self.image.bounds)
        }
    }
    fn finish(&mut self, commit: bool) {
        self.invalidate(self.preview());
        if let Some(m) = self.draft.take() {
            if commit && m.tool != Select {
                self.history.add(&mut self.image, m);
            }
        }
        self.invalidate(self.bar.bounds);
    }
    fn action(&mut self, a: Action) -> Outcome {
        if a == Action::Cancel {
            return Outcome::Cancel;
        }
        self.finish(self.typing());
        if self.moving.take().is_some() || self.selected.take().is_some() {
            self.invalidate(self.image.bounds);
        }
        match a {
            Action::Tool(t) => {
                if t == Highlight && self.tool != Highlight {
                    self.color = 2;
                }
                self.tool = t;
            }
            Action::Color(i) => self.color = i,
            Action::Width => self.width = if self.width >= 10 { 2 } else { self.width + 2 },
            Action::Save => self.save = !self.save,
            Action::Undo | Action::Redo => {
                if self.history.swap(a == Action::Redo) {
                    self.rebuild();
                }
            }
            Action::Cancel => unreachable!(),
        }
        Outcome::Continue
    }
    #[cfg(test)]
    fn down(&mut self, p: POINT) -> Outcome {
        self.press(p, false)
    }
    fn press(&mut self, p: POINT, ctrl: bool) -> Outcome {
        if let Some(a) = self.hit(p) {
            return self.action(a);
        }
        if !self.hidden && self.bar.panel().contains(p) {
            return Outcome::Continue;
        }
        if self.typing() {
            self.finish(true);
        }
        if self.tool == Move || ctrl {
            self.selected = self.object_at(p);
            self.moving = self.selected.map(|index| Moving { index, anchor: p, mark: (*self.history.marks[index]).clone() });
            self.hover = None;
            self.invalidate(self.image.bounds);
            return Outcome::Continue;
        }
        if self.selected.take().is_some() {
            self.invalidate(self.image.bounds);
        }
        let text = if self.tool == Number { self.history.next_step().to_string() } else { String::new() };
        let color = COLORS[self.color];
        self.draft = Some(Mark { tool: self.tool, color, width: self.bar.px(self.width), points: vec![p], text });
        self.hover = None;
        self.invalidate(self.bar.bounds);
        self.invalidate(self.preview());
        Outcome::Continue
    }
    fn motion(&mut self, p: POINT) {
        if let Some(moving) = &mut self.moving {
            let original = &self.history.marks[moving.index];
            let bounds = original.extent(&self.image);
            let dx = (p.x - moving.anchor.x).clamp(-bounds.x, self.image.bounds.w - bounds.rect().right);
            let dy = (p.y - moving.anchor.y).clamp(-bounds.y, self.image.bounds.h - bounds.rect().bottom);
            for (q, start) in moving.mark.points.iter_mut().zip(&original.points) {
                *q = POINT { x: start.x + dx, y: start.y + dy };
            }
            self.invalidate(self.image.bounds);
        } else if self.dragging() {
            self.invalidate(self.preview());
            self.draft.as_mut().unwrap().update(p);
            self.invalidate(self.preview());
        } else {
            let hit = self.hit(p);
            if hit != self.hover {
                self.hover = hit;
                self.invalidate(self.bar.bounds);
            }
        }
    }
    fn up(&mut self, p: POINT) -> Outcome {
        if !self.dragging() {
            return Outcome::Continue;
        }
        self.motion(p);
        if let Some(moving) = self.moving.take() {
            if moving.mark.first() != self.history.marks[moving.index].first() {
                self.history.record();
                self.history.marks[moving.index] = Rc::new(moving.mark);
                self.rebuild();
            }
            return Outcome::Continue;
        }
        let m = self.draft.as_ref().unwrap();
        let r = between(m.first(), p).clip(self.image.bounds);
        let copy = m.tool == Select && r.valid();
        let keep = matches!(m.tool, Pen | Number) || (m.tool == Arrow && m.first() != p) || r.valid();
        self.finish(keep);
        if copy {
            Outcome::Copy(r)
        } else {
            Outcome::Continue
        }
    }
    fn key(&mut self, v: VIRTUAL_KEY, ctrl: bool, shift: bool) -> Outcome {
        if v == VK_ESCAPE {
            return Outcome::Cancel;
        }
        if self.typing() {
            if v == VK_RETURN {
                self.finish(true);
                self.tool = Select;
            }
            if v == VK_BACK {
                self.draft.as_mut().unwrap().text.pop();
                self.invalidate(self.preview());
            }
            return Outcome::Continue;
        }
        if self.dragging() {
            return Outcome::Continue;
        }
        if v == VK_DELETE {
            if let Some(i) = self.selected.take() {
                self.history.record();
                self.history.marks.remove(i);
                self.rebuild();
            }
            return Outcome::Continue;
        }
        if ctrl {
            match v {
                VK_Z if !shift => return self.action(Action::Undo),
                VK_Y | VK_Z => return self.action(Action::Redo),
                VK_S => return self.action(Action::Save),
                _ => {}
            }
        } else if v == VK_TAB {
            self.hidden = !self.hidden;
            self.hover = None;
            self.invalidate(self.bar.bounds);
        } else if v == VK_RETURN {
            return Outcome::Copy(self.image.bounds);
        } else if v == VK_SPACE {
            return self.action(Action::Tool(Select));
        } else if let Some((t, _, _)) = TOOLS.iter().find(|(_, _, k)| *k as u16 == v.0) {
            return self.action(Action::Tool(*t));
        } else if (VK_1.0..=VK_7.0).contains(&v.0) {
            return self.action(Action::Color((v.0 - VK_1.0) as usize));
        }
        Outcome::Continue
    }
    fn character(&mut self, ch: char) {
        if self.typing() && !ch.is_control() {
            let m = self.draft.as_mut().unwrap();
            if m.text.len() < 1024 {
                m.text.push(ch);
            }
            self.invalidate(self.preview());
        }
    }
    fn render(&mut self) -> Area {
        if !self.hidden && !self.dragging() && self.bar.bounds.clip(self.dirty).valid() {
            self.invalidate(self.bar.bounds);
        }
        let r = std::mem::take(&mut self.dirty).clip(self.image.bounds);
        if !r.valid() {
            return r;
        }
        if self.moving.is_some() {
            self.history.paint(&self.frozen, &mut self.frame, self.moving.as_ref());
        } else {
            self.image.paint_to(self.frame.dc, r);
            if let Some(index) = self.selected {
                let bounds = self.history.marks[index].extent(&self.image).pad(5);
                self.frame.outline(bounds, 3, hex(self.bar.style.pal.solid), false);
                self.frame.outline(bounds, 1, hex(self.bar.style.pal.accent), false);
            }
        }
        if let Some(m) = &mut self.draft {
            if m.tool == Select {
                self.bar.selection(&self.frame, between(m.first(), m.last()).clip(self.image.bounds));
            } else if m.tool == Text {
                m.text.push('|');
                self.frame.draw(m);
                m.text.pop();
            } else {
                self.frame.draw(m);
            }
        }
        if !self.hidden && !self.dragging() && self.bar.bounds.clip(r).valid() {
            self.toolbar();
        }
        r
    }
}

#[cfg(test)]
mod tests;
