//! The island: terrain for six biomes, and every mesh in the scene.
//!
//! A vertex is 16 bytes. Positions are whole 1/256ths of a block, so neighbouring blocks share exact corners
//! and no gap can open between them.
use std::collections::HashMap;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Vertex {
    pub pos: [i16; 3],
    pub layer: u16,
    pub centre: [i8; 3], // block centre, in half blocks
    pub normal: u8,
    pub uv: [u8; 2], // texels
    pub light: u8,
    pub alpha: u8,
}

/// Quads only: four vertices each, drawn with one shared index buffer.
#[derive(Default)]
pub struct Mesh {
    pub v: Vec<Vertex>,
    centre: [f32; 3],
}

/// Hands out texture layers by block texture name ("short_grass@91bd59" carries a biome tint).
#[derive(Default)]
pub struct Tiles {
    pub names: Vec<String>,
    ids: HashMap<String, u16>,
}
impl Tiles {
    pub fn id(&mut self, name: &str) -> u16 {
        if let Some(i) = self.ids.get(name) {
            return *i;
        }
        let i = self.names.len() as u16;
        self.names.push(name.into());
        self.ids.insert(name.into(), i);
        i
    }
}

type P = [f32; 3];
const FULL: [f32; 4] = [1.0; 4];
/// Normal, then corners from the bottom left, anticlockwise.
pub const FACES: [([i32; 3], [[i32; 3]; 4]); 6] = [
    ([0, 1, 0], [[0, 1, 1], [1, 1, 1], [1, 1, 0], [0, 1, 0]]),
    ([0, -1, 0], [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]]),
    ([0, 0, 1], [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]]),
    ([0, 0, -1], [[1, 0, 0], [0, 0, 0], [0, 1, 0], [1, 1, 0]]),
    ([1, 0, 0], [[1, 0, 1], [1, 0, 0], [1, 1, 0], [1, 1, 1]]),
    ([-1, 0, 0], [[0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 0]]),
];
fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

