//! The skin editor: paint on the flat skin or straight onto the player.
use super::*;
use crate::{math::*, tex::Image, world::FACES};

/// The name the picture being painted goes by in the drawing code.
pub const CANVAS: &str = "canvas";

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Brush,
    Eraser,
    Fill,
    Pick,
}
/// A pixel of the skin, by where it sits on the body.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Spot {
    limb: usize,
    face: usize,
    /// Column and row inside the face, from its top left.
    x: u8,
    y: u8,
}
pub struct Editor {
    pub image: Image,
    pub slim: bool,
    name: Field,
    /// The player's own file this began as, if it did.
    from: Option<PathBuf>,
    tool: Tool,
    outer: bool,
    hide: bool,
    mirror: bool,
    hsv: [f32; 3],
    hex: Field,
    used: Vec<[u8; 3]>,
    undo: Vec<(Vec<u8>, bool)>,
    redo: Vec<(Vec<u8>, bool)>,
    stroke: bool,
    last: Option<[i32; 2]>,
    dirty: bool,
    pub changed: bool,
    leaving: bool,
    held: u8, // 1 the colour square, 2 the hue bar
}
fn rgb([h, s, v]: [f32; 3]) -> [u8; 3] {
    let f = |n: f32| {
        let k = (n + h * 6.0) % 6.0;
        ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8
    };
    [f(5.0), f(3.0), f(1.0)]
}
fn hsv(c: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = c.map(|c| c as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d == 0.0 { 0.0 } else if max == r { ((g - b) / d).rem_euclid(6.0) } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    [h / 6.0, if max == 0.0 { 0.0 } else { d / max }, max]
}
/// Size of the limb, and where one of its faces lies in the picture.
fn area(limb: usize, face: usize, slim: bool, outer: bool) -> ([i32; 3], [i32; 4]) {
    let (mut w, h, d, u, v, ou, ov) = [(8, 8, 8, 0, 0, 32, 0), (8, 12, 4, 16, 16, 16, 32), (4, 12, 4, 40, 16, 40, 32), (4, 12, 4, 32, 48, 48, 48), (4, 12, 4, 0, 16, 0, 32), (4, 12, 4, 16, 48, 0, 48)][limb];
    if slim && (limb == 2 || limb == 3) {
        w = 3;
    }
    let (u, v) = if outer { (ou, ov) } else { (u, v) };
    let a = [[u + d, v, w, d], [u + d + w, v, w, d], [u + d, v + d, w, h], [u + 2 * d + w, v + d, w, h], [u + d + w, v + d, d, h], [u, v + d, d, h]][face];
    ([w, h, d], a)
}
fn texel(s: Spot, slim: bool, outer: bool) -> [i32; 2] {
    let a = area(s.limb, s.face, slim, outer).1;
    [a[0] + s.x as i32, a[1] + s.y as i32]
}
fn spot([u, v]: [i32; 2], slim: bool) -> Option<(Spot, bool)> {
    for outer in [false, true] {
        for limb in 0..6 {
            for face in 0..6 {
                let a = area(limb, face, slim, outer).1;
                if u >= a[0] && v >= a[1] && u < a[0] + a[2] && v < a[1] + a[3] {
                    return Some((Spot { limb, face, x: (u - a[0]) as u8, y: (v - a[1]) as u8 }, outer));
                }
            }
        }
    }
    None
}
/// The same place on the other side of the body.
fn across(s: Spot, slim: bool) -> Spot {
    let w = area(s.limb, s.face, slim, false).1[2] as u8;
    Spot { limb: [0, 1, 3, 2, 5, 4][s.limb], face: [0, 1, 2, 3, 5, 4][s.face], x: w - 1 - s.x, y: s.y }
}
/// Which pixel of the player a line from the eye meets first.
fn strike(eye: V3, dir: V3, limbs: &[M4; 6], slim: bool, outer: bool) -> Option<Spot> {
    let mut best: Option<(f32, Spot)> = None;
    for (limb, m) in limbs.iter().enumerate() {
        let size = area(limb, 0, slim, outer).0;
        let grow = if !outer { 0.0 } else if limb == 0 { 0.5 } else { 0.25 };
        let half = size.map(|s| s as f32 / 2.0 + grow);
        let drop = [4.0, 0.0, -4.0, -4.0, -6.0, -6.0][limb];
        // Limbs are only turned, moved and evenly scaled, so the way back is the transpose over the scale squared.
        let m = &m.0;
        let k: f32 = (0..3).map(|c| m[0][c] * m[0][c]).sum();
        let back = |p: V3| [0, 1, 2].map(|r| (0..3).map(|c| p[c] * m[r][c]).sum::<f32>() / k);
        let mut o = back([0, 1, 2].map(|c| eye[c] - m[3][c]));
        o[1] -= drop;
        let d = back(dir);
        let (mut near, mut far, mut hit) = (f32::MIN, f32::MAX, (0, false));
        for a in 0..3 {
            if d[a].abs() < 1e-7 {
                if o[a].abs() > half[a] {
                    near = f32::MAX;
                }
                continue;
            }
            let (t0, t1) = ((-half[a] - o[a]) / d[a], (half[a] - o[a]) / d[a]);
            if t0.min(t1) > near {
                (near, hit) = (t0.min(t1), (a, d[a] < 0.0));
            }
            far = far.min(t0.max(t1));
        }
        if near > far || near < 0.0 || best.as_ref().is_some_and(|b| b.0 <= near) {
            continue;
        }
        let face = match hit { (1, true) => 0, (1, false) => 1, (2, true) => 2, (2, false) => 3, (0, true) => 4, _ => 5 };
        let c = [0, 1, 2].map(|a| (o[a] + d[a] * near) / half[a] / 2.0 + 0.5);
        let q = FACES[face].1.map(|p| p.map(|v| v as f32));
        let along = |to: [f32; 3]| (0..3).map(|a| (c[a] - q[0][a]) * (to[a] - q[0][a])).sum::<f32>();
        let a = area(limb, face, slim, outer).1;
        let x = (along(q[1]) * a[2] as f32).clamp(0.0, a[2] as f32 - 0.01) as u8;
        let y = ((1.0 - along(q[3])) * a[3] as f32).clamp(0.0, a[3] as f32 - 0.01) as u8;
        best = Some((near, Spot { limb, face, x, y }));
    }
    best.map(|b| b.1)
}
/// An empty skin still needs a body: plain cloth to paint over.
fn blank() -> Image {
    let mut i = Image { w: 64, h: 64, px: vec![0; 64 * 64 * 4] };
    for limb in 0..6 {
        let c = [[0xd9, 0xb3, 0x8c], [0x5c, 0x9e, 0x78], [0xd9, 0xb3, 0x8c], [0xd9, 0xb3, 0x8c], [0x46, 0x56, 0x78], [0x46, 0x56, 0x78]][limb];
        for face in 0..6 {
            let a = area(limb, face, false, false).1;
            for y in a[1]..a[1] + a[3] {
                for x in a[0]..a[0] + a[2] {
                    let k = ((y * 64 + x) * 4) as usize;
                    i.px[k..k + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                }
            }
        }
    }
    i
}
impl Editor {
    fn new(image: Image, slim: bool, name: &str, from: Option<PathBuf>) -> Editor {
        let mut n = Field::default();
        n.set(name);
        let mut e = Editor { image, slim, name: n, from, tool: Tool::Brush, outer: false, hide: false, mirror: false, hsv: [0.36, 0.42, 0.62], hex: Field::default(), used: vec![], undo: vec![], redo: vec![], stroke: false, last: None, dirty: true, changed: false, leaving: false, held: 0 };
        e.write_hex();
        e
    }
    fn write_hex(&mut self) {
        let [r, g, b] = rgb(self.hsv);
        self.hex.set(&format!("{r:02X}{g:02X}{b:02X}"));
    }
    fn get(&self, [u, v]: [i32; 2]) -> [u8; 4] {
        let k = ((v * 64 + u) * 4) as usize;
        self.image.px[k..k + 4].try_into().unwrap()
    }
    fn put(&mut self, [u, v]: [i32; 2], c: [u8; 4]) {
        let k = ((v * 64 + u) * 4) as usize;
        if self.image.px[k..k + 4] != c {
            self.image.px[k..k + 4].copy_from_slice(&c);
            (self.dirty, self.changed) = (true, true);
        }
    }
    fn keep(&mut self) {
        self.undo.push((self.image.px.clone(), self.slim));
        self.redo.clear();
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
    }
    fn step(&mut self, back: bool) {
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some((px, slim)) = from.pop() {
            to.push((std::mem::replace(&mut self.image.px, px), std::mem::replace(&mut self.slim, slim)));
            (self.dirty, self.changed) = (true, true);
        }
    }
    fn touch(&mut self, s: Spot, outer: bool) {
        let c = rgb(self.hsv);
        let ink = [c[0], c[1], c[2], 255];
        let both: Vec<Spot> = if self.mirror { vec![s, across(s, self.slim)] } else { vec![s] };
        for s in both {
            let at = texel(s, self.slim, outer);
            match self.tool {
                Tool::Brush => self.put(at, ink),
                // The skin itself has no holes: Minecraft would paint them black.
                Tool::Eraser if outer => self.put(at, [0; 4]),
                Tool::Eraser => {}
                Tool::Fill => {
                    let (a, was) = (area(s.limb, s.face, self.slim, outer).1, self.get(at));
                    let (mut next, mut seen) = (vec![at], vec![]);
                    while let Some(p) = next.pop() {
                        if p[0] < a[0] || p[1] < a[1] || p[0] >= a[0] + a[2] || p[1] >= a[1] + a[3] || seen.contains(&p) || self.get(p) != was {
                            continue;
                        }
                        seen.push(p);
                        next.extend([[p[0] + 1, p[1]], [p[0] - 1, p[1]], [p[0], p[1] + 1], [p[0], p[1] - 1]]);
                    }
                    seen.into_iter().for_each(|p| self.put(p, ink));
                }
                Tool::Pick => {
                    let c = self.get(at);
                    if c[3] > 0 {
                        self.hsv = hsv([c[0], c[1], c[2]]);
                        self.write_hex();
                    }
                }
            }
        }
        if matches!(self.tool, Tool::Brush | Tool::Fill) && self.used.first() != Some(&c) {
            self.used.retain(|u| *u != c);
            self.used.insert(0, c);
            self.used.truncate(8);
        }
    }
    /// The picture as shown: the outer layer can be put away to reach the skin beneath.
    fn shown(&self) -> Image {
        let mut i = self.image.clone();
        if self.hide && !self.outer {
            for limb in 0..6 {
                for face in 0..6 {
                    let a = area(limb, face, false, true).1;
                    for y in a[1]..a[1] + a[3] {
                        for x in a[0]..a[0] + a[2] {
                            i.px[((y * 64 + x) * 4 + 3) as usize] = 0;
                        }
                    }
                }
            }
        }
        i
    }
}

impl App {
    /// Starts painting on a copy of a skin, or on a blank one.
    pub(super) fn edit(&mut self, key: Option<&str>) {
        let s = key.and_then(|k| self.skins.iter().find(|s| s.key == k));
        let (image, slim, name, from) = match s {
            Some(s) => {
                let own = Path::new(&s.key).is_absolute();
                let Some(i) = tex::skin(&self.tex_dir, &s.key) else { return };
                (i, s.slim, if own { s.name.clone() } else { format!("My {}", s.name) }, own.then(|| PathBuf::from(&s.key)))
            }
            None => (blank(), false, "My skin".into(), None),
        };
        self.editor = Some(Editor::new(image, slim, &name, from));
        self.trying = Some(CANVAS.into());
    }
    fn stop_editing(&mut self) {
        self.editor = None;
        self.trying = None;
        self.scene.hold = false;
    }
    fn save_canvas(&mut self, g: &mut Gfx, u: &mut Ui) {
        let Some(e) = &self.editor else { return };
        let name = file_name(&e.name.text, "My skin");
        let dir = self.store.root.join("skins");
        // The same name as the file it came from means: a new state of that skin. The old one goes to the Recycle Bin.
        let same = e.from.clone().filter(|f| f.file_stem().is_some_and(|s| s.to_string_lossy() == name) && f.exists());
        let mut image = e.image.clone();
        mark_arms(&mut image, e.slim);
        let bytes = tex::encode(&image);
        let done = std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|_| {
            let to = match &same {
                Some(f) => {
                    win::recycle(f)?;
                    f.clone()
                }
                None => free_name(&dir, &name),
            };
            std::fs::write(&to, bytes).map_err(|e| e.to_string())?;
            Ok(to)
        });
        match done {
            Ok(to) => {
                let key = to.to_string_lossy().into_owned();
                g.forget(&key);
                u.forget_image(&key);
                self.stop_editing();
                self.add_skin(&to);
                self.trying = Some(key);
            }
            Err(e) => self.say(format!("The skin could not be saved: {e}")),
        }
    }
    pub(super) fn editor_panel(&mut self, u: &mut Ui, g: &mut Gfx, p: Rect) {
        let t = u.theme;
        let Some(mut e) = self.editor.take() else { return };
        self.scene.hold = true;
        let (mut save, mut quit) = (false, false);
        let live = u.live;
        let (x, iw) = (p.x + 24.0, p.w - 48.0);
        if e.leaving {
            u.block("Leave without saving this skin?", x, p.y + 28.0, iw - 60.0, 20.0, true, t.ink);
            let half = (iw - 8.0) / 2.0;
            if u.button("keep painting", r(x, p.y + 76.0, half, 46.0), Kind::Primary, None, "Keep painting", "", true) {
                e.leaving = false;
            }
            quit = u.button("throw away", r(x + half + 8.0, p.y + 76.0, half, 46.0), Kind::Danger, None, "Throw it away", "", true);
            u.live = false;
            u.alpha *= 0.3;
        }
        if !e.leaving {
            let sw = u.button_width("Save", false, false);
            u.field("skin name", r(x, p.y + 20.0, iw - sw - 58.0, 44.0), &mut e.name, "Name of the skin", None);
            save = u.button("save skin", r(x + iw - sw - 50.0, p.y + 20.0, sw, 44.0), Kind::Primary, None, "Save", "", true);
            if u.button("leave editor", r(x + iw - 42.0, p.y + 20.0, 42.0, 44.0), Kind::Ghost, Some("close"), "", "Leave the editor", true) {
                if e.changed { e.leaving = true } else { quit = true }
            }
        }
        let mut y = p.y + if e.leaving { 140.0 } else { 78.0 };
        let mut bx = x;
        for (tool, icon, tip) in [(Tool::Brush, "edit", "Brush"), (Tool::Eraser, "erase", "Eraser, for the outer layer"), (Tool::Fill, "fill", "Fill one side"), (Tool::Pick, "pick", "Take a colour from the skin")] {
            let b = r(bx, y, 42.0, 42.0);
            if e.tool == tool {
                u.fill(b, 13.0, t.hover);
                u.line(b, 13.0, t.leaf);
            }
            if u.button(tip, b, Kind::Ghost, Some(icon), "", tip, true) {
                e.tool = tool;
                if tool == Tool::Eraser {
                    e.outer = true;
                }
            }
            u.state(id(tip), e.tool == tool);
            bx += 46.0;
        }
        for (back, tip) in [(true, "Undo"), (false, "Redo")] {
            let some = if back { !e.undo.is_empty() } else { !e.redo.is_empty() };
            if u.button(tip, r(bx + 8.0, y, 42.0, 42.0), Kind::Ghost, Some(if back { "undo" } else { "redo" }), "", tip, some) {
                e.step(back);
            }
            bx += 46.0;
        }
        y += 52.0;
        let k = ((iw * 0.66 / 64.0).min((p.y + p.h - y - 124.0) / 64.0) * 2.0).floor() / 2.0;
        let c = r(x, y, 64.0 * k, 64.0 * k);
        u.fill(c, 6.0, t.sunk);
        // Where paint belongs, so empty space isn't mistaken for skin.
        for limb in 0..6 {
            for face in 0..6 {
                let a = area(limb, face, e.slim, e.outer).1.map(|v| v as f32 * k);
                u.fill(r(c.x + a[0], c.y + a[1], a[2], a[3]), 0.0, t.hover);
            }
        }
        if e.dirty {
            e.dirty = false;
            g.put_image(CANVAS, &e.shown());
            u.forget_image(CANVAS);
        }
        let shown = e.image.clone();
        u.picture(CANVAS, || Some(shown), r(0.0, 0.0, 64.0, 64.0), [c.x, c.y], [c.w, 0.0], [0.0, c.h], 0.0);

        // The colour: a square of strengths, a bar of hues.
        let cx = c.x + c.w + 14.0;
        let cw = x + iw - cx;
        let sq = r(cx, y, cw, (c.h - 122.0).clamp(70.0, 190.0));
        let hue = (e.hsv[0] * 90.0).round() / 90.0;
        let name = format!("shades {hue}");
        if !u.has_photo(&name) {
            let mut i = Image { w: 24, h: 24, px: vec![] };
            for v in 0..24 {
                for s in 0..24 {
                    let c = rgb([hue, s as f32 / 23.0, 1.0 - v as f32 / 23.0]);
                    i.px.extend([c[0], c[1], c[2], 255]);
                }
            }
            u.add_photo(&name, &i);
        }
        u.photo(&name, sq, 10.0, true);
        if !u.has_photo("hues") {
            let px = (0..96).flat_map(|h| { let c = rgb([h as f32 / 96.0, 0.85, 0.95]); [c[0], c[1], c[2], 255] }).collect::<Vec<u8>>();
            u.add_photo("hues", &Image { w: 96, h: 1, px });
        }
        let bar = r(cx, sq.y + sq.h + 10.0, cw, 22.0);
        u.photo("hues", bar, 8.0, true);
        if u.live && u.press.is_some() {
            e.held = if sq.has(u.mouse) { 1 } else if bar.has(u.mouse) { 2 } else { 0 };
        }
        if !u.down {
            e.held = 0;
        }
        if sq.has(u.mouse) || bar.has(u.mouse) {
            u.over = true;
            u.hand = true;
        }
        let unit = |v: f32, a: f32, n: f32| ((v - a) / n).clamp(0.0, 1.0);
        match e.held {
            1 => (e.hsv[1], e.hsv[2]) = (unit(u.mouse[0], sq.x, sq.w), 1.0 - unit(u.mouse[1], sq.y, sq.h)),
            2 => e.hsv[0] = unit(u.mouse[0], bar.x, bar.w).min(0.999),
            _ => {}
        }
        let knob = |u: &mut Ui, x: f32, y: f32, c: [u8; 3]| {
            u.fill(r(x - 9.0, y - 9.0, 18.0, 18.0), 9.0, hex(0xffffff));
            u.fill(r(x - 6.5, y - 6.5, 13.0, 13.0), 6.5, [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0]);
        };
        knob(u, sq.x + e.hsv[1] * sq.w, sq.y + (1.0 - e.hsv[2]) * sq.h, rgb(e.hsv));
        knob(u, bar.x + e.hsv[0] * bar.w, bar.y + 11.0, rgb([e.hsv[0], 0.85, 0.95]));
        if e.held > 0 {
            e.write_hex();
        } else {
            let was = e.hex.text.clone();
            u.field("hex", r(cx, bar.y + 32.0, cw, 40.0), &mut e.hex, "Colour code", None);
            let h = e.hex.text.trim().trim_start_matches('#');
            if e.hex.text != was && h.len() == 6 {
                if let Ok(n) = u32::from_str_radix(h, 16) {
                    e.hsv = hsv([(n >> 16) as u8, (n >> 8) as u8, n as u8]);
                }
            }
        }
        let each = ((cw - 21.0) / 8.0).min(26.0);
        for (n, c) in e.used.clone().into_iter().enumerate() {
            let b = r(cx + n as f32 * (each + 3.0), bar.y + 80.0, each, each);
            let k = id("used") ^ n as u64;
            let (_, _, chosen) = u.hit(k, b);
            u.named(k, &format!("Colour {:02X}{:02X}{:02X}", c[0], c[1], c[2]));
            u.fill(b, 7.0, [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0]);
            u.focus_ring(k, b, 7.0);
            if chosen {
                e.hsv = hsv(c);
                e.write_hex();
            }
        }

        let mut y = c.y + c.h + 12.0;
        let mut bx = x - 4.0;
        for (outer, n) in [(false, "Skin"), (true, "Outer layer")] {
            let bw = u.measure(n, 15.0, true) + 26.0;
            if self.choice(u, n, r(bx, y, bw, 38.0), e.outer == outer) {
                e.outer = outer;
                e.dirty = true;
                if !outer && e.tool == Tool::Eraser {
                    e.tool = Tool::Brush;
                }
            }
            bx += bw + 4.0;
        }
        bx += 12.0;
        for (slim, n) in [(false, "Wide arms"), (true, "Slim arms")] {
            let bw = u.measure(n, 15.0, true) + 26.0;
            if self.choice(u, n, r(bx, y, bw, 38.0), e.slim == slim) && e.slim != slim {
                e.keep();
                tex::arms(&mut e.image, slim);
                e.slim = slim;
                (e.dirty, e.changed) = (true, true);
            }
            bx += bw + 4.0;
        }
        y += 44.0;
        let half = iw / 2.0;
        if u.switch("mirror", r(x - 8.0, y, half, 42.0), "Mirror", "", e.mirror) {
            e.mirror ^= true;
        }
        if u.switch("hide outer", r(x + half + 8.0, y, half, 42.0), "Hide outer", "", e.hide) {
            e.hide ^= true;
            e.dirty = true;
        }

        // Paint: on the flat skin, or on the player standing in the grove.
        let flat = |m: [f32; 2]| [((m[0] - c.x) / k).floor() as i32, ((m[1] - c.y) / k).floor() as i32];
        let on_canvas = c.has(u.mouse);
        let aimed = if !u.live {
            None
        } else if on_canvas {
            u.over = true;
            let at = flat(u.mouse);
            spot(at, e.slim).map(|(s, o)| (s, o, Some(at)))
        } else if !u.over {
            let ray = self.scene.ray([u.mouse[0] / u.size[0] * 2.0 - 1.0, 1.0 - u.mouse[1] / u.size[1] * 2.0]);
            strike(self.scene.eye, ray, &self.scene.limbs, e.slim, e.outer).map(|s| (s, e.outer, None))
        } else {
            None
        };
        if let Some((s, outer, _)) = aimed {
            u.over = true;
            u.hand = true;
            let q = texel(s, e.slim, outer).map(|v| v as f32 * k);
            u.line(r(c.x + q[0], c.y + q[1], k, k).grow(1.0), 1.0, t.ink);
            if u.press.is_some() {
                e.keep();
                (e.stroke, e.last) = (true, None);
            }
            if e.stroke && u.down {
                let at = texel(s, e.slim, outer);
                // Quick strokes on the flat skin leave no gaps.
                if let (Some(a), true) = (e.last, on_canvas && matches!(e.tool, Tool::Brush | Tool::Eraser)) {
                    let n = (at[0] - a[0]).abs().max((at[1] - a[1]).abs());
                    for i in 1..n {
                        let m = [a[0] + (at[0] - a[0]) * i / n, a[1] + (at[1] - a[1]) * i / n];
                        if let Some((s, o)) = spot(m, e.slim) {
                            e.touch(s, o);
                        }
                    }
                }
                e.last = on_canvas.then_some(at);
                if u.press.is_some() || matches!(e.tool, Tool::Brush | Tool::Eraser) {
                    e.touch(s, outer);
                }
            }
        }
        if !u.down && e.stroke {
            e.stroke = false;
            if e.undo.last().is_some_and(|l| l.0 == e.image.px) {
                e.undo.pop();
            }
        }
        u.moving |= u.down;
        u.live = live;
        self.editor = Some(e);
        if save {
            self.save_canvas(g, u);
        } else if quit {
            self.stop_editing();
        }
    }
    /// Test step: a line of paint across the chest, seen from the front, through the real path.
    pub(super) fn dab(&mut self) {
        if let Some(e) = &mut self.editor {
            e.keep();
            e.mirror = true;
            for x in 0..4 {
                e.touch(Spot { limb: 1, face: 2, x, y: 3 + x }, false);
                e.touch(Spot { limb: 0, face: 2, x, y: 1 }, true);
            }
        }
    }
}
/// Slim skins leave the last arm column empty, which is how they are told apart later.
fn mark_arms(i: &mut Image, slim: bool) {
    for (x, y) in [(54, 20), (46, 52)] {
        for dy in 0..12 {
            for dx in 0..2 {
                let k = ((y + dy) * 64 + x + dx) * 4;
                if slim {
                    i.px[k..k + 4].fill(0);
                }
            }
        }
    }
    let k = (20 * 64 + 54) * 4 + 3;
    if !slim && i.px[k] == 0 {
        i.px[k] = 1;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_pixel_has_one_place_and_a_twin() {
        for slim in [false, true] {
            for v in 0..64 {
                for u in 0..64 {
                    let Some((s, o)) = spot([u, v], slim) else { continue };
                    assert_eq!(texel(s, slim, o), [u, v]);
                    assert_eq!(across(across(s, slim), slim), s);
                }
            }
        }
    }
    #[test]
    fn a_ray_meets_the_face_it_should() {
        let still = shift([0.0; 3]);
        let mut limbs = [shift([0.0, 900.0, 0.0]); 6];
        limbs[1] = scale(0.5, 0.5, 0.5) * turn(0.0, 0.0, 0.0) * still;
        // From the front, a little up and to the right: the body's front, upper right.
        let s = strike([1.75, 2.75, 10.0], [0.0, 0.0, -1.0], &limbs, false, false).unwrap();
        assert_eq!((s.limb, s.face, s.x, s.y), (1, 2, 7, 0));
        let s = strike([1.75, 2.75, -10.0], [0.0, 0.0, 1.0], &limbs, false, false).unwrap();
        assert_eq!((s.limb, s.face, s.x, s.y), (1, 3, 0, 0));
        assert!(strike([9.0, 2.75, 10.0], [0.0, 0.0, -1.0], &limbs, false, false).is_none());
    }
    #[test]
    fn colours_survive() {
        for c in [[0, 0, 0], [255, 255, 255], [18, 200, 77], [250, 3, 129]] {
            assert_eq!(rgb(hsv(c)), c);
        }
    }
}
