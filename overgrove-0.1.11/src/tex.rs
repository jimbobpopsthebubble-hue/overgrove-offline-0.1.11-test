//! Minecraft's own textures, read from the player's copy of the game. Overgrove never ships them.
use std::{fs, io::Read, path::Path};

#[derive(Clone, Default)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>, // RGBA
}

pub fn decode(bytes: &[u8]) -> Option<Image> {
    let mut d = png::Decoder::new(std::io::Cursor::new(bytes));
    d.set_transformations(png::Transformations::normalize_to_color8());
    d.set_limits(png::Limits { bytes: 32 << 20 });
    let mut r = d.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let i = r.next_frame(&mut buf).ok()?;
    let px = match i.color_type {
        png::ColorType::Rgba => buf[..i.buffer_size()].to_vec(),
        png::ColorType::Rgb => buf[..i.buffer_size()].chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::Grayscale => buf[..i.buffer_size()].iter().flat_map(|&c| [c, c, c, 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf[..i.buffer_size()].chunks(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        _ => return None,
    };
    Some(Image { w: i.width, h: i.height, px })
}
pub fn encode(i: &Image) -> Vec<u8> {
    let mut out = vec![];
    let mut e = png::Encoder::new(&mut out, i.w, i.h);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    // Writing to memory cannot fail.
    e.write_header().and_then(|mut w| w.write_image_data(&i.px)).unwrap();
    out
}
/// Redraws both arms for the other width: the front and back lose their last column, or repeat it.
pub fn arms(i: &mut Image, slim: bool) {
    let old = i.px.clone();
    let get = |x: usize, y: usize| -> [u8; 4] { let k = (y * 64 + x) * 4; old[k..k + 4].try_into().unwrap() };
    for (u, v) in [(40, 16), (40, 32), (32, 48), (48, 48)] {
        let (from, to) = if slim { (4, 3) } else { (3, 4) };
        let mut put = |x: usize, y: usize, c: [u8; 4]| { let k = (y * 64 + x) * 4; i.px[k..k + 4].copy_from_slice(&c) };
        for y in 0..16 {
            for x in 0..16 {
                put(u + x, v + y, [0; 4]);
            }
        }
        // Each face: where it starts in the old and the new layout, how wide, and its rows.
        let wide = |x: usize| x.min(from - 1);
        for y in 0..4 {
            for x in 0..to {
                put(u + 4 + x, v + y, get(u + 4 + wide(x), v + y));
                put(u + 4 + to + x, v + y, get(u + 4 + from + wide(x), v + y));
            }
        }
        for y in 4..16 {
            for x in 0..4 {
                put(u + x, v + y, get(u + x, v + y));
                put(u + 4 + to + x, v + y, get(u + 4 + from + x, v + y));
            }
            for x in 0..to {
                put(u + 4 + x, v + y, get(u + 4 + wide(x), v + y));
                put(u + 8 + to + x, v + y, get(u + 8 + from + wide(x), v + y));
            }
        }
    }
}
pub fn load(dir: &Path, name: &str) -> Option<Image> {
    // A player's own skin is stored by its full path.
    let p = if Path::new(name).is_absolute() { name.into() } else { dir.join(format!("{name}.png")) };
    decode(&fs::read(p).ok()?)
}

/// Old skins are half as tall; their left limbs are the right ones mirrored.
pub fn skin(dir: &Path, name: &str) -> Option<Image> {
    let mut i = load(dir, name)?;
    if i.w != 64 || (i.h != 64 && i.h != 32) {
        return None;
    }
    // Skins from before see-through pixels existed have a solid hat; the game takes that for no hat.
    let hat = |k: usize| k % 64 >= 32 && k < 64 * 16;
    if i.h == 32 && (0..64 * 16).filter(|&k| hat(k)).all(|k| i.px[k * 4 + 3] > 127) {
        (0..64 * 16).filter(|&k| hat(k)).for_each(|k| i.px[k * 4 + 3] = 0);
    }
    if i.h == 64 {
        return Some(i);
    }
    let mut o = Image { w: 64, h: 64, px: i.px.clone() };
    o.px.resize(64 * 64 * 4, 0);
    let mut limb = |sx: usize, dx: usize, dy: usize| {
        // top and bottom, then the four sides, each flipped left to right
        for (x, y, w, h, tx) in [(4, 0, 4, 4, 4), (8, 0, 4, 4, 8), (0, 4, 4, 12, 8), (4, 4, 4, 12, 4), (8, 4, 4, 12, 0), (12, 4, 4, 12, 12)] {
            for v in 0..h {
                for u in 0..w {
                    let (s, d) = (((16 + y + v) * 64 + sx + x + u) * 4, ((dy + y + v) * 64 + dx + tx + w - 1 - u) * 4);
                    let c: [u8; 4] = i.px[s..s + 4].try_into().unwrap();
                    o.px[d..d + 4].copy_from_slice(&c);
                }
            }
        }
    };
    limb(0, 16, 48);
    limb(40, 32, 48);
    Some(o)
}
/// Skins drawn for slim arms leave the fourth arm column empty.
pub fn is_slim(i: &Image) -> bool {
    i.px.get((20 * 64 + 54) * 4 + 3) == Some(&0)
}

/// One 16x16 block texture. "name@rrggbb" carries a biome tint.
pub fn tile(dir: &Path, key: &str) -> Image {
    let (name, tint) = key.split_once('@').map_or((key, None), |(n, c)| (n, u32::from_str_radix(c, 16).ok()));
    let square = |n: &str| {
        let i = load(dir, &format!("block/{n}"))?;
        // first frame of an animation, and texture packs larger than 16 px
        let mut o = Vec::with_capacity(1024);
        for y in 0..16 {
            for x in 0..16 {
                let k = ((y * i.w / 16 * i.w + x * i.w / 16) * 4) as usize;
                o.extend(i.px.get(k..k + 4)?);
            }
        }
        Some(o)
    };
    let paint = |px: &mut [u8]| {
        if let Some(c) = tint {
            let c = [c >> 16 & 255, c >> 8 & 255, c & 255];
            for p in px.chunks_mut(4) {
                for k in 0..3 {
                    p[k] = (p[k] as u32 * c[k] / 255) as u8;
                }
            }
        }
    };
    let mut px = square(name).unwrap_or_else(|| [150u8, 156, 150, 255].repeat(256));
    if name == "grass_block_side" {
        if let Some(mut over) = square("grass_block_side_overlay") {
            paint(&mut over);
            for (p, o) in px.chunks_mut(4).zip(over.chunks(4)) {
                if o[3] > 0 {
                    p.copy_from_slice(o);
                }
            }
        }
    } else {
        paint(&mut px);
    }
    // See-through texels take the average colour, so nothing dark leaks into the smaller copies.
    let (mut sum, mut n) = ([0u32; 3], 0);
    for p in px.chunks(4).filter(|p| p[3] > 127) {
        (0..3).for_each(|k| sum[k] += p[k] as u32);
        n += 1;
    }
    if n > 0 {
        for p in px.chunks_mut(4).filter(|p| p[3] <= 127) {
            (0..3).for_each(|k| p[k] = (sum[k] / n) as u8);
        }
    }
    Image { w: 16, h: 16, px }
}
/// 16, 8, 4, 2, 1. Leaves and plants keep their share of solid texels, so they don't thin out far away.
pub fn mips(i: &Image) -> Vec<Vec<u8>> {
    let mut out = vec![i.px.clone()];
    let mut w = 16;
    while w > 1 {
        let (last, h) = (out.last().unwrap(), w / 2);
        let mut m = Vec::with_capacity(h * h * 4);
        for y in 0..h {
            for x in 0..h {
                for k in 0..4 {
                    let at = |x: usize, y: usize| last[(y * w + x) * 4 + k] as u32;
                    let v = (at(2 * x, 2 * y) + at(2 * x + 1, 2 * y) + at(2 * x, 2 * y + 1) + at(2 * x + 1, 2 * y + 1)) / 4;
                    m.push(if k == 3 { (v * 5 / 4).min(255) } else { v } as u8);
                }
            }
        }
        out.push(m);
        w = h;
    }
    out
}

/// The few textures the window needs, copied out of the official client file once.
pub fn extract(jar: &Path, dir: &Path) -> Result<(), String> {
    let e = |_| "Minecraft's texture file could not be read".to_string();
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(fs::File::open(jar).map_err(|e| e.to_string())?)).map_err(|e| e.to_string())?;
    const ROOT: &str = "assets/minecraft/textures/";
    let names: Vec<String> = z.file_names().filter_map(|n| n.ok().map(|n| n.into_owned())).collect();
    for n in names {
        let Some(short) = n.strip_prefix(ROOT) else { continue };
        let wanted = short.starts_with("entity/player/") || short.starts_with("block/") || short.starts_with("environment/") || short.starts_with("particle/cherry_") || short == "item/flint_and_steel.png"
            || ["pig", "cow", "sheep", "chicken", "turtle", "minecart"].iter().any(|a| short.starts_with(&format!("entity/{a}/")));
        if !wanted || !short.ends_with(".png") || short.contains("..") {
            continue;
        }
        let mut b = Vec::new();
        z.by_name(&n).map_err(|e| e.to_string())?.read_to_end(&mut b).map_err(e)?;
        let p = dir.join(short);
        fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        fs::write(p, b).map_err(|e| e.to_string())?;
    }
    fs::write(dir.join("ready"), "").map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_solid_hat_on_an_old_skin_is_no_hat() {
        let d = std::env::temp_dir().join(format!("overgrove-hat-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let mut old = Image { w: 64, h: 32, px: [9, 9, 9, 255].repeat(64 * 32) };
        fs::write(d.join("solid.png"), encode(&old)).unwrap();
        old.px[(8 * 64 + 40) * 4 + 3] = 0;
        fs::write(d.join("cut.png"), encode(&old)).unwrap();
        let alpha = |n: &str, x: usize, y: usize| skin(&d, n).unwrap().px[(y * 64 + x) * 4 + 3];
        assert_eq!((alpha("solid", 41, 8), alpha("solid", 8, 8), alpha("cut", 41, 8)), (0, 255, 255));
        fs::remove_dir_all(&d).unwrap();
    }
}
