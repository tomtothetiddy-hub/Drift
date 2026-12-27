use super::*;

pub(super) fn style() -> Style {
    Style { pal: Palette::new(true, smooth_core::color::rgb(0x7ba2f8), 0.62), motion: Motion { reduced: true, ..Default::default() }, solid: false, size: 1. }
}
fn editor() -> Editor {
    let image = Canvas::new(1040, 490).unwrap();
    let bounds = image.bounds;
    image.panel(bounds, 0, 0xe5e9ef);
    for x in (0..1040).step_by(12) {
        image.panel(area(x, 180, 6, 220), 0, 0x516887);
    }
    let mut e = Editor::new(image, bounds, 1., style()).unwrap();
    e.render();
    e
}
fn point(x: i32, y: i32) -> POINT {
    POINT { x, y }
}
fn drag(e: &mut Editor, t: Tool, a: POINT, b: POINT) -> Outcome {
    e.action(Action::Tool(t));
    e.down(a);
    e.motion(b);
    e.render();
    let result = e.up(b);
    e.render();
    result
}
#[test]
fn reverse_selection_excludes_toolbar_guides_and_cursor() {
    let mut e = editor();
    let r = area(100, 0, 800, 240);
    let source = e.image.crop(r);
    assert_ne!(e.frame.crop(r), source);
    let result = drag(&mut e, Select, point(900, 240), point(100, 0));
    assert!(matches!(result,Outcome::Copy(a) if a==r));
    assert_eq!(e.image.crop(r), source);
    assert!(matches!(drag(&mut e, Select, point(500, 300), point(500, 300)), Outcome::Continue));
    assert!(matches!(e.key(VK_ESCAPE, false, false), Outcome::Cancel));
}
#[test]
fn every_mark_undoes_and_redoes_exactly_at_the_screen_edge() {
    let mut e = editor();
    let r = e.image.bounds;
    let source = e.image.crop(r);
    for (tool, _, _) in TOOLS.into_iter().skip(2) {
        if tool == Text {
            e.action(Action::Tool(Text));
            e.down(point(12, 202));
            for c in "Hello, world!".chars() {
                e.character(c);
            }
            e.key(VK_RETURN, false, false);
        } else {
            drag(&mut e, tool, point(6, 202), point(192, 286));
        }
        let result = e.image.crop(r);
        assert_ne!(result, source, "{tool:?}");
        e.key(VK_Z, true, false);
        assert_eq!(e.image.crop(r), source, "undo {tool:?}");
        e.key(VK_Y, true, false);
        assert_eq!(e.image.crop(r), result, "redo {tool:?}");
        e.key(VK_Z, true, false);
    }
}
#[test]
fn redaction_is_exact_and_survives_cropping() {
    let mut e = editor();
    let r = area(20, 198, 90, 34);
    let next = area(110, 198, 1, 34);
    let neighbor = e.image.crop(next);
    drag(&mut e, Block, point(110, 232), point(20, 198));
    let result = drag(&mut e, Select, point(20, 198), point(110, 232));
    assert!(matches!(result,Outcome::Copy(a) if a==r));
    assert!(e.image.crop(r).bgra.as_chunks::<4>().0.iter().all(|q| *q == [0, 0, 0, 255]));
    assert_eq!(e.image.crop(next), neighbor);
}
#[test]
fn scaled_toolbar_stays_on_the_monitor_and_can_be_hidden() {
    let mut frozen = Canvas::new(3020, 840).unwrap();
    let bar = Toolbar::new(area(1920, 120, 1100, 720), 1.5, style(), &mut frozen);
    assert!(bar.bounds.x >= 1920 && bar.bounds.rect().right <= 3020);
    let mut e = editor();
    let p = point(e.bar.panel().x + 165, e.bar.panel().y + 38);
    assert_eq!(e.hit(p), Some(Action::Tool(Pen)));
    e.down(p);
    assert_eq!(e.tool, Pen);
    e.key(VK_TAB, false, false);
    assert_eq!(e.hit(p), None);
    e.render();
    assert_eq!(e.image.crop(e.bar.bounds), e.frame.crop(e.bar.bounds));
}
#[test]
fn animated_toolbar_tracks_its_hit_targets_and_settles() {
    let mut e = editor();
    let bounds = e.image.bounds;
    let original = e.image.crop(bounds);
    let mut theme = style();
    theme.motion = Motion::default();
    e.bar = Toolbar::new(bounds, 1., theme, &mut e.frozen);
    let start = Instant::now();
    let mut y = Vec::new();
    for ms in [0, 80, 180, 1200] {
        let now = start + std::time::Duration::from_millis(ms);
        let running = e.bar.tick(now, Pen, Some(Action::Tool(Pen)));
        let panel = e.bar.panel();
        assert_eq!(e.hit(point(panel.x + 165, panel.y + 38)), Some(Action::Tool(Pen)));
        y.push(panel.y);
        assert_eq!(running, ms < 1200);
        e.invalidate(e.bar.bounds);
        e.render();
    }
    assert!(y[0] < y[3]);
    e.key(VK_TAB, false, false);
    e.render();
    assert_eq!(e.frame.crop(bounds), original);
}