impl Mesh {
    /// `uv` is x, y, width, height in texels.
    fn quad(&mut self, p: [P; 4], normal: usize, layer: u16, uv: [u8; 4], l: [f32; 4], a: [f32; 2]) {
        let [u, v, w, h] = uv;
        let us = [u, u + w, u + w, u];
        let vs = [v + h, v + h, v, v];
        // Start at the darker diagonal, so ambient occlusion blends evenly.
        let from = if l[0] + l[2] >= l[1] + l[3] { 0 } else { 1 };
        for k in 0..4 {
            let i = (k + from) % 4;
            self.v.push(Vertex {
                pos: p[i].map(|x| (x * 256.0).round() as i16),
                layer,
                centre: self.centre.map(|x| (x * 2.0).round() as i8),
                normal: normal as u8,
                uv: [us[i], vs[i]],
                light: (l[i] * 255.0) as u8,
                alpha: (a[if i < 2 { 0 } else { 1 }] * 255.0) as u8,
            });
        }
    }
    /// A box in 1/16ths of a block.
    fn cuboid(&mut self, at: P, a: P, b: P, layer: u16, side: [u8; 4], top: [u8; 4]) {
        for (fi, f) in FACES.iter().enumerate() {
            let p = f.1.map(|c| {
                add(at, [0, 1, 2].map(|k| (if c[k] == 1 { b[k] } else { a[k] }) / 16.0))
            });
            self.quad(p, fi, layer, if fi < 2 { top } else { side }, FULL, [1.0; 2]);
        }
    }
    pub fn block(layer: u16) -> Mesh {
        let mut m = Mesh::default();
        m.cuboid([-0.5; 3], [0.0; 3], [16.0; 3], layer, [0, 0, 16, 16], [0, 0, 16, 16]);
        m
    }
    /// A flat square, one unit wide, facing +z.
    pub fn card(uv: [u8; 4]) -> Mesh {
        let mut m = Mesh::default();
        m.quad([[-0.5, -0.5, 0.0], [0.5, -0.5, 0.0], [0.5, 0.5, 0.0], [-0.5, 0.5, 0.0]], 2, 0, uv, FULL, [1.0; 2]);
        m
    }
    /// One fold of the wardrobe's curtain, half a block wide, hanging three blocks down from where it is put.
    pub fn cloth(layer: u16) -> Mesh {
        let mut m = Mesh::default();
        for y in 1..=3 {
            m.cuboid([0.0, -y as f32, 0.0], [0.0; 3], [8.0, 16.0, 2.0], layer, [0, 0, 8, 16], [0, 0, 8, 2]);
        }
        m
    }
    /// A length of track along x on a thin wooden deck, so it also holds where there is no ground.
    pub fn track(deck: u16, rail: u16) -> Mesh {
        let mut m = Mesh::default();
        m.cuboid([-0.5, 0.0, -0.5], [0.0; 3], [16.0, 1.0, 16.0], deck, [0, 0, 16, 1], [0, 0, 16, 16]);
        let h = 0.09;
        m.quad([[0.5, h, 0.5], [0.5, h, -0.5], [-0.5, h, -0.5], [-0.5, h, 0.5]], 0, rail, [0, 0, 16, 16], FULL, [1.0; 2]);
        m
    }
    /// The game's minecart in its own pixels: a wall and the floor.
    pub fn cart() -> [Mesh; 2] {
        let [mut wall, mut floor] = [Mesh::default(), Mesh::default()];
        wall.shell([0, 0], [-8.0, 0.0, -1.0], [16, 8, 2], 0.0);
        floor.shell([0, 10], [-10.0, -8.0, -1.0], [20, 16, 2], 0.0);
        [wall, floor]
    }
    /// The game's own cloud map. One unit is one cloud cell.
    pub fn clouds(on: impl Fn(i32, i32) -> bool) -> Mesh {
        let mut m = Mesh::default();
        const N: i32 = 46;
        let on = |x: i32, z: i32| (0..N).contains(&x) && (0..N).contains(&z) && on(x + 70, z + 40);
        for x in 0..N {
            for z in 0..N {
                if !on(x, z) {
                    continue;
                }
                for (fi, f) in FACES.iter().enumerate() {
                    if fi > 1 && on(x + f.0[0], z + f.0[2]) {
                        continue;
                    }
                    let p = f.1.map(|c| [(x - N / 2 + c[0]) as f32, c[1] as f32, (z - N / 2 + c[2]) as f32]);
                    m.quad(p, fi, 0, [0, 0, 1, 1], FULL, [1.0; 2]);
                }
            }
        }
        m
    }
    /// A limb in skin pixels, hanging from its joint.
    pub fn limb(part: Limb, slim: bool, outer: bool) -> Mesh {
        let (mut w, h, d, u, v, ou, ov, drop) = match part {
            Limb::Head => (8, 8, 8, 0, 0, 32, 0, 4.0),
            Limb::Body => (8, 12, 4, 16, 16, 16, 32, 0.0),
            Limb::ArmR => (4, 12, 4, 40, 16, 40, 32, -4.0),
            Limb::ArmL => (4, 12, 4, 32, 48, 48, 48, -4.0),
            Limb::LegR => (4, 12, 4, 0, 16, 0, 32, -6.0),
            Limb::LegL => (4, 12, 4, 16, 48, 0, 48, -6.0),
        };
        if slim && matches!(part, Limb::ArmR | Limb::ArmL) {
            w = 3;
        }
        let (u, v) = if outer { (ou, ov) } else { (u, v) };
        let g = if !outer { 0.0 } else if part == Limb::Head { 0.5 } else { 0.25 };
        let mut m = Mesh::default();
        m.shell([u, v], [w as f32 / -2.0, drop - h as f32 / 2.0, d as f32 / -2.0], [w, h, d], g);
        m
    }
    /// A box in pixels, with its six sides laid out on the texture the way all of Minecraft's models do it.
    pub fn shell(&mut self, [u, v]: [u8; 2], low: P, [w, h, d]: [u8; 3], grow: f32) {
        let areas: [[u8; 4]; 6] = [
            [u + d, v, w, d],
            [u + d + w, v, w, d],
            [u + d, v + d, w, h],
            [u + 2 * d + w, v + d, w, h],
            [u + d + w, v + d, d, h],
            [u, v + d, d, h],
        ];
        let size = [w, h, d];
        for (i, f) in FACES.iter().enumerate() {
            let p = f.1.map(|c| [0, 1, 2].map(|k| low[k] + if c[k] == 1 { size[k] as f32 + grow } else { -grow }));
            self.quad(p, i, 0, areas[i], FULL, [1.0; 2]);
        }
    }
    /// A whole picture hanging upright, by its middle.
    pub fn hang(&mut self, [x, y, z]: P, [w, h]: [f32; 2]) {
        let (w, h) = (w / 2.0, h / 2.0);
        self.quad([[x - w, y - h, z], [x + w, y - h, z], [x + w, y + h, z], [x - w, y + h, z]], 2, 0, [0, 0, 1, 1], FULL, [1.0; 2]);
    }
    /// A cape in skin pixels, hanging from the top of the player's back.
    pub fn cape() -> Mesh {
        let areas: [[u8; 4]; 6] = [
            [1, 0, 10, 1],
            [11, 0, 10, 1],
            [12, 1, 10, 16],
            [1, 1, 10, 16],
            [11, 1, 1, 16],
            [0, 1, 1, 16],
        ];
        let half = [5.0f32, 8.0, 0.5];
        let mut m = Mesh::default();
        for (i, f) in FACES.iter().enumerate() {
            let p = f.1.map(|c| {
                let q = [0, 1, 2].map(|k| (c[k] * 2 - 1) as f32 * half[k]);
                [q[0], q[1] - 8.0, q[2]]
            });
            m.quad(p, i, 0, areas[i], FULL, [1.0; 2]);
        }
        m
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Limb {
    Head,
    Body,
    ArmR,
    ArmL,
    LegR,
    LegL,
}

fn hash(x: i32, y: i32, z: i32) -> f32 {
    let mut h = (x as u32)
        .wrapping_mul(374761393)
        .wrapping_add((y as u32).wrapping_mul(668265263))
        .wrapping_add((z as u32).wrapping_mul(2147483647));
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    ((h ^ (h >> 16)) & 0xffffff) as f32 / 0xffffff as f32
}
fn noise(x: f32, z: f32, seed: i32) -> f32 {
    let (ix, iz) = (x.floor() as i32, z.floor() as i32);
    let (mut fx, mut fz) = (x - ix as f32, z - iz as f32);
    fx = fx * fx * (3.0 - 2.0 * fx);
    fz = fz * fz * (3.0 - 2.0 * fz);
    let (a, b, c, d) = (hash(ix, seed, iz), hash(ix + 1, seed, iz), hash(ix, seed, iz + 1), hash(ix + 1, seed, iz + 1));
    (a + (b - a) * fx) * (1.0 - fz) + (c + (d - c) * fx) * fz
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Cube,
    Leaves,
    Cross,
    Flat,
    Water,
    Lantern,
    Post,
    Cactus,
    Campfire,
    Chest,
    Pot,
}
struct Block {
    kind: Kind,
    top: String,
    side: String,
    bottom: String,
}

const R: i32 = 16;
const LOW: i32 = -18;
const HIGH: i32 = 16;
const N: i32 = 2 * R + 1;

struct World {
    cells: Vec<u8>,
    types: Vec<Block>,
    ids: HashMap<String, u8>,
    falls: Vec<[i32; 4]>,
}
fn index(x: i32, y: i32, z: i32) -> Option<usize> {
    (x.abs() <= R && z.abs() <= R && (LOW..=HIGH).contains(&y)).then(|| (((y - LOW) * N + z + R) * N + x + R) as usize)
}
impl World {
    fn empty() -> World {
        let mut w = World {
            cells: vec![0; (N * N * (HIGH - LOW + 1)) as usize],
            types: Vec::new(),
            ids: HashMap::new(),
            falls: Vec::new(),
        };
        w.id("", Kind::Cube, "", "");
        w
    }
    fn id(&mut self, name: &str, kind: Kind, top: &str, bottom: &str) -> u8 {
        if let Some(i) = self.ids.get(name) {
            return *i;
        }
        let i = self.types.len() as u8;
        let top = if top.is_empty() { name } else { top };
        let bottom = if bottom.is_empty() { top } else { bottom };
        self.types.push(Block { kind, top: top.into(), side: name.into(), bottom: bottom.into() });
        self.ids.insert(name.into(), i);
        i
    }
    fn cube(&mut self, name: &str) -> u8 {
        self.id(name, Kind::Cube, "", "")
    }
    fn at(&self, x: i32, y: i32, z: i32) -> u8 {
        index(x, y, z).map_or(0, |i| self.cells[i])
    }
    fn set(&mut self, x: i32, y: i32, z: i32, b: u8) {
        if let Some(i) = index(x, y, z) {
            self.cells[i] = b;
        }
    }
    fn put(&mut self, x: i32, y: i32, z: i32, b: u8) {
        if self.at(x, y, z) == 0 {
            self.set(x, y, z, b);
        }
    }
    fn kind(&self, x: i32, y: i32, z: i32) -> Option<Kind> {
        let b = self.at(x, y, z);
        (b != 0).then(|| self.types[b as usize].kind)
    }
    fn solid(&self, x: i32, y: i32, z: i32) -> bool {
        self.kind(x, y, z) == Some(Kind::Cube)
    }
    fn shades(&self, x: i32, y: i32, z: i32) -> bool {
        matches!(self.kind(x, y, z), Some(Kind::Cube | Kind::Leaves))
    }
    /// First free cell above the ground.
    fn floor(&self, x: i32, z: i32) -> i32 {
        (LOW..=HIGH).rev().find(|&y| self.solid(x, y, z)).map_or(LOW, |y| y + 1)
    }
    fn blob(&mut self, c: P, rx: f32, ry: f32, leaf: u8) {
        for x in (c[0] - rx).floor() as i32..=(c[0] + rx).ceil() as i32 {
            for y in (c[1] - ry).floor() as i32..=(c[1] + ry).ceil() as i32 {
                for z in (c[2] - rx).floor() as i32..=(c[2] + rx).ceil() as i32 {
                    let q = ((x as f32 - c[0]).powi(2) + (z as f32 - c[2]).powi(2)) / (rx * rx) + (y as f32 - c[1]).powi(2) / (ry * ry);
                    if q < 1.0 - hash(x, y, z) * 0.22 {
                        self.put(x, y, z, leaf);
                    }
                }
            }
        }
    }
    fn oak(&mut self, x: i32, z: i32, h: i32, foliage: &str) {
        let log = self.id("oak_log", Kind::Cube, "oak_log_top", "");
        let leaf = self.id(&format!("oak_leaves@{foliage}"), Kind::Leaves, "", "");
        let y0 = self.floor(x, z);
        for y in 0..h {
            self.set(x, y0 + y, z, log);
        }
        for y in h - 3..=h {
            let r: i32 = if y < h - 1 { 2 } else { 1 };
            for dx in -r..=r {
                for dz in -r..=r {
                    if !(dx.abs() == r && dz.abs() == r && (y == h || hash(x + dx, y, z + dz) > 0.4)) {
                        self.put(x + dx, y0 + y, z + dz, leaf);
                    }
                }
            }
        }
    }
    fn spruce(&mut self, x: i32, z: i32, h: i32) {
        let log = self.id("spruce_log", Kind::Cube, "spruce_log_top", "");
        let leaf = self.id("spruce_leaves@619961", Kind::Leaves, "", "");
        let cap = self.id("snow", Kind::Flat, "", "");
        let y0 = self.floor(x, z);
        for y in 0..h {
            self.set(x, y0 + y, z, log);
        }
        for y in 2..=h {
            let r: i32 = if y == h { 0 } else if y == h - 1 { 1 } else { 3.min((if (h - y) % 2 == 1 { 1 } else { 2 }) + (h - y) / 4) };
            for dx in -r..=r {
                for dz in -r..=r {
                    if dx.abs() + dz.abs() <= r + (r > 1) as i32 {
                        self.put(x + dx, y0 + y, z + dz, leaf);
                    }
                }
            }
        }
        for dx in -3..=3 {
            for dz in -3..=3 {
                if let Some(y) = (y0 + 1..HIGH).rev().find(|&y| self.at(x + dx, y, z + dz) != 0) {
                    if self.at(x + dx, y, z + dz) == leaf {
                        self.put(x + dx, y + 1, z + dz, cap);
                    }
                }
            }
        }
    }
}

struct Biome {
    top: &'static str,
    side: &'static str,
    under: &'static str,
    grass: &'static str,
    foliage: &'static str,
    hills: f32,
    seed: i32,
    pond: bool,
}

/// y = 0 is the ground the player stands on. The middle stays flat, because the portal is built there.
fn generate(name: &str) -> World {
    use Kind::*;
    let mut w = World { cells: vec![0; (N * N * (HIGH - LOW + 1)) as usize], types: vec![Block { kind: Cube, top: String::new(), side: String::new(), bottom: String::new() }], ids: HashMap::new(), falls: vec![] };
    let b = |top, side, under, grass, foliage, hills, seed, pond| Biome { top, side, under, grass, foliage, hills, seed, pond };
    let b = match name {
        "cherry" => b("grass_block_top@b6db61", "grass_block_side@b6db61", "dirt", "b6db61", "b6db61", 3.4, 4, true),
        "desert" => b("sand", "sand", "sandstone", "bfb755", "aea42a", 2.6, 31, false),
        "reef" => b("sand", "sand", "sandstone", "8eb971", "71a74d", 1.4, 42, true),
        "deep" => b("sculk", "sculk", "deepslate", "8eb971", "71a74d", 3.2, 57, false),
        "snow" => b("snow", "grass_block_snow", "dirt", "80b497", "60a17b", 4.4, 63, true),
        _ => b("grass_block_top@79c05a", "grass_block_side@79c05a", "dirt", "79c05a", "59ae30", 3.8, 19, true),
    };
    let (reef, deep, desert, snow, cherry) = (name == "reef", name == "deep", name == "desert", name == "snow", name == "cherry");
    let top = w.id(b.side, Cube, b.top, if desert || reef { "sand" } else { "dirt" });
    let under = if desert || reef { w.id("sandstone", Cube, "sandstone_top", "sandstone_bottom") } else { w.id(b.under, Cube, if deep { "deepslate_top" } else { "" }, "") };
    let stone = w.cube("stone");
    let slate = w.id("deepslate", Cube, "deepslate_top", "");
    let water = w.id("water_still", Water, "", "");
    let [coal, iron, diamond, gold] = ["coal_ore", "iron_ore", "deepslate_diamond_ore", "deepslate_gold_ore"].map(|n| w.cube(n));
    let bed_sand = w.cube("sand");

    // How far the land reaches in this direction.
    let inland = |x: i32, z: i32| {
        let edge = 11.4 + (noise(x as f32 * 0.22 + 9.0, z as f32 * 0.22 + 9.0, b.seed) - 0.5) * 6.5;
        edge - (x as f32).hypot(z as f32)
    };
    let wet = |x: i32, z: i32| {
        let (fx, fz) = (x as f32, z as f32);
        if !b.pond {
            false
        } else if reef {
            fx + fz * 0.8 > 4.2 + noise(fx * 0.4, fz * 0.4, 3) * 2.2
        } else {
            (fx - 5.4).hypot(fz - 2.2) < 2.6 + noise(fx * 0.6, fz * 0.6, 7) || (z > 2 && (fx - 5.5 - (fz * 0.5).sin()).abs() < 1.2)
        }
    };
    let bed = if reef { 3 } else { 1 };
    for x in -R..=R {
        for z in -R..=R {
            let within = inland(x, z);
            if within <= 0.0 {
                continue;
            }
            let (fx, fz) = (x as f32, z as f32);
            let pool = wet(x, z);
            let lift = ((fx.hypot(fz) - 5.6) / 5.0).clamp(0.0, 1.0) * ((1.5 - (fz + fx * 0.25)) / 6.0).clamp(0.0, 1.0); // only behind the player
            let h = if pool { 0 } else { (lift * b.hills * (0.35 + noise(fx * 0.19, fz * 0.19, b.seed + 5) * 1.3)).round() as i32 };
            let deepest = -1 - ((within / 11.0).min(1.0).powf(0.85) * 11.5 * (0.6 + noise(fx * 0.3, fz * 0.3, b.seed + 1) * 0.65) + hash(x, 3, z) * 1.6) as i32;
            for y in deepest..h {
                let r = hash(x, y, z);
                let low = y < -8 || deep;
                let mut id = if y == h - 1 { top } else if y > h - 4 { under } else if low { slate } else { stone };
                if y <= h - 4 && r > 0.965 {
                    id = match (low, r > 0.985) { (true, true) => diamond, (true, false) => gold, (false, true) => iron, _ => coal };
                }
                if pool && y >= -bed {
                    id = water;
                } else if pool && y == -bed - 1 {
                    id = bed_sand;
                }
                w.set(x, y, z, id);
            }
            if pool {
                for y in -bed - 1..deepest {
                    w.put(x, y, z, bed_sand);
                }
            }
        }
    }
    // Water at the rim runs over the edge.
    for x in -R..=R {
        for z in -R..=R {
            if w.at(x, -1, z) != water {
                continue;
            }
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if w.at(x + dx, -1, z + dz) != 0 {
                    continue;
                }
                if reef {
                    for y in -4..0 {
                        w.put(x + dx, y, z + dz, under);
                    }
                } else {
                    w.falls.push([x, z, dx, dz]);
                }
            }
        }
    }
    let clear = |x: i32, z: i32| x.abs() < 4 && z > -5 && z < 6;
    let spot = |x: i32, z: i32| inland(x, z) > 0.6 && !wet(x, z);

    if cherry {
        let log = w.id("cherry_log", Cube, "cherry_log_top", "");
        let leaf = w.id("cherry_leaves", Leaves, "", "");
        let petals = w.id("pink_petals", Flat, "", "");
        let (x0, z0) = (-6, -5);
        let y0 = w.floor(x0, z0);
        for y in 0..6 {
            w.set(x0, y0 + y, z0, log);
        }
        for i in 1..=3 {
            w.set(x0 + i, y0 + 3 + i, z0 + (i > 1) as i32, log);
            w.set(x0 - i, y0 + 2 + i, z0, log);
        }
        let (fx, fy, fz) = (x0 as f32, y0 as f32, z0 as f32);
        w.blob([fx + 3.5, fy + 7.6, fz + 1.0], 4.2, 2.5, leaf);
        w.blob([fx - 3.0, fy + 6.6, fz], 3.6, 2.2, leaf);
        w.blob([fx + 0.4, fy + 8.6, fz - 0.4], 3.8, 2.2, leaf);
        let y1 = w.floor(7, -6);
        for y in 0..5 {
            w.set(7, y1 + y, -6, log);
        }
        w.blob([7.0, y1 as f32 + 5.8, -6.0], 3.4, 2.1, leaf);
        for x in -12..=12 {
            for z in -12..=12 {
                if spot(x, z) && !clear(x, z) && noise(x as f32 * 0.35, z as f32 * 0.35, 77) > 0.56 && hash(x, 9, z) > 0.25 {
                    let f = w.floor(x, z);
                    w.put(x, f, z, petals);
                }
            }
        }
    } else if snow {
        for (x, z, h) in [(-7, -5, 9), (-3, -8, 7), (6, -7, 10), (9, -2, 6), (-9, 1, 6)] {
            w.spruce(x, z, h);
        }
    } else if desert {
        let cactus = w.id("cactus_side", Cactus, "cactus_top", "cactus_bottom");
        let bush = w.id("dead_bush", Cross, "", "");
        for (x, z, h) in [(-7, 3, 3), (7, -4, 4), (8, 3, 2), (-5, -8, 3)] {
            if spot(x, z) {
                let f = w.floor(x, z);
                for y in 0..h {
                    w.set(x, f + y, z, cactus);
                }
            }
        }
        for i in 0..9 {
            let (x, z) = ((hash(i, 1, 1) * 20.0) as i32 - 10, (hash(i, 2, 1) * 20.0) as i32 - 10);
            if spot(x, z) && !clear(x, z) {
                let f = w.floor(x, z);
                w.put(x, f, z, bush);
            }
        }
        // A desert well, as the game builds it.
        let (cx, cz) = (-7, -4);
        let f = w.floor(cx, cz);
        let slab = w.cube("sandstone");
        let cut = w.id("cut_sandstone", Cube, "sandstone_top", "");
        for x in -2i32..=2 {
            for z in -2i32..=2 {
                for y in -2..f {
                    w.set(cx + x, y, cz + z, slab);
                }
                if x.abs() == 2 || z.abs() == 2 {
                    w.set(cx + x, f, cz + z, slab);
                } else if x == 0 || z == 0 {
                    w.set(cx + x, f - 1, cz + z, water);
                }
                if x.abs() <= 1 && z.abs() <= 1 {
                    w.set(cx + x, f + 4, cz + z, slab);
                }
            }
        }
        for x in [-1, 1] {
            for z in [-1, 1] {
                for y in 0..4 {
                    w.set(cx + x, f + y, cz + z, cut);
                }
            }
        }
        w.set(cx, f + 5, cz, cut);
    } else if reef {
        let kinds = ["tube", "brain", "bubble", "fire", "horn"];
        for x in -12i32..=14 {
            for z in -12i32..=14 {
                if w.at(x, -3, z) != water {
                    continue;
                }
                let r = hash(x, 5, z);
                let k = kinds[(hash(x / 2, 8, z / 2) * 4.99) as usize];
                let block = w.cube(&format!("{k}_coral_block"));
                let fan = w.id(&format!("{k}_coral"), Cross, "", "");
                if r > 0.74 {
                    w.set(x, -3, z, block);
                    if r > 0.86 {
                        w.set(x, -2, z, if r > 0.93 { block } else { fan });
                    }
                } else if r > 0.58 {
                    w.set(x, -3, z, fan);
                } else if r > 0.5 {
                    let light = w.cube("sea_lantern");
                    w.set(x, -3, z, light);
                }
            }
        }
        // A small jetty.
        let plank = w.cube("oak_planks");
        let post = w.id("oak_log", Cube, "oak_log_top", "");
        for x in 4..=5 {
            for z in 3..=9 {
                w.set(x, 0, z, plank);
            }
            for z in [5, 9] {
                for y in -4..0 {
                    w.set(x, y, z, post);
                }
            }
        }
        w.oak(-7, -4, 5, b.foliage);
    } else if deep {
        let frame = w.id("reinforced_deepslate_side", Cube, "reinforced_deepslate_top", "reinforced_deepslate_bottom");
        let brick = w.cube("deepslate_bricks");
        let tiles = w.cube("deepslate_tiles");
        let vein = w.id("sculk_vein", Flat, "", "");
        let lamp = w.id("soul_lantern", Lantern, "", "");
        for x in -12i32..=12 {
            for z in -12i32..=12 {
                if !spot(x, z) {
                    continue;
                }
                let f = w.floor(x, z);
                let n = noise(x as f32 * 0.3, z as f32 * 0.3, 5);
                if n < 0.42 {
                    w.set(x, f - 1, z, if n < 0.2 { tiles } else { slate });
                } else if n < 0.47 && !clear(x, z) {
                    w.put(x, f, z, vein);
                }
                if x.abs() <= 2 {
                    w.set(x, f - 1, z, if hash(x, 1, z) > 0.3 { brick } else { tiles });
                }
            }
        }
        for x in -6i32..=6 {
            for y in 0..9 {
                if x.abs() >= 5 || y >= 7 {
                    w.set(x, y, -8, frame);
                    w.set(x, y, -9, brick);
                }
            }
        }
        for (x, z) in [(-7, 2), (7, 1), (6, -5), (-6, -5)] {
            if spot(x, z) {
                let f = w.floor(x, z);
                w.set(x, f, z, brick);
                w.put(x, f + 1, z, lamp);
            }
        }
    } else {
        for (x, z, h) in [(-7, -4, 5), (-4, -8, 6), (7, -5, 6), (9, -1, 5), (-9, 1, 5)] {
            w.oak(x, z, h, b.foliage);
        }
        for i in 0..16 {
            let (x, z) = ((hash(i, 1, 7) * 20.0) as i32 - 10, (hash(i, 2, 7) * 20.0) as i32 - 10);
            if spot(x, z) && !clear(x, z) {
                let f = w.floor(x, z);
                let flower = w.id(if i % 2 == 1 { "poppy" } else { "dandelion" }, Cross, "", "");
                w.put(x, f, z, flower);
            }
        }
    }
    if !desert && !reef && !deep {
        let grass = w.id(&format!("short_grass@{}", b.grass), Cross, "", "");
        for x in -13..=13 {
            for z in -13..=13 {
                if spot(x, z) && !clear(x, z) && hash(x, 21, z) > if snow { 0.9 } else { 0.72 } {
                    let f = w.floor(x, z);
                    w.put(x, f, z, grass);
                }
            }
        }
    }
    // Lanterns light the clearing at night.
    if !deep {
        let post = w.id("oak_planks_post", Post, "oak_planks", "");
        let lamp = w.id("lantern", Lantern, "", "");
        for (x, z) in [(-5, 1), (4, -4)] {
            let f = w.floor(x, z);
            w.set(x, f, z, post);
            w.set(x, f + 1, z, lamp);
        }
    }
    w
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct IslandEdit {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub block: String,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct IslandFile {
    pub version: u32,
    pub biome: String,
    #[serde(default)]
    pub replace: bool,
    #[serde(default)]
    pub spawn: Option<[i32; 3]>,
    pub edits: Vec<IslandEdit>,
}

fn palette_block(w: &mut World, block: &str) -> u8 {
    use Kind::*;
    match block {
        "" | "air" => 0,
        "grass_block" => w.id("grass_block_side@79c05a", Cube, "grass_block_top@79c05a", "dirt"),
        "grass_block_snow" => w.id("grass_block_snow", Cube, "snow", "dirt"),
        "podzol" => w.id("podzol_side", Cube, "podzol_top", "dirt"),
        "mycelium" => w.id("mycelium_side", Cube, "mycelium_top", "dirt"),
        "sandstone" => w.id("sandstone", Cube, "sandstone_top", "sandstone_bottom"),
        "red_sandstone" => w.id("red_sandstone", Cube, "red_sandstone_top", "red_sandstone_bottom"),
        "deepslate" => w.id("deepslate", Cube, "deepslate_top", ""),
        "quartz_block" => w.id("quartz_block_side", Cube, "quartz_block_top", "quartz_block_bottom"),
        "bookshelf" => w.id("bookshelf", Cube, "oak_planks", "oak_planks"),
        "crafting_table" => w.id("crafting_table_side", Cube, "crafting_table_top", "oak_planks"),
        "tnt" => w.id("tnt_side", Cube, "tnt_top", "tnt_bottom"),
        "melon" => w.id("melon_side", Cube, "melon_top", "melon_top"),
        "pumpkin" => w.id("pumpkin_side", Cube, "pumpkin_top", "pumpkin_top"),
        "hay_block" => w.id("hay_block_side", Cube, "hay_block_top", "hay_block_top"),
        "bone_block" => w.id("bone_block_side", Cube, "bone_block_top", "bone_block_top"),
        "basalt" => w.id("basalt_side", Cube, "basalt_top", "basalt_top"),
        "polished_basalt" => w.id("polished_basalt_side", Cube, "polished_basalt_top", "polished_basalt_top"),
        "ancient_debris" => w.id("ancient_debris_side", Cube, "ancient_debris_top", "ancient_debris_top"),
        "barrel" => w.id("barrel_side", Cube, "barrel_top", "barrel_bottom"),
        "jukebox" => w.id("jukebox_side", Cube, "jukebox_top", "jukebox_side"),
        "sculk_catalyst" => w.id("sculk_catalyst_side", Cube, "sculk_catalyst_top", "sculk_catalyst_bottom"),
        "campfire" => w.id("campfire_log_lit", Campfire, "campfire_fire", "oak_log"),
        "soul_campfire" => w.id("soul_campfire_log_lit", Campfire, "soul_campfire_fire", "oak_log"),
        "chest" => w.id("oak_planks", Chest, "oak_planks", "oak_planks"),
        "flower_pot" => w.id("flower_pot", Pot, "dirt", "flower_pot"),
        "bamboo_block" => w.id("bamboo_block", Cube, "bamboo_block_top", "bamboo_block_top"),
        "stripped_bamboo_block" => w.id("stripped_bamboo_block", Cube, "stripped_bamboo_block_top", "stripped_bamboo_block_top"),
        "lantern" => w.id("lantern", Lantern, "", ""),
        "soul_lantern" => w.id("soul_lantern", Lantern, "", ""),
        "water" | "water_still" => w.id("water_still", Water, "", ""),
        b if b.ends_with("_log") || b.ends_with("_stem") => {
            let top = format!("{b}_top");
            w.id(b, Cube, &top, &top)
        }
        b if b.ends_with("_leaves") => {
            let tinted = match b {
                "oak_leaves" => "oak_leaves@59ae30",
                "spruce_leaves" => "spruce_leaves@619961",
                "birch_leaves" => "birch_leaves@80a755",
                "jungle_leaves" => "jungle_leaves@48b518",
                "acacia_leaves" => "acacia_leaves@79c05a",
                "dark_oak_leaves" => "dark_oak_leaves@59ae30",
                _ => b,
            };
            w.id(tinted, Leaves, "", "")
        }
        b if b.ends_with("_sapling")
            || b.ends_with("_tulip")
            || matches!(
                b,
                "poppy"
                    | "dandelion"
                    | "allium"
                    | "blue_orchid"
                    | "cornflower"
                    | "oxeye_daisy"
                    | "lily_of_the_valley"
                    | "wither_rose"
                    | "torch"
                    | "soul_torch"
                    | "redstone_torch"
                    | "red_mushroom"
                    | "brown_mushroom"
                    | "dead_bush"
                    | "fern"
                    | "short_grass"
                    | "sugar_cane"
                    | "crimson_fungus"
                    | "warped_fungus"
            ) =>
        {
            w.id(b, Cross, "", "")
        }
        other => w.cube(other),
    }
}

fn clean_picked_block(side: &str) -> String {
    let base = side.split('@').next().unwrap_or(side);
    match base {
        "grass_block_side" => "grass_block".into(),
        "water_still" => "water".into(),
        other => other.strip_suffix("_side").unwrap_or(other).into(),
    }
}

fn apply_edits(w: &mut World, edits: &[IslandEdit]) {
    for e in edits {
        let b = palette_block(w, &e.block);
        w.set(e.x, e.y, e.z, b);
    }
}

pub fn raycast_island_with_block(biome: &str, edits: &[IslandEdit], replace: bool, origin: [f32; 3], dir: [f32; 3]) -> Option<([i32; 3], [i32; 3], String)> {
    let mut w = if replace { World::empty() } else { generate(biome) };
    apply_edits(&mut w, edits);
    let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    if len < 1e-6 {
        return None;
    }
    let d = dir.map(|v| v / len);
    let mut x = origin[0].floor() as i32;
    let mut y = origin[1].floor() as i32;
    let mut z = origin[2].floor() as i32;
    let step_x = if d[0] >= 0.0 { 1 } else { -1 };
    let step_y = if d[1] >= 0.0 { 1 } else { -1 };
    let step_z = if d[2] >= 0.0 { 1 } else { -1 };
    let t_delta = [
        if d[0].abs() < 1e-6 { f32::INFINITY } else { (1.0 / d[0]).abs() },
        if d[1].abs() < 1e-6 { f32::INFINITY } else { (1.0 / d[1]).abs() },
        if d[2].abs() < 1e-6 { f32::INFINITY } else { (1.0 / d[2]).abs() },
    ];
    let next_boundary = |o: f32, c: i32, s: i32, dv: f32| -> f32 {
        if dv.abs() < 1e-6 {
            f32::INFINITY
        } else if s > 0 {
            ((c + 1) as f32 - o) / dv
        } else {
            (c as f32 - o) / dv
        }
    };
    let mut t_max = [
        next_boundary(origin[0], x, step_x, d[0]),
        next_boundary(origin[1], y, step_y, d[1]),
        next_boundary(origin[2], z, step_z, d[2]),
    ];
    let mut prev = [x, y, z];
    for _ in 0..220 {
        if x.abs() <= R && z.abs() <= R && (LOW..=HIGH).contains(&y) {
            let id = w.at(x, y, z);
            if id != 0 {
                let name = clean_picked_block(&w.types[id as usize].side);
                return Some(([x, y, z], prev, name));
            }
        }
        prev = [x, y, z];
        if t_max[0] < t_max[1] && t_max[0] < t_max[2] {
            x += step_x;
            t_max[0] += t_delta[0];
        } else if t_max[1] < t_max[2] {
            y += step_y;
            t_max[1] += t_delta[1];
        } else {
            z += step_z;
            t_max[2] += t_delta[2];
        }
    }
    None
}

pub fn clear_above_ground_edits(biome: &str) -> Vec<IslandEdit> {
    let w = generate(biome);
    let mut edits = Vec::new();
    for y in 1..=HIGH {
        for z in -R..=R {
            for x in -R..=R {
                if w.at(x, y, z) != 0 {
                    edits.push(IslandEdit { x, y, z, block: String::new() });
                }
            }
        }
    }
    edits
}

pub fn flat_platform_edits(biome: &str) -> Vec<IslandEdit> {
    let mut edits = clear_above_ground_edits(biome);
    let top_block = match biome {
        "desert" | "reef" => "sand",
        "snow" => "snow",
        "deep" => "sculk",
        _ => "grass_block",
    };
    let under_block = match biome {
        "desert" | "reef" => "sandstone",
        "deep" => "deepslate",
        _ => "dirt",
    };
    for z in -9..=9 {
        for x in -9..=9 {
            if x * x + z * z <= 84 {
                edits.push(IslandEdit { x, y: 0, z, block: top_block.into() });
                edits.push(IslandEdit { x, y: -1, z, block: under_block.into() });
            }
        }
    }
    edits
}

#[derive(Default)]
pub struct Island {
    pub land: Mesh,
    pub water: Mesh,
    pub falls: Mesh,
    pub ground: Ground,
}
/// How high an animal stands on each block, where it can.
#[derive(Default)]
pub struct Ground(Vec<Option<i8>>);
impl Ground {
    pub fn at(&self, [x, z]: [i32; 2]) -> Option<i32> {
        (x.abs() <= R && z.abs() <= R).then(|| self.0[((z + R) * N + x + R) as usize]).flatten().map(i32::from)
    }
    fn of(w: &World) -> Ground {
        let open = |x, y, z| matches!(w.kind(x, y, z), None | Some(Kind::Cross | Kind::Flat));
        Ground((-R..=R).flat_map(|z| (-R..=R).map(move |x| (x, z))).map(|(x, z)| {
            let y = w.floor(x, z);
            (y > LOW && open(x, y, z) && open(x, y + 1, z)).then_some(y as i8)
        }).collect())
    }
}

pub fn island(biome: &str, tiles: &mut Tiles) -> Island {
    island_with_edits(biome, &[], false, tiles)
}
/// The dressing room behind the Skins page, the player standing at its middle. It is the same whatever the island is made of.
pub fn room(tiles: &mut Tiles) -> Mesh {
    let mut blocks = vec![];
    let mut put = |x, y, z, block: &str| blocks.push(IslandEdit { x, y, z, block: block.into() });
    for x in -3i32..=3 {
        for z in -4i32..=4 {
            put(x, -1, z, if x.abs() < 2 && z.abs() < 2 { "green_wool" } else { "oak_planks" });
        }
        for y in 0..5 {
            put(x, y, -4, match (x.abs(), y) {
                (3, _) => "stripped_spruce_log",
                (_, 4) => "dark_oak_planks",
                (1 | 2, 0) => "barrel",
                (1 | 2, _) => "chiseled_bookshelf_occupied",
                _ => "spruce_planks",
            });
        }
    }
    for x in [-3, 3] {
        for z in -3..=1 {
            for y in 0..5 {
                put(x, y, z, if z == 1 { "stripped_spruce_log" } else if y == 4 { "dark_oak_planks" } else { "spruce_planks" });
            }
        }
    }
    // The rail the curtain hangs from.
    for x in -2..=2 {
        put(x, 3, 1, "dark_oak_planks");
    }
    for x in [-2, 2] {
        put(x, 0, -3, "barrel");
        put(x, 1, -3, "lantern");
    }
    island_with_edits("", &blocks, true, tiles).land
}

pub fn island_with_edits(biome: &str, edits: &[IslandEdit], replace: bool, tiles: &mut Tiles) -> Island {
    let mut w = if replace { World::empty() } else { generate(biome) };
    apply_edits(&mut w, edits);
    let mut out = Island { ground: Ground::of(&w), ..Default::default() };
    let layers: Vec<[u16; 3]> = w
        .types
        .iter()
        .map(|t| if t.side.is_empty() || t.kind == Kind::Water { [0; 3] } else { let side = if t.side.ends_with("_post") { &t.top } else { &t.side }; [tiles.id(&t.top), tiles.id(&t.bottom), tiles.id(side)] })
        .collect();
    let tile = |id: u8, fi: usize| layers[id as usize][fi.min(2)];
    const ALL: [u8; 4] = [0, 0, 16, 16];

    // Long ribbons of water that fade out as they fall.
    for [x, z, dx, dz] in &w.falls {
        out.falls.centre = [*x as f32 + 0.5, -0.5, *z as f32 + 0.5];
        let (cx, cz) = (*x as f32 + 0.5 + *dx as f32 * 0.56, *z as f32 + 0.5 + *dz as f32 * 0.56);
        let (sx, sz) = (*dz as f32 * 0.5, *dx as f32 * -0.5);
        let normal = FACES.iter().position(|f| f.0 == [*dx, 0, *dz]).unwrap_or(2);
        const LEN: i32 = 26;
        for i in (0..LEN).step_by(2) {
            let y = -0.1 - i as f32;
            let (a0, a1) = (1.0 - (i + 2) as f32 / LEN as f32, 1.0 - i as f32 / LEN as f32);
            let (w0, w1) = (1.0 + (i + 2) as f32 * 0.012, 1.0 + i as f32 * 0.012);
            let p = [[cx - sx * w0, y - 2.0, cz - sz * w0], [cx + sx * w0, y - 2.0, cz + sz * w0], [cx + sx * w1, y, cz + sz * w1], [cx - sx * w1, y, cz - sz * w1]];
            out.falls.quad(p, normal, 0, ALL, FULL, [a0 * 0.85, a1 * 0.85]);
        }
    }
    for y in LOW..=HIGH {
        for z in -R..=R {
            for x in -R..=R {
                let id = w.at(x, y, z);
                if id == 0 {
                    continue;
                }
                let b = &w.types[id as usize];
                let o = [x as f32, y as f32, z as f32];
                let c = add(o, [0.5; 3]);
                out.land.centre = c;
                out.water.centre = c;
                let m = &mut out.land;
                match b.kind {
                    Kind::Water => {
                        for (fi, f) in FACES.iter().enumerate() {
                            let nb = w.kind(x + f.0[0], y + f.0[1], z + f.0[2]);
                            if fi == 1 || matches!(nb, Some(Kind::Water | Kind::Cube)) || (nb.is_some() && fi != 0) {
                                continue;
                            }
                            let p = f.1.map(|c| add(o, [c[0] as f32, if c[1] == 1 { 0.875 } else { 0.0 }, c[2] as f32]));
                            out.water.quad(p, fi, 0, ALL, FULL, [1.0; 2]);
                        }
                    }
                    Kind::Cross => {
                        let c = add(o, [0.5 + (hash(x, 1, z) - 0.5) * 0.3, 0.0, 0.5 + (hash(z, 2, x) - 0.5) * 0.3]);
                        for s in [1.0, -1.0] {
                            let (d, e) = ([0.45, 0.0, 0.45 * s], [-0.45, 0.0, -0.45 * s]);
                            let up = [0.0, 1.0, 0.0];
                            m.quad([add(c, e), add(c, d), add(add(c, d), up), add(add(c, e), up)], 0, tile(id, 2), ALL, [0.72, 0.72, 1.0, 1.0], [1.0; 2]);
                        }
                    }
                    Kind::Flat if b.side == "snow" => m.cuboid(o, [0.0; 3], [16.0, 2.0, 16.0], tile(id, 2), [0, 14, 16, 2], ALL),
                    Kind::Flat => {
                        let h = 0.03125;
                        m.quad([[0.0, h, 1.0], [1.0, h, 1.0], [1.0, h, 0.0], [0.0, h, 0.0]].map(|p| add(o, p)), 0, tile(id, 2), ALL, FULL, [1.0; 2]);
                    }
                    Kind::Lantern => {
                        m.cuboid(o, [5.0, 0.0, 5.0], [11.0, 7.0, 11.0], tile(id, 2), [0, 2, 6, 7], [0, 9, 6, 6]);
                        m.cuboid(o, [6.0, 7.0, 6.0], [10.0, 9.0, 10.0], tile(id, 2), [1, 0, 4, 2], [1, 10, 4, 4]);
                    }
                    Kind::Post => m.cuboid(o, [6.0, 0.0, 6.0], [10.0, 16.0, 10.0], tile(id, 0), [6, 0, 4, 16], [6, 6, 4, 4]),
                    Kind::Campfire => {
                        m.cuboid(o, [1.0, 0.0, 1.0], [15.0, 4.0, 5.0], tile(id, 2), [0, 0, 14, 4], [0, 0, 14, 4]);
                        m.cuboid(o, [1.0, 0.0, 11.0], [15.0, 4.0, 15.0], tile(id, 2), [0, 0, 14, 4], [0, 0, 14, 4]);
                        m.cuboid(o, [1.0, 3.0, 1.0], [5.0, 7.0, 15.0], tile(id, 2), [0, 0, 4, 4], [0, 0, 4, 14]);
                        m.cuboid(o, [11.0, 3.0, 1.0], [15.0, 7.0, 15.0], tile(id, 2), [0, 0, 4, 4], [0, 0, 4, 14]);
                        let c = add(o, [0.5, 0.25, 0.5]);
                        for s in [1.0, -1.0] {
                            let (d, e) = ([0.38, 0.0, 0.38 * s], [-0.38, 0.0, -0.38 * s]);
                            let up = [0.0, 0.85, 0.0];
                            m.quad([add(c, e), add(c, d), add(add(c, d), up), add(add(c, e), up)], 0, tile(id, 0), ALL, FULL, [1.0; 2]);
                        }
                    }
                    Kind::Chest => {
                        m.cuboid(o, [1.0, 0.0, 1.0], [15.0, 14.0, 15.0], tile(id, 0), [1, 1, 14, 14], [1, 1, 14, 14]);
                        m.cuboid(o, [7.0, 7.0, 15.0], [9.0, 11.0, 16.0], tile(id, 0), [7, 5, 2, 4], [7, 5, 2, 1]);
                    }
                    Kind::Pot => {
                        m.cuboid(o, [5.0, 0.0, 5.0], [11.0, 6.0, 11.0], tile(id, 2), [5, 10, 6, 6], [5, 5, 6, 6]);
                    }
                    Kind::Cube | Kind::Leaves | Kind::Cactus => {
                        for (fi, f) in FACES.iter().enumerate() {
                            let n = [x + f.0[0], y + f.0[1], z + f.0[2]];
                            if w.solid(n[0], n[1], n[2]) || (b.kind == Kind::Cactus && fi < 2 && w.at(n[0], n[1], n[2]) == id) {
                                continue;
                            }
                            // Leaves against leaves: the inner faces cost as much as the rest and barely show.
                            if b.kind == Kind::Leaves && fi % 2 == 1 && w.at(n[0], n[1], n[2]) == id {
                                continue;
                            }
                            let mut light = FULL;
                            let mut p = [[0.0; 3]; 4];
                            for i in 0..4 {
                                let c = f.1[i];
                                p[i] = add(o, c.map(|k| k as f32));
                                if b.kind == Kind::Cactus && fi > 1 {
                                    p[i] = add(p[i], f.0.map(|k| -k as f32 / 16.0));
                                }
                                // Ambient occlusion from the two sides and the corner this vertex touches.
                                let s = c.map(|k| k * 2 - 1);
                                let mut axes = (0..3).filter(|&k| f.0[k] == 0);
                                let (a, d) = (axes.next().unwrap(), axes.next().unwrap());
                                let (mut e1, mut e2, mut e3) = (n, n, n);
                                e1[a] += s[a];
                                e2[d] += s[d];
                                e3[a] += s[a];
                                e3[d] += s[d];
                                let [q1, q2, q3] = [e1, e2, e3].map(|e| w.shades(e[0], e[1], e[2]) as i32);
                                let dark = if q1 + q2 == 2 { 3 } else { q1 + q2 + q3 };
                                light[i] = 1.0 - 0.2 * dark as f32;
                                if b.kind == Kind::Leaves {
                                    light[i] = 0.55 + light[i] * 0.45;
                                }
                            }
                            m.quad(p, fi, tile(id, fi), ALL, light, [1.0; 2]);
                        }
                    }
                }
            }
        }
    }
    out
}

pub fn water_colour(biome: &str) -> [f32; 3] {
    match biome {
        "cherry" => [0.365, 0.718, 0.937],
        "reef" => [0.263, 0.835, 0.933],
        _ => [0.29, 0.525, 0.918],
    }
}

pub fn encode_share_code(file: &IslandFile) -> Result<String, String> {
    let json = serde_json::to_vec(file).map_err(|e| format!("Could not encode island: {e}"))?;
    Ok(format!("OG1:{}", letters(&json)))
}
/// Base64 that survives chats and links; `net::base64` reads it back.
pub fn letters(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[((n >> 18) & 63) as usize] as char);
        out.push(ALPHABET[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(n & 63) as usize] as char);
        }
    }
    out
}

