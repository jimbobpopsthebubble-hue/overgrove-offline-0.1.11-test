//! Pure-Rust gzip/DEFLATE + NBT + `.schem` / `.litematic` / `.schematic` island importer.
use crate::world::{IslandEdit, IslandFile};
use std::{collections::HashMap, path::Path};

/// Far more than an island holds; past this a file is broken, or made to fill the memory.
const MOST_BYTES: usize = 128 << 20;
const MOST_BLOCKS: usize = 4_000_000;
type Blocks = Vec<(i32, i32, i32, String)>;

/// Width, height and length, or a plain refusal: nothing below may divide by zero or count past the end.
fn sizes(w: i32, h: i32, l: i32) -> Result<(usize, usize, usize), String> {
    let ok = |n: i32| (1..=u16::MAX as i32).contains(&n);
    if ok(w) && ok(h) && ok(l) { Ok((w as usize, h as usize, l as usize)) } else { Err("That schematic is damaged: its size makes no sense.".into()) }
}
fn put(out: &mut Blocks, x: i32, y: i32, z: i32, block: &str) -> Result<(), String> {
    if out.len() >= MOST_BLOCKS {
        return Err("That schematic is too big for an island.".into());
    }
    out.push((x, y, z, block.to_string()));
    Ok(())
}

/* ---------- RFC 1951 / 1952 gzip + DEFLATE ---------- */

struct BitReader<'a> {
    data: &'a [u8],
    byte: usize,
    bit: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, byte: 0, bit: 0 }
    }

    fn read_bits(&mut self, n: u8) -> Result<u32, String> {
        let mut out = 0u32;
        for i in 0..n {
            if self.byte >= self.data.len() {
                return Err("Unexpected end of compressed schematic data.".into());
            }
            let b = ((self.data[self.byte] >> self.bit) & 1) as u32;
            out |= b << i;
            self.bit += 1;
            if self.bit == 8 {
                self.bit = 0;
                self.byte += 1;
            }
        }
        Ok(out)
    }

    fn align_byte(&mut self) {
        if self.bit != 0 {
            self.bit = 0;
            self.byte += 1;
        }
    }

    fn read_u16_le(&mut self) -> Result<u16, String> {
        self.align_byte();
        if self.byte + 2 > self.data.len() {
            return Err("Unexpected end of compressed block.".into());
        }
        let v = u16::from_le_bytes([self.data[self.byte], self.data[self.byte + 1]]);
        self.byte += 2;
        Ok(v)
    }

    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], String> {
        self.align_byte();
        if self.byte + len > self.data.len() {
            return Err("Unexpected end of stored block.".into());
        }
        let s = &self.data[self.byte..self.byte + len];
        self.byte += len;
        Ok(s)
    }
}

