//! What moves on the island besides the player: a few of Minecraft's animals, and the weather.
use crate::{math::*, world::*};

/* ---------- weather ---------- */

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fall {
    Rain,
    Snow,
    Petals,
}
/// Cold islands always have snow and cherry ones petals. Green ones get snow in winter and a shower now and then.
pub fn weather(biome: &str, (month, day, hour): (u16, u16, u16)) -> Option<Fall> {
    let chance = spread(month as u32 * 1000 + day as u32 * 24 + hour as u32) % 100;
    match biome {
        "snow" => Some(Fall::Snow),
        "cherry" => Some(Fall::Petals),
        "desert" | "deep" => None,
        "forest" if matches!(month, 12 | 1 | 2) => (chance < 50).then_some(Fall::Snow),
        _ => (chance < 20).then_some(Fall::Rain),
    }
}
fn spread(n: u32) -> u32 {
    let n = (n ^ (n >> 15)).wrapping_mul(0x2C1B_3C6D);
    let n = (n ^ (n >> 12)).wrapping_mul(0x297A_2D39);
    n ^ (n >> 15)
}
fn share(n: u32) -> f32 {
    (spread(n) % 10_000) as f32 / 10_000.0
}
/// How tall one picture of rain or snow hangs, in blocks.
const TALL: f32 = 16.0;
/// Upright pictures all around the island. Moving them down by one height looks like never having moved.
pub fn curtain() -> Mesh {
    let mut m = Mesh::default();
    for k in 0..54 {
        let (x, z) = ((share(k * 3) - 0.5) * 84.0, (share(k * 3 + 1) - 0.5) * 36.0);
        let high = share(k * 3 + 2) * TALL;
        for step in -3..3 {
            m.hang([x, step as f32 * TALL + high, z], [4.0, TALL]);
        }
    }
    m
}
/// Where the two curtains of rain or snow hang now, seen by a camera turned this far.
pub fn curtains(fall: Fall, clock: f32, yaw: f32) -> [M4; 2] {
    let (speed, sway) = if fall == Fall::Rain { (26.0, 0.0) } else { (2.2, 0.9) };
    [(1.0, 0.0), (0.78, 180.0)].map(|(k, back)| shift([(clock * 0.5 * k).sin() * sway, -(clock * speed * k) % TALL, 0.0]) * turn(0.0, yaw + back, 0.0))
}
pub const PETALS: [&str; 4] = ["particle/cherry_0", "particle/cherry_3", "particle/cherry_6", "particle/cherry_9"];
/// Each petal: its picture, where it is, and how solid.
pub fn petals(clock: f32) -> impl Iterator<Item = (usize, M4, f32)> {
    (0..80u32).map(move |k| {
        let [a, b, c, d] = [0, 1, 2, 3].map(|n| share(k * 4 + n + 900));
        let (high, t) = (22.0, clock * (0.7 + d * 0.5) + c * 22.0);
        let down = t % high;
        let x = (a - 0.5) * 30.0 + (t * 0.8 + b * 6.0).sin() * 1.1 + down * 0.25;
        let z = (b - 0.5) * 26.0 + (t * 0.6 + a * 6.0).cos() * 0.9;
        let at = scale(0.3, 0.3, 0.3) * turn((t * 1.3).sin() * 70.0, a * 360.0 + t * 40.0, b * 360.0) * shift([x, 11.0 - down, z]);
        (k as usize % PETALS.len(), at, down.min(high - down).min(1.0))
    })
}

