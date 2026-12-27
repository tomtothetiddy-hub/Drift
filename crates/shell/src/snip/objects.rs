//! Snapshots share immutable geometry. Moving an annotation changes one object,
//! preserving its stack position and reapplying effects to their new source.
use super::*;

pub(super) struct Moving {
    pub index: usize,
    pub anchor: POINT,
    pub mark: Mark,
}

type Scene = Vec<Rc<Mark>>;
#[derive(Default)]
pub(super) struct History {
    pub marks: Scene,
    pub undo: VecDeque<Scene>,
    pub redo: Vec<Scene>,
}
impl History {
    pub fn record(&mut self) {
        self.redo.clear();
        if self.undo.len() >= 120 {
            self.undo.pop_front();
        }
        self.undo.push_back(self.marks.clone());
    }
    pub fn add(&mut self, image: &mut Canvas, mark: Mark) {
        if !mark.bounds(image.bounds).valid() || mark.tool == Text && mark.text.is_empty() {
            return;
        }
        self.record();
        image.draw(&mark);
        self.marks.push(Rc::new(mark));
    }
    pub fn next_step(&self) -> usize {
        self.marks.iter().filter(|m| m.tool == Number).filter_map(|m| m.text.parse::<usize>().ok()).max().unwrap_or(0) + 1
    }
    pub fn swap(&mut self, forward: bool) -> bool {
        if forward {
            let Some(scene) = self.redo.pop() else { return false };
            self.undo.push_back(std::mem::replace(&mut self.marks, scene));
        } else {
            let Some(scene) = self.undo.pop_back() else { return false };
            self.redo.push(std::mem::replace(&mut self.marks, scene));
        }
        true
    }
    pub fn paint(&self, frozen: &Canvas, canvas: &mut Canvas, moving: Option<&Moving>) {
        frozen.paint_to(canvas.dc, frozen.bounds);
        for (index, mark) in self.marks.iter().enumerate() {
            canvas.draw(moving.filter(|d| d.index == index).map_or(mark.as_ref(), |d| &d.mark));
        }
    }
}

impl Editor {
    pub(super) fn rebuild(&mut self) {
        self.history.paint(&self.frozen, &mut self.image, None);
        self.invalidate(self.image.bounds);
    }
    pub(super) fn object_at(&self, p: POINT) -> Option<usize> {
        self.history.marks.iter().rposition(|m| m.contains(&self.image, p))
    }
}
impl Mark {
    pub(super) fn extent(&self, canvas: &Canvas) -> Area {
        let p = self.first();
        let r = match self.tool {
            Text => area(p.x, p.y, canvas.text_width(&self.text, self.text_size()) + 3, self.text_size() * 2),
            Arrow => between(p, self.last()).pad(self.width + 2),
            _ => self.bounds(canvas.bounds),
        };
        r.clip(canvas.bounds)
    }
    fn contains(&self, canvas: &Canvas, p: POINT) -> bool {
        if !self.extent(canvas).pad(4).contains(p) {
            return false;
        }
        match self.tool {
            Arrow | Pen if self.points.len() > 1 => self.points.windows(2).any(|pair| {
                let a = pair[0];
                let b = pair[1];
                let (x, y) = ((p.x - a.x) as f32, (p.y - a.y) as f32);
                let (dx, dy) = ((b.x - a.x) as f32, (b.y - a.y) as f32);
                let t = ((x * dx + y * dy) / (dx * dx + dy * dy).max(1.)).clamp(0., 1.);
                (x - dx * t).hypot(y - dy * t) <= self.width as f32 / 2. + 6.
            }),
            Oval => {
                let r = between(self.first(), self.last()).pad(self.width + 4);
                let x = (p.x - r.x) as f32 / r.w as f32 - 0.5;
                let y = (p.y - r.y) as f32 / r.h as f32 - 0.5;
                x * x + y * y <= 0.25
            }
            _ => true,
        }
    }
}