struct HuffTable {
    max_bits: usize,
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl HuffTable {
    fn from_lengths(lengths: &[u8]) -> Result<Self, String> {
        let mut counts = [0u16; 16];
        let mut max_bits = 0usize;
        for &l in lengths {
            if l > 15 {
                return Err("Invalid Huffman code length.".into());
            }
            if l > 0 {
                counts[l as usize] += 1;
                max_bits = max_bits.max(l as usize);
            }
        }
        let mut offsets = [0u16; 16];
        let mut total = 0u16;
        for b in 1..=15 {
            offsets[b] = total;
            total += counts[b];
        }
        let mut symbols = vec![0u16; total as usize];
        for (sym, &l) in lengths.iter().enumerate() {
            if l > 0 {
                let idx = offsets[l as usize] as usize;
                offsets[l as usize] += 1;
                symbols[idx] = sym as u16;
            }
        }
        Ok(Self { max_bits, counts, symbols })
    }

    fn decode(&self, br: &mut BitReader) -> Result<u16, String> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0i32;
        for len in 1..=self.max_bits {
            code |= br.read_bits(1)? as i32;
            let count = self.counts[len] as i32;
            if code - count < first {
                return Ok(self.symbols[(index + (code - first)) as usize]);
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        Err("Corrupt Huffman stream in schematic.".into())
    }
}

fn inflate_raw(data: &[u8]) -> Result<Vec<u8>, String> {
    const LEN_BASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
    const LEN_EXTRA: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
    const DIST_BASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
    const DIST_EXTRA: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
    const CL_ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

    let mut br = BitReader::new(data);
    let mut out = Vec::new();
    loop {
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)?;
        match btype {
            0 => {
                let len = br.read_u16_le()?;
                let nlen = br.read_u16_le()?;
                if len ^ nlen != 0xffff {
                    return Err("Corrupt stored DEFLATE block.".into());
                }
                out.extend_from_slice(br.read_bytes(len as usize)?);
            }
            1 | 2 => {
                let (lit_tbl, dist_tbl) = if btype == 1 {
                    let mut lit_lens = vec![0u8; 288];
                    for (i, l) in lit_lens.iter_mut().enumerate() {
                        *l = if i <= 143 { 8 } else if i <= 255 { 9 } else if i <= 279 { 7 } else { 8 };
                    }
                    let dist_lens = vec![5u8; 32];
                    (HuffTable::from_lengths(&lit_lens)?, HuffTable::from_lengths(&dist_lens)?)
                } else {
                    let hlit = br.read_bits(5)? as usize + 257;
                    let hdist = br.read_bits(5)? as usize + 1;
                    let hclen = br.read_bits(4)? as usize + 4;
                    let mut cl_lens = [0u8; 19];
                    for i in 0..hclen {
                        cl_lens[CL_ORDER[i]] = br.read_bits(3)? as u8;
                    }
                    let cl_tbl = HuffTable::from_lengths(&cl_lens)?;
                    let mut all_lens = Vec::with_capacity(hlit + hdist);
                    while all_lens.len() < hlit + hdist {
                        let sym = cl_tbl.decode(&mut br)?;
                        match sym {
                            0..=15 => all_lens.push(sym as u8),
                            16 => {
                                let prev = *all_lens.last().ok_or("Invalid repeat code in schematic.")?;
                                let rep = br.read_bits(2)? as usize + 3;
                                all_lens.resize(all_lens.len() + rep, prev);
                            }
                            17 => {
                                let rep = br.read_bits(3)? as usize + 3;
                                all_lens.resize(all_lens.len() + rep, 0);
                            }
                            18 => {
                                let rep = br.read_bits(7)? as usize + 11;
                                all_lens.resize(all_lens.len() + rep, 0);
                            }
                            _ => return Err("Invalid code-length symbol.".into()),
                        }
                    }
                    (HuffTable::from_lengths(&all_lens[..hlit])?, HuffTable::from_lengths(&all_lens[hlit..hlit + hdist])?)
                };
                loop {
                    if out.len() > MOST_BYTES {
                        return Err("That schematic is too big for an island.".into());
                    }
                    let sym = lit_tbl.decode(&mut br)?;
                    if sym < 256 {
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let lidx = (sym - 257) as usize;
                        if lidx >= LEN_BASE.len() {
                            return Err("Invalid length symbol in schematic.".into());
                        }
                        let len = LEN_BASE[lidx] as usize + br.read_bits(LEN_EXTRA[lidx])? as usize;
                        let didx = dist_tbl.decode(&mut br)? as usize;
                        if didx >= DIST_BASE.len() {
                            return Err("Invalid distance symbol in schematic.".into());
                        }
                        let dist = DIST_BASE[didx] as usize + br.read_bits(DIST_EXTRA[didx])? as usize;
                        if dist == 0 || dist > out.len() {
                            return Err("Invalid back-reference in schematic.".into());
                        }
                        for _ in 0..len {
                            let b = out[out.len() - dist];
                            out.push(b);
                        }
                    }
                }
            }
            _ => return Err("Unsupported DEFLATE block type.".into()),
        }
        if bfinal == 1 {
            break;
        }
    }
    Ok(out)
}

pub fn maybe_gunzip(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < 10 || data[0] != 0x1f || data[1] != 0x8b {
        return Ok(data.to_vec());
    }
    if data[2] != 8 {
        return Err("Unsupported gzip compression method.".into());
    }
    let flg = data[3];
    let mut i = 10usize;
    if flg & 0x04 != 0 {
        if i + 2 > data.len() {
            return Err("Corrupt gzip extra header.".into());
        }
        let xlen = u16::from_le_bytes([data[i], data[i + 1]]) as usize;
        i += 2 + xlen;
    }
    for bit in [0x08u8, 0x10] {
        if flg & bit != 0 {
            while i < data.len() && data[i] != 0 {
                i += 1;
            }
            i += 1;
        }
    }
    if flg & 0x02 != 0 {
        i += 2;
    }
    if i >= data.len() {
        return Err("Truncated gzip header.".into());
    }
    inflate_raw(&data[i..data.len().saturating_sub(8)])
}

/* ---------- Big-endian NBT parser ---------- */

#[allow(dead_code)]
#[derive(Clone, Debug)]
enum Nbt {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<u8>),
    String(String),
    List(Vec<Nbt>),
    Compound(HashMap<String, Nbt>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl Nbt {
    fn as_i32(&self) -> Option<i32> {
        match self {
            Nbt::Byte(v) => Some(*v as i32),
            Nbt::Short(v) => Some(*v as i32),
            Nbt::Int(v) => Some(*v),
            Nbt::Long(v) => Some(*v as i32),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Nbt::String(s) => Some(s),
            _ => None,
        }
    }
    fn as_compound(&self) -> Option<&HashMap<String, Nbt>> {
        match self {
            Nbt::Compound(m) => Some(m),
            _ => None,
        }
    }
    fn as_list(&self) -> Option<&[Nbt]> {
        match self {
            Nbt::List(l) => Some(l),
            _ => None,
        }
    }
}

struct NbtReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> NbtReader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.pos + n > self.data.len() {
            return Err("Unexpected end of NBT data.".into());
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn i16(&mut self) -> Result<i16, String> {
        Ok(i16::from_be_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn i64(&mut self) -> Result<i64, String> {
        Ok(i64::from_be_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn str(&mut self) -> Result<String, String> {
        let len = self.i16()? as u16 as usize;
        Ok(String::from_utf8_lossy(self.take(len)?).into_owned())
    }
    fn payload(&mut self, tag: u8, depth: usize) -> Result<Nbt, String> {
        if depth > 64 {
            return Err("NBT nesting too deep.".into());
        }
        match tag {
            1 => Ok(Nbt::Byte(self.u8()? as i8)),
            2 => Ok(Nbt::Short(self.i16()?)),
            3 => Ok(Nbt::Int(self.i32()?)),
            4 => Ok(Nbt::Long(self.i64()?)),
            5 => Ok(Nbt::Float(f32::from_be_bytes(self.take(4)?.try_into().unwrap()))),
            6 => Ok(Nbt::Double(f64::from_be_bytes(self.take(8)?.try_into().unwrap()))),
            7 => {
                let len = self.i32()?.max(0) as usize;
                Ok(Nbt::ByteArray(self.take(len)?.to_vec()))
            }
            8 => Ok(Nbt::String(self.str()?)),
            9 => {
                let elem = self.u8()?;
                let len = self.i32()?.max(0) as usize;
                let mut list = Vec::with_capacity(len.min(4096));
                for _ in 0..len {
                    list.push(self.payload(elem, depth + 1)?);
                }
                Ok(Nbt::List(list))
            }
            10 => {
                let mut map = HashMap::new();
                loop {
                    let t = self.u8()?;
                    if t == 0 {
                        break;
                    }
                    let name = self.str()?;
                    let val = self.payload(t, depth + 1)?;
                    map.insert(name, val);
                }
                Ok(Nbt::Compound(map))
            }
            11 => {
                let len = self.i32()?.max(0) as usize;
                let mut v = Vec::with_capacity(len.min(4096));
                for _ in 0..len {
                    v.push(self.i32()?);
                }
                Ok(Nbt::IntArray(v))
            }
            12 => {
                let len = self.i32()?.max(0) as usize;
                let mut v = Vec::with_capacity(len.min(4096));
                for _ in 0..len {
                    v.push(self.i64()?);
                }
                Ok(Nbt::LongArray(v))
            }
            _ => Err(format!("Unknown NBT tag {tag}.")),
        }
    }
}

fn parse_nbt(bytes: &[u8]) -> Result<HashMap<String, Nbt>, String> {
    let mut r = NbtReader { data: bytes, pos: 0 };
    if r.u8()? != 10 {
        return Err("Schematic root is not an NBT compound.".into());
    }
    let _ = r.str()?;
    match r.payload(10, 0)? {
        Nbt::Compound(m) => Ok(m),
        _ => unreachable!(),
    }
}

/* ---------- Block normalization & format decoders ---------- */

fn normalize_block(raw: &str) -> Option<String> {
    let no_ns = raw.strip_prefix("minecraft:").unwrap_or(raw);
    let base = no_ns.split('[').next().unwrap_or(no_ns).trim();
    if base.is_empty() || matches!(base, "air" | "cave_air" | "void_air" | "barrier" | "structure_void" | "light") {
        return None;
    }
    for suffix in ["_stairs", "_slab", "_wall", "_fence", "_fence_gate", "_pressure_plate", "_button"] {
        if let Some(stem) = base.strip_suffix(suffix) {
            let mapped = match stem {
                "oak" | "spruce" | "birch" | "jungle" | "acacia" | "dark_oak" | "mangrove" | "cherry" | "bamboo" | "crimson" | "warped" => format!("{stem}_planks"),
                "stone_brick" => "stone_bricks".into(),
                "deepslate_brick" => "deepslate_bricks".into(),
                "deepslate_tile" => "deepslate_tiles".into(),
                "nether_brick" => "nether_bricks".into(),
                "red_nether_brick" => "red_nether_bricks".into(),
                "mud_brick" => "mud_bricks".into(),
                "brick" => "bricks".into(),
                "quartz" => "quartz_block".into(),
                "prismarine_brick" => "prismarine_bricks".into(),
                other => other.to_string(),
            };
            return Some(mapped);
        }
    }
    Some(base.to_string())
}

fn decode_schem(root: &HashMap<String, Nbt>) -> Result<Blocks, String> {
    let w = root.get("Width").and_then(Nbt::as_i32).ok_or("Missing Width in .schem.")?;
    let h = root.get("Height").and_then(Nbt::as_i32).ok_or("Missing Height in .schem.")?;
    let l = root.get("Length").and_then(Nbt::as_i32).ok_or("Missing Length in .schem.")?;
    let (w, h, l) = sizes(w, h, l)?;
    let blocks_sub = root.get("Blocks").and_then(Nbt::as_compound);
    let palette = blocks_sub.and_then(|b| b.get("Palette")).or_else(|| root.get("Palette")).and_then(Nbt::as_compound).ok_or("Missing Palette in .schem.")?;
    let data = match blocks_sub.and_then(|b| b.get("Data")).or_else(|| root.get("BlockData")) {
        Some(Nbt::ByteArray(b)) => b,
        _ => return Err("Missing BlockData in .schem.".into()),
    };
    let mut rev: HashMap<i32, String> = HashMap::new();
    for (name, val) in palette {
        if let Some(id) = val.as_i32() {
            if let Some(clean) = normalize_block(name) {
                rev.insert(id, clean);
            }
        }
    }
    let mut out = Vec::new();
    let (mut idx, mut pos) = (0usize, 0usize);
    let total = w * h * l;
    while idx < data.len() && pos < total {
        let mut val = 0i32;
        let mut shift = 0u32;
        loop {
            if idx >= data.len() {
                break;
            }
            let b = data[idx];
            idx += 1;
            val |= ((b & 0x7f) as i32) << shift;
            if b & 0x80 == 0 {
                break;
            }
            shift += 7;
            if shift > 28 {
                return Err("That schematic is damaged: a block number is too long.".into());
            }
        }
        if let Some(block) = rev.get(&val) {
            put(&mut out, (pos % w) as i32, (pos / (w * l)) as i32, (pos / w % l) as i32, block)?;
        }
        pos += 1;
    }
    Ok(out)
}

fn decode_litematic(root: &HashMap<String, Nbt>) -> Result<Blocks, String> {
    let regions = root.get("Regions").and_then(Nbt::as_compound).ok_or("Missing Regions in .litematic.")?;
    let mut out = Vec::new();
    for region in regions.values() {
        let Some(rmap) = region.as_compound() else { continue };
        let pos = rmap.get("Position").and_then(Nbt::as_compound);
        let size = rmap.get("Size").and_then(Nbt::as_compound).ok_or("Missing Size in .litematic region.")?;
        let px = pos.and_then(|p| p.get("x")).and_then(Nbt::as_i32).unwrap_or(0);
        let py = pos.and_then(|p| p.get("y")).and_then(Nbt::as_i32).unwrap_or(0);
        let pz = pos.and_then(|p| p.get("z")).and_then(Nbt::as_i32).unwrap_or(0);
        let sx = size.get("x").and_then(Nbt::as_i32).unwrap_or(0);
        let sy = size.get("y").and_then(Nbt::as_i32).unwrap_or(0);
        let sz = size.get("z").and_then(Nbt::as_i32).unwrap_or(0);
        let (ax, ay, az) = sizes(sx.saturating_abs(), sy.saturating_abs(), sz.saturating_abs())?;
        if [px, py, pz].iter().any(|p| p.saturating_abs() > 1 << 25) {
            return Err("That schematic is damaged: its position makes no sense.".into());
        }
        let (ox, oy, oz) = (if sx < 0 { px + sx + 1 } else { px }, if sy < 0 { py + sy + 1 } else { py }, if sz < 0 { pz + sz + 1 } else { pz });
        let palette = rmap.get("BlockStatePalette").and_then(Nbt::as_list).ok_or("Missing BlockStatePalette in .litematic.")?;
        let states = match rmap.get("BlockStates") {
            Some(Nbt::LongArray(l)) => l,
            _ => return Err("Missing BlockStates in .litematic.".into()),
        };
        let pal_names: Vec<Option<String>> = palette.iter().map(|e| e.as_compound().and_then(|m| m.get("Name")).and_then(Nbt::as_str).and_then(normalize_block)).collect();
        let bits = ((palette.len().saturating_sub(1)).max(1).ilog2() as usize + 1).max(2);
        let mask = (1u64 << bits) - 1;
        let total = ax * ay * az;
        for index in 0..total {
            let bit_pos = index * bits;
            let li = bit_pos / 64;
            let bo = bit_pos % 64;
            if li >= states.len() {
                break;
            }
            let mut val = (states[li] as u64) >> bo;
            if bo + bits > 64 && li + 1 < states.len() {
                val |= (states[li + 1] as u64) << (64 - bo);
            }
            let pid = (val & mask) as usize;
            if let Some(Some(block)) = pal_names.get(pid) {
                put(&mut out, ox + (index % ax) as i32, oy + (index / (ax * az)) as i32, oz + (index / ax % az) as i32, block)?;
            }
        }
    }
    Ok(out)
}

fn legacy_block(id: u8) -> Option<&'static str> {
    match id {
        1 => Some("stone"),
        2 => Some("grass_block"),
        3 => Some("dirt"),
        4 => Some("cobblestone"),
        5 => Some("oak_planks"),
        7 => Some("bedrock"),
        8 | 9 => Some("water"),
        12 => Some("sand"),
        13 => Some("gravel"),
        14 => Some("gold_ore"),
        15 => Some("iron_ore"),
        16 => Some("coal_ore"),
        17 => Some("oak_log"),
        18 => Some("oak_leaves"),
        20 => Some("glass"),
        24 => Some("sandstone"),
        35 => Some("white_wool"),
        41 => Some("gold_block"),
        42 => Some("iron_block"),
        45 => Some("bricks"),
        47 => Some("bookshelf"),
        48 => Some("mossy_cobblestone"),
        49 => Some("obsidian"),
        56 => Some("diamond_ore"),
        57 => Some("diamond_block"),
        58 => Some("crafting_table"),
        79 => Some("ice"),
        80 => Some("snow"),
        82 => Some("clay"),
        87 => Some("netherrack"),
        89 => Some("glowstone"),
        98 => Some("stone_bricks"),
        112 => Some("nether_bricks"),
        121 => Some("end_stone"),
        133 => Some("emerald_block"),
        155 => Some("quartz_block"),
        159 | 172 => Some("terracotta"),
        168 => Some("prismarine"),
        169 => Some("sea_lantern"),
        173 => Some("coal_block"),
        _ => None,
    }
}

fn decode_legacy(root: &HashMap<String, Nbt>) -> Result<Blocks, String> {
    let w = root.get("Width").and_then(Nbt::as_i32).ok_or("Missing Width in .schematic.")?;
    let h = root.get("Height").and_then(Nbt::as_i32).ok_or("Missing Height in .schematic.")?;
    let l = root.get("Length").and_then(Nbt::as_i32).ok_or("Missing Length in .schematic.")?;
    let (w, h, l) = sizes(w, h, l)?;
    let blocks = match root.get("Blocks") {
        Some(Nbt::ByteArray(b)) => b,
        _ => return Err("Missing Blocks in .schematic.".into()),
    };
    let mut out = Vec::new();
    for (pos, &b) in blocks.iter().enumerate().take(w * h * l) {
        if let Some(name) = legacy_block(b) {
            put(&mut out, (pos % w) as i32, (pos / (w * l)) as i32, (pos / w % l) as i32, name)?;
        }
    }
    Ok(out)
}

/// Loads a `.schem`, `.litematic`, or `.schematic` file into a custom `IslandFile` (centered & fitted to `[-16..16, -18..16, -16..16]`).
pub fn load_schematic(path: &Path, biome: &str) -> Result<(IslandFile, usize), String> {
    let raw = std::fs::read(path).map_err(|e| format!("Couldn't read {}: {e}", path.display()))?;
    let nbt_bytes = maybe_gunzip(&raw)?;
    let root = parse_nbt(&nbt_bytes)?;
    let blocks = if root.contains_key("Regions") {
        decode_litematic(&root)?
    } else if root.contains_key("BlockData") || root.contains_key("Blocks") && root.get("Blocks").and_then(Nbt::as_compound).is_some() {
        decode_schem(&root)?
    } else {
        decode_legacy(&root)?
    };
    if blocks.is_empty() {
        return Err("That schematic has no solid blocks to place.".into());
    }
    let (mut min_x, mut max_x) = (i32::MAX, i32::MIN);
    let (mut min_y, mut max_y) = (i32::MAX, i32::MIN);
    let (mut min_z, mut max_z) = (i32::MAX, i32::MIN);
    for &(x, y, z, _) in &blocks {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
        min_z = min_z.min(z);
        max_z = max_z.max(z);
    }
    let cx = (min_x + max_x) / 2;
    let cz = (min_z + max_z) / 2;
    let base_y = min_y;
    let mut edits = Vec::new();
    let mut top_candidates: HashMap<(i32, i32), i32> = HashMap::new();
    for (x, y, z, block) in blocks {
        let nx = x - cx;
        let ny = y - base_y - 2;
        let nz = z - cz;
        if nx.abs() > 16 || nz.abs() > 16 || !(-18..=16).contains(&ny) {
            continue;
        }
        top_candidates.entry((nx, nz)).and_modify(|cur| *cur = (*cur).max(ny)).or_insert(ny);
        edits.push(IslandEdit { x: nx, y: ny, z: nz, block });
    }
    if edits.is_empty() {
        return Err("No blocks fit inside the 33x33 island bounds.".into());
    }
    let spawn = top_candidates
        .into_iter()
        .min_by_key(|&((x, z), y)| (x * x + z * z, -y))
        .map(|((x, z), y)| [x, y, z]);
    let count = edits.len();
    Ok((IslandFile { version: 1, biome: biome.into(), replace: true, spawn, edits }, count))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_nbt_str(out: &mut Vec<u8>, s: &str) {
        out.extend_from_slice(&(s.len() as u16).to_be_bytes());
        out.extend_from_slice(s.as_bytes());
    }

    #[test]
    fn nbt_and_schem_decode() {
        let mut nbt = vec![10];
        push_nbt_str(&mut nbt, "");
        nbt.push(2); push_nbt_str(&mut nbt, "Width"); nbt.extend_from_slice(&2i16.to_be_bytes());
        nbt.push(2); push_nbt_str(&mut nbt, "Height"); nbt.extend_from_slice(&1i16.to_be_bytes());
        nbt.push(2); push_nbt_str(&mut nbt, "Length"); nbt.extend_from_slice(&1i16.to_be_bytes());
        nbt.push(10); push_nbt_str(&mut nbt, "Palette");
        nbt.push(3); push_nbt_str(&mut nbt, "minecraft:stone"); nbt.extend_from_slice(&1i32.to_be_bytes());
        nbt.push(0);
        nbt.push(7); push_nbt_str(&mut nbt, "BlockData"); nbt.extend_from_slice(&2i32.to_be_bytes());
        nbt.extend_from_slice(&[1, 1]);
        nbt.push(0);

        let parsed = parse_nbt(&nbt).unwrap();
        let blocks = decode_schem(&parsed).unwrap();
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].3, "stone");
    }

    #[test]
    fn damaged_sizes_are_refused() {
        let file = |w: i32, h: i32, l: i32| HashMap::from([("Width".to_string(), Nbt::Int(w)), ("Height".into(), Nbt::Int(h)), ("Length".into(), Nbt::Int(l)), ("Blocks".into(), Nbt::ByteArray(vec![1, 1, 1, 1]))]);
        assert_eq!(decode_legacy(&file(2, 1, 2)).unwrap()[3], (1, 0, 1, "stone".into()));
        assert_eq!(decode_legacy(&file(1, 2, 1)).unwrap().len(), 2);
        for (w, h, l) in [(0, 1, 1), (1, 0, 1), (1, 1, 0), (-1, 1, 1), (i32::MIN, 1, 1), (i32::MAX, 1, 1)] {
            assert!(decode_legacy(&file(w, h, l)).is_err());
            let schem = |mut m: HashMap<String, Nbt>| {
                m.remove("Blocks");
                m.insert("Palette".into(), Nbt::Compound(HashMap::from([("minecraft:stone".into(), Nbt::Int(1))])));
                m.insert("BlockData".into(), Nbt::ByteArray(vec![1]));
                m
            };
            assert!(decode_schem(&schem(file(w, h, l))).is_err());
        }
    }

    #[test]
    fn gzip_stored_roundtrip() {
        // Minimal gzip header + stored DEFLATE block containing b"hello"
        let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
        gz.extend_from_slice(&[1, 5, 0, 0xfa, 0xff]);
        gz.extend_from_slice(b"hello");
        gz.extend_from_slice(&[0; 8]);
        assert_eq!(maybe_gunzip(&gz).unwrap(), b"hello");
    }

    #[test]
    fn litematic_bit_packing() {
        let mut nbt = vec![10];
        push_nbt_str(&mut nbt, "");
        nbt.push(10); push_nbt_str(&mut nbt, "Regions");
        nbt.push(10); push_nbt_str(&mut nbt, "Main");
        nbt.push(10); push_nbt_str(&mut nbt, "Size");
        nbt.push(3); push_nbt_str(&mut nbt, "x"); nbt.extend_from_slice(&2i32.to_be_bytes());
        nbt.push(3); push_nbt_str(&mut nbt, "y"); nbt.extend_from_slice(&1i32.to_be_bytes());
        nbt.push(3); push_nbt_str(&mut nbt, "z"); nbt.extend_from_slice(&1i32.to_be_bytes());
        nbt.push(0);
        nbt.push(9); push_nbt_str(&mut nbt, "BlockStatePalette");
        nbt.push(10); nbt.extend_from_slice(&2i32.to_be_bytes());
        nbt.push(8); push_nbt_str(&mut nbt, "Name"); push_nbt_str(&mut nbt, "minecraft:air"); nbt.push(0);
        nbt.push(8); push_nbt_str(&mut nbt, "Name"); push_nbt_str(&mut nbt, "minecraft:oak_planks"); nbt.push(0);
        nbt.push(12); push_nbt_str(&mut nbt, "BlockStates"); nbt.extend_from_slice(&1i32.to_be_bytes());
        // 2-bit entries: index 0 -> 1, index 1 -> 1 => 0b0101 = 5
        nbt.extend_from_slice(&5i64.to_be_bytes());
        nbt.push(0);
        nbt.push(0);
        nbt.push(0);
        let parsed = parse_nbt(&nbt).unwrap();
        let blocks = decode_litematic(&parsed).unwrap();
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].3, "oak_planks");
    }
}