/* ---------- animals ---------- */

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Head,
    Body,
    /// Swings with the first (1) or the second (-1) half of a step.
    Leg(f32),
    Still,
}
/// Numbers as in the game's own models: texture corner, corner and size in pixels with y down, and how far it grows.
struct Cube([u8; 2], [f32; 3], [u8; 3], f32);
struct Part {
    role: Role,
    at: V3,
    /// The second picture, such as a sheep's wool.
    over: bool,
    cubes: &'static [Cube],
}
const fn part(role: Role, at: V3, cubes: &'static [Cube]) -> Part {
    Part { role, at, over: false, cubes }
}
const fn over(role: Role, at: V3, cubes: &'static [Cube]) -> Part {
    Part { role, at, over: true, cubes }
}
use Role::*;
const PIG_LEG: &[Cube] = &[Cube([0, 16], [-2.0, 0.0, -2.0], [4, 6, 4], 0.0)];
const LONG_LEG: &[Cube] = &[Cube([0, 16], [-2.0, 0.0, -2.0], [4, 12, 4], 0.0)];
const WOOL_LEG: &[Cube] = &[Cube([0, 16], [-2.0, 0.0, -2.0], [4, 6, 4], 0.5)];
const BIRD_LEG: &[Cube] = &[Cube([26, 0], [-1.0, 0.0, -3.0], [3, 5, 3], 0.0)];
const PIG: &[Part] = &[
    part(Head, [0.0, 12.0, -6.0], &[Cube([0, 0], [-4.0, -4.0, -8.0], [8, 8, 8], 0.0), Cube([16, 16], [-2.0, 0.0, -9.0], [4, 3, 1], 0.0)]),
    part(Body, [0.0, 11.0, 2.0], &[Cube([28, 8], [-5.0, -10.0, -7.0], [10, 16, 8], 0.0)]),
    part(Leg(1.0), [-3.0, 18.0, 7.0], PIG_LEG),
    part(Leg(-1.0), [3.0, 18.0, 7.0], PIG_LEG),
    part(Leg(-1.0), [-3.0, 18.0, -5.0], PIG_LEG),
    part(Leg(1.0), [3.0, 18.0, -5.0], PIG_LEG),
];
const COW: &[Part] = &[
    part(Head, [0.0, 4.0, -8.0], &[
        Cube([0, 0], [-4.0, -4.0, -6.0], [8, 8, 6], 0.0),
        Cube([1, 33], [-3.0, 1.0, -7.0], [6, 3, 1], 0.0),
        Cube([22, 0], [-5.0, -5.0, -5.0], [1, 3, 1], 0.0),
        Cube([22, 0], [4.0, -5.0, -5.0], [1, 3, 1], 0.0),
    ]),
    part(Body, [0.0, 5.0, 2.0], &[Cube([18, 4], [-6.0, -10.0, -7.0], [12, 18, 10], 0.0), Cube([52, 0], [-2.0, 2.0, -8.0], [4, 6, 1], 0.0)]),
    part(Leg(1.0), [-4.0, 12.0, 7.0], LONG_LEG),
    part(Leg(-1.0), [4.0, 12.0, 7.0], LONG_LEG),
    part(Leg(-1.0), [-4.0, 12.0, -5.0], LONG_LEG),
    part(Leg(1.0), [4.0, 12.0, -5.0], LONG_LEG),
];
const SHEEP: &[Part] = &[
    part(Head, [0.0, 6.0, -8.0], &[Cube([0, 0], [-3.0, -4.0, -6.0], [6, 6, 8], 0.0)]),
    part(Body, [0.0, 5.0, 2.0], &[Cube([28, 8], [-4.0, -10.0, -7.0], [8, 16, 6], 0.0)]),
    part(Leg(1.0), [-3.0, 12.0, 7.0], LONG_LEG),
    part(Leg(-1.0), [3.0, 12.0, 7.0], LONG_LEG),
    part(Leg(-1.0), [-3.0, 12.0, -5.0], LONG_LEG),
    part(Leg(1.0), [3.0, 12.0, -5.0], LONG_LEG),
    over(Head, [0.0, 6.0, -8.0], &[Cube([0, 0], [-3.0, -4.0, -4.0], [6, 6, 6], 0.6)]),
    over(Body, [0.0, 5.0, 2.0], &[Cube([28, 8], [-4.0, -10.0, -7.0], [8, 16, 6], 1.75)]),
    over(Leg(1.0), [-3.0, 12.0, 7.0], WOOL_LEG),
    over(Leg(-1.0), [3.0, 12.0, 7.0], WOOL_LEG),
    over(Leg(-1.0), [-3.0, 12.0, -5.0], WOOL_LEG),
    over(Leg(1.0), [3.0, 12.0, -5.0], WOOL_LEG),
];
const CHICKEN: &[Part] = &[
    part(Head, [0.0, 15.0, -4.0], &[
        Cube([0, 0], [-2.0, -6.0, -2.0], [4, 6, 3], 0.0),
        Cube([14, 0], [-2.0, -4.0, -4.0], [4, 2, 2], 0.0),
        Cube([14, 4], [-1.0, -2.0, -3.0], [2, 2, 2], 0.0),
    ]),
    part(Body, [0.0, 16.0, 0.0], &[Cube([0, 9], [-3.0, -4.0, -3.0], [6, 8, 6], 0.0)]),
    part(Leg(1.0), [-2.0, 19.0, 1.0], BIRD_LEG),
    part(Leg(-1.0), [1.0, 19.0, 1.0], BIRD_LEG),
    part(Still, [-4.0, 13.0, 0.0], &[Cube([24, 13], [0.0, 0.0, -3.0], [1, 4, 6], 0.0)]),
    part(Still, [4.0, 13.0, 0.0], &[Cube([24, 13], [-1.0, 0.0, -3.0], [1, 4, 6], 0.0)]),
];
const TURTLE: &[Part] = &[
    part(Head, [0.0, 19.0, -10.0], &[Cube([3, 0], [-3.0, -1.0, -3.0], [6, 5, 6], 0.0)]),
    part(Body, [0.0, 11.0, -10.0], &[Cube([7, 37], [-9.5, 3.0, -10.0], [19, 20, 6], 0.0), Cube([31, 1], [-5.5, 3.0, -13.0], [11, 18, 3], 0.0)]),
    part(Still, [-3.5, 22.0, 11.0], &[Cube([1, 23], [-2.0, 0.0, 0.0], [4, 1, 10], 0.0)]),
    part(Still, [3.5, 22.0, 11.0], &[Cube([1, 12], [-2.0, 0.0, 0.0], [4, 1, 10], 0.0)]),
    part(Still, [-5.0, 21.0, -4.0], &[Cube([27, 30], [-13.0, 0.0, -2.0], [13, 1, 5], 0.0)]),
    part(Still, [5.0, 21.0, -4.0], &[Cube([27, 24], [0.0, 0.0, -2.0], [13, 1, 5], 0.0)]),
];
pub struct Animal {
    parts: &'static [Part],
    pub skin: &'static str,
    pub wool: Option<&'static str>,
    /// The size its texture was drawn for. A sharper texture pack keeps the proportions.
    pub sheet: [f32; 2],
    pace: f32,
}
const fn animal(parts: &'static [Part], skin: &'static str, sheet: [f32; 2], pace: f32) -> Animal {
    Animal { parts, skin, wool: None, sheet, pace }
}
const WOOLLY: Animal = Animal { wool: Some("entity/sheep/sheep_wool"), ..animal(SHEEP, "entity/sheep/sheep", [64.0, 32.0], 0.9) };
const BIRD: Animal = animal(CHICKEN, "entity/chicken/chicken_temperate", [64.0, 32.0], 1.2);
const PINK: Animal = animal(PIG, "entity/pig/pig_temperate", [64.0, 64.0], 1.0);
const SHELL: Animal = animal(TURTLE, "entity/turtle/turtle", [128.0, 64.0], 0.35);
const FOREST: &[Animal] = &[animal(COW, "entity/cow/cow_temperate", [64.0, 64.0], 0.9), PINK, WOOLLY, BIRD];
const CHERRY: &[Animal] = &[WOOLLY, PINK, WOOLLY];
const SNOW: &[Animal] = &[animal(COW, "entity/cow/cow_cold", [64.0, 64.0], 0.8), WOOLLY, animal(CHICKEN, "entity/chicken/chicken_cold", [64.0, 32.0], 1.2)];
const DESERT: &[Animal] = &[animal(CHICKEN, "entity/chicken/chicken_warm", [64.0, 32.0], 1.2), animal(PIG, "entity/pig/pig_warm", [64.0, 64.0], 1.0)];
const REEF: &[Animal] = &[SHELL, BIRD, SHELL];
pub fn animals(biome: &str) -> &'static [Animal] {
    match biome {
        "forest" => FOREST,
        "cherry" => CHERRY,
        "snow" => SNOW,
        "desert" => DESERT,
        "reef" => REEF,
        _ => &[], // nothing lives in the deep dark that you would want to meet
    }
}
impl Animal {
    /// One mesh for each part, and whether it wears the second picture.
    pub fn meshes(&self) -> Vec<(Mesh, bool)> {
        self.parts
            .iter()
            .map(|p| {
                let mut m = Mesh::default();
                for Cube(uv, [x, y, z], [w, h, d], grow) in p.cubes {
                    // The game's models have y down and look along -z. Ours have y up and look along +z.
                    m.shell(*uv, [*x, -(y + *h as f32), -(z + *d as f32)], [*w, *h, *d], *grow);
                }
                (m, p.over)
            })
            .collect()
    }
}