#[test]
fn preview_is_separate_from_the_crop() {
    let mut e = editor();
    let a = point(326, 220);
    let b = point(419, 256);
    e.key(VK_R, false, false);
    e.down(a);
    e.motion(b);
    e.render();
    let r = between(a, b).pad(12);
    assert_ne!(e.image.crop(r), e.frame.crop(r));
    e.up(b);
    assert_eq!(e.image.crop(r), e.frame.crop(r));
    if let Some(p) = std::env::var_os("DRIFT_TEST_EDITOR_PNG") {
        unsafe {
            windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED).ok().unwrap();
        }
        drag(&mut e, Arrow, point(514, 306), point(433, 253));
        drag(&mut e, Number, point(554, 324), point(554, 324));
        drag(&mut e, Pixelate, point(675, 213), point(811, 310));
        drag(&mut e, Highlight, point(100, 213), point(235, 310));
        e.key(VK_SPACE, false, false);
        e.render();
        let path = std::path::Path::new(&p);
        smooth_platform::image::save_png(path, &e.frame.crop(e.frame.bounds)).unwrap();
        let light = Style { pal: Palette::new(false, smooth_core::color::rgb(0x8056cc), 0.65), solid: true, ..style() };
        e.bar = Toolbar::new(e.image.bounds, 1.25, light, &mut e.frozen);
        e.action(Action::Tool(Pen));
        e.action(Action::Save);
        e.motion(point(e.bar.panel().x + 36, e.bar.panel().y + 50));
        e.bar.tick(Instant::now(), e.tool, e.hover);
        e.invalidate(e.image.bounds);
        e.render();
        smooth_platform::image::save_png(&path.with_extension("light.png"), &e.frame.crop(e.frame.bounds)).unwrap();
    }
}

#[test]
fn moving_and_deleting_preserve_stack_order_and_undo() {
    let mut e = editor();
    let bounds = e.image.bounds;
    let clean = e.image.crop(bounds);
    drag(&mut e, Block, point(55, 201), point(137, 260));
    let block = e.image.crop(bounds);
    drag(&mut e, Arrow, point(75, 224), point(132, 248));
    let layered = e.image.crop(bounds);
    e.key(VK_V, false, false);
    e.down(point(89, 230));
    e.motion(point(289, 230));
    e.render();
    assert_eq!(e.selected, Some(1));
    assert_eq!(e.image.crop(bounds), layered);
    e.up(point(289, 230));
    let moved = e.image.crop(bounds);
    assert_ne!(moved, layered);
    assert_eq!(e.history.marks[1].first(), point(275, 224));
    e.key(VK_DELETE, false, false);
    assert_eq!(e.image.crop(bounds), block);
    for image in [moved, layered, block, clean] {
        e.key(VK_Z, true, false);
        assert_eq!(e.image.crop(bounds), image);
    }
}

#[test]
fn ctrl_drag_recalculates_effects_on_the_new_background() {
    for tool in [Blur, Pixelate, Block, Highlight] {
        let mut e = editor();
        let bounds = e.image.bounds;
        drag(&mut e, tool, point(30, 203), point(150, 295));
        e.key(VK_S, false, false);
        e.press(point(80, 231), true);
        e.up(point(300, 231));
        let mut expected = editor();
        drag(&mut expected, tool, point(250, 203), point(370, 295));
        assert_eq!(e.image.crop(bounds), expected.image.crop(bounds), "{tool:?}");
        assert_eq!(e.tool, Select);
    }
}

#[test]
fn anti_aliasing_is_in_the_copied_pixels() {
    let mut e = editor();
    let r = area(300, 200, 250, 145);
    drag(&mut e, Block, point(300, 200), point(550, 345));
    drag(&mut e, Pen, point(307, 210), point(533, 330));
    let p = e.image.crop(r);
    let edges = p.bgra.as_chunks::<4>().0.iter().filter(|q| q[2] > 0 && q[2] < 255 && q[3] == 255).count();
    assert!(edges > 100, "{edges} blended edge pixels");
}
#[test]
fn text_can_be_picked_up_without_covering_the_entire_row() {
    let mut e = editor();
    e.key(VK_T, false, false);
    e.down(point(45, 235));
    e.character('A');
    e.key(VK_RETURN, false, false);
    assert_eq!(e.object_at(point(56, 254)), Some(0));
    assert_eq!(e.object_at(point(420, 254)), None);
    e.press(point(56, 254), true);
    e.up(point(156, 284));
    assert_eq!(e.history.marks[0].first(), point(145, 265));
}