pub fn decode_share_code(code: &str) -> Result<IslandFile, String> {
    let body = code.trim().strip_prefix("OG1:").ok_or("Clipboard doesn't contain an Overgrove island code (OG1:...).")?;
    let bytes = crate::net::base64(body);
    serde_json::from_slice::<IslandFile>(&bytes).map_err(|_| "That island share code is invalid or corrupted.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn island_file_roundtrip_and_raycast() {
        let f = IslandFile {
            version: 1,
            biome: "forest".into(),
            replace: false,
            spawn: Some([2, 0, 2]),
            edits: vec![IslandEdit { x: 2, y: 0, z: 2, block: "stone".into() }],
        };
        let json = serde_json::to_string(&f).unwrap();
        let back: IslandFile = serde_json::from_str(&json).unwrap();
        assert_eq!(back.biome, "forest");
        assert_eq!(back.spawn, Some([2, 0, 2]));
        assert_eq!(back.edits, f.edits);

        let picked = raycast_island_with_block("forest", &back.edits, false, [2.5, 10.0, 2.5], [0.0, -1.0, 0.0]).unwrap();
        assert_eq!(picked.0, [2, 0, 2]);
        assert_eq!(picked.1, [2, 1, 2]);
        assert_eq!(picked.2, "stone");

        let flat = flat_platform_edits("forest");
        assert!(flat.iter().any(|e| e.x == 0 && e.y == 0 && e.z == 0 && e.block == "grass_block"));
        let cleared = clear_above_ground_edits("forest");
        assert!(!cleared.is_empty());
        assert!(cleared.iter().all(|e| e.y >= 1 && e.block.is_empty()));

        let code = encode_share_code(&f).unwrap();
        assert!(code.starts_with("OG1:"));
        let decoded = decode_share_code(&code).unwrap();
        assert_eq!(decoded.biome, f.biome);
        assert_eq!(decoded.spawn, f.spawn);
        assert_eq!(decoded.edits, f.edits);

    }
}