struct Beast {
    kind: &'static Animal,
    from: [i32; 2],
    to: [i32; 2],
    /// How far from one block to the next, or how long it still stands about if they are the same.
    t: f32,
    face: f32,
    stride: f32,
    seed: u32,
}
/// The animals of one island.
pub struct Herd {
    ground: Ground,
    keep_off: [i32; 2],
    beasts: Vec<Beast>,
    clock: f32,
}
impl Herd {
    pub fn new(biome: &str, ground: Ground, spawn: Option<[i32; 3]>) -> Herd {
        let mut h = Herd { ground, keep_off: spawn.map_or([0, 0], |s| [s[0], s[2]]), beasts: vec![], clock: 0.0 };
        for (n, kind) in animals(biome).iter().enumerate() {
            let n = n as u32;
            // The first free block that is neither on the edge nor beside the player.
            let place = (0..400).map(|k| [0, 1].map(|c| (share(n * 5000 + k * 2 + c + 77) * 21.0) as i32 - 10)).find(|&at| h.free(at) && h.steps(at).count() >= 3);
            if let Some(at) = place {
                h.beasts.push(Beast { kind, from: at, to: at, t: 1.0 + share(n + 5) * 4.0, face: share(n + 9) * 360.0, stride: 0.0, seed: n * 7919 + 1 });
            }
        }
        h
    }
    fn free(&self, at: [i32; 2]) -> bool {
        let far = |c: [i32; 2], n: i32| (at[0] - c[0]).abs().max((at[1] - c[1]).abs()) > n;
        // The portal is built there, and the player walks to it.
        self.ground.at(at).is_some() && far(self.keep_off, 1) && far([1, -2], 3) && self.beasts.iter().all(|b| far(b.from, 1) && far(b.to, 1))
    }
    fn steps(&self, from: [i32; 2]) -> impl Iterator<Item = [i32; 2]> + '_ {
        let y = self.ground.at(from);
        [[1, 0], [0, 1], [-1, 0], [0, -1]].into_iter().map(move |d| [from[0] + d[0], from[1] + d[1]]).filter(move |&n| matches!((self.ground.at(n), y), (Some(a), Some(b)) if (a - b).abs() <= 1))
    }
    pub fn step(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.1);
        self.clock += dt;
        for n in 0..self.beasts.len() {
            let b = &mut self.beasts[n];
            let walking = b.from != b.to;
            b.t += if walking { dt * b.kind.pace } else { -dt };
            b.stride += ((walking as i32 as f32) - b.stride) * (dt * 8.0).min(1.0);
            if walking {
                let want = ((b.to[0] - b.from[0]) as f32).atan2((b.to[1] - b.from[1]) as f32).to_degrees();
                b.face += ((want - b.face + 540.0).rem_euclid(360.0) - 180.0) * (dt * 6.0).min(1.0);
            }
            if walking && b.t < 1.0 || !walking && b.t > 0.0 {
                continue;
            }
            // Arrived, or rested enough: on straight ahead, another way, or a rest.
            let ahead = [b.to[0] * 2 - b.from[0], b.to[1] * 2 - b.from[1]];
            let (at, seed) = (b.to, b.seed.wrapping_add(1));
            (b.from, b.t, b.seed) = (at, 0.0, seed);
            let me = self.beasts.remove(n);
            let ways: Vec<_> = self.steps(at).filter(|&w| self.free(w)).collect();
            self.beasts.insert(n, me);
            let b = &mut self.beasts[n];
            let luck = share(seed);
            if walking && luck < 0.35 || ways.is_empty() {
                b.t = 2.0 + luck * 20.0;
            } else {
                b.to = if walking && luck < 0.8 && ways.contains(&ahead) { ahead } else { ways[spread(seed + 31) as usize % ways.len()] };
            }
        }
    }
    /// Every part of every animal in `self.kinds()` order: which animal, which part, and where.
    pub fn parts(&self, ring: [f32; 4]) -> Vec<(&'static Animal, usize, M4)> {
        let mut out = vec![];
        for (n, b) in self.beasts.iter().enumerate() {
            let k = if b.from == b.to { 0.0 } else { b.t.clamp(0.0, 1.0) };
            let [a, c] = [b.from, b.to].map(|p| self.ground.at(p).unwrap_or(0) as f32);
            let [x, z] = [0, 1].map(|i| b.from[i] as f32 + (b.to[i] - b.from[i]) as f32 * k + 0.5);
            // They come and go with the ring that moves the ground under them.
            let far = (x - 0.5).hypot(z - 0.5) + a.max(0.0) * 0.5 + 3.0;
            let here = ((ring[0] - far) / 4.5).clamp(0.0, 1.0) * (1.0 - ((ring[1] - far + 3.0) / 3.0).clamp(0.0, 1.0));
            if here <= 0.01 {
                continue;
            }
            // Up or down a block with a small hop.
            let hop = if a == c { 0.0 } else { (k * std::f32::consts::PI).sin() * 0.35 };
            let e = ((k - 0.25) * 2.0).clamp(0.0, 1.0);
            let y = a + (c - a) * e * e * (3.0 - 2.0 * e) + hop;
            let root = scale(here, here, here) * turn(0.0, b.face, 0.0) * shift([x, y, z]);
            let t = self.clock + n as f32 * 3.7;
            let swing = (t * 8.0 * b.kind.pace).sin() * 32.0 * b.stride;
            // Between steps it lowers its head to graze, or looks around.
            let graze = ((t * 0.31).sin() * 3.0 - 1.6).clamp(0.0, 1.0) * (1.0 - b.stride);
            for (i, p) in b.kind.parts.iter().enumerate() {
                let bend = match p.role {
                    Head => turn(graze * 38.0 + (t * 1.3).sin() * 2.0, (t * 0.43).sin() * 24.0 * (1.0 - graze) * (1.0 - b.stride), 0.0),
                    Body => turn(90.0, 0.0, 0.0),
                    Leg(way) => turn(swing * way, 0.0, 0.0),
                    Still => shift([0.0; 3]),
                };
                const PX: f32 = 1.0 / 16.0;
                out.push((b.kind, i, scale(PX, PX, PX) * bend * shift([p.at[0] * PX, (24.0 - p.at[1]) * PX, -p.at[2] * PX]) * root));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn animals_stay_on_the_ground_and_out_of_the_way() {
        for biome in ["forest", "cherry", "snow", "desert", "reef"] {
            let i = island(biome, &mut Tiles::default());
            let mut h = Herd::new(biome, i.ground, None);
            assert_eq!(h.beasts.len(), animals(biome).len(), "{biome}");
            let start: Vec<_> = h.beasts.iter().map(|b| b.from).collect();
            for _ in 0..20_000 {
                h.step(0.05);
                for b in &h.beasts {
                    let (a, c) = (h.ground.at(b.from).unwrap(), h.ground.at(b.to).unwrap());
                    assert!((a - c).abs() <= 1 && b.to != [0, 0] && b.to != [1, -3], "{biome} {:?}", b.to);
                }
            }
            assert!(h.beasts.iter().zip(start).any(|(b, s)| b.from != s), "{biome} never moved");
        }
    }
    #[test]
    fn weather_fits_the_island_and_the_season() {
        assert_eq!(weather("snow", (7, 1, 12)), Some(Fall::Snow));
        assert_eq!(weather("cherry", (1, 1, 1)), Some(Fall::Petals));
        let of = |biome: &str, month| (1..29).flat_map(|d| (0..24).map(move |h| (month, d, h))).filter_map(|t| weather(biome, t)).collect::<Vec<_>>();
        assert!(of("desert", 12).is_empty());
        let (winter, summer) = (of("forest", 12), of("forest", 7));
        assert!(winter.len() > 200 && winter.iter().all(|f| *f == Fall::Snow));
        assert!((60..220).contains(&summer.len()) && summer.iter().all(|f| *f == Fall::Rain), "{}", summer.len());
    }
}
