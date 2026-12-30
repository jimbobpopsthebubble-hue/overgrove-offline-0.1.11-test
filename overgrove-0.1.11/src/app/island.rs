//! Interactive 3D island builder with full Minecraft material catalog, search, tools, and customization.
use super::*;
use crate::world::{IslandEdit, IslandFile, clear_above_ground_edits, flat_platform_edits, raycast_island_with_block};
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditorTab {
    Materials,
    Customize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Place,
    Paint,
    Erase,
    Pick,
    Spawn,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Symmetry {
    Off,
    MirrorX,
    MirrorZ,
    FourWay,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Category {
    All,
    Natural,
    Wood,
    Stone,
    Color,
    Plants,
    Ore,
    Props,
}

#[derive(Clone)]
pub struct Material {
    pub id: String,
    pub label: String,
    pub tile: String,
    pub category: Category,
}

pub struct IslandEditor {
    pub instance_id: String,
    pub base_biome: String,
    pub replace: bool,
    pub spawn: Option<[i32; 3]>,
    pub edits: Vec<IslandEdit>,
    pub undo: Vec<Vec<IslandEdit>>,
    pub redo: Vec<Vec<IslandEdit>>,
    pub tab: EditorTab,
    pub tool: Tool,
    pub brush_size: i32,
    pub symmetry: Symmetry,
    pub category: Category,
    pub search: Field,
    pub materials: Vec<Material>,
    pub selected: String,
    pub recent: Vec<String>,
    pub drag_start: Option<[f32; 2]>,
    pub rdrag_start: Option<[f32; 2]>,
    pub orbiting: bool,
}

pub fn island_path(root: &Path, id: &str) -> PathBuf {
    root.join("instances").join(id).join("island.json")
}

pub fn load_island(root: &Path, id: &str) -> Option<IslandFile> {
    let bytes = std::fs::read(island_path(root, id)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn save_island(root: &Path, id: &str, file: &IslandFile) -> Result<(), String> {
    let path = island_path(root, id);
    let tmp = path.with_extension("part");
    let json = serde_json::to_vec_pretty(file).map_err(|e| format!("Could not serialize island: {e}"))?;
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("Could not save island: {e}"))?;
    }
    std::fs::write(&tmp, json)
        .and_then(|_| std::fs::rename(&tmp, &path))
        .map_err(|e| format!("Could not save island: {e}"))
}

fn title_case(id: &str) -> String {
    id.split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn categorize(id: &str) -> Category {
    if id.contains("ore") || matches!(id, "coal_block" | "iron_block" | "gold_block" | "diamond_block" | "emerald_block" | "lapis_block" | "redstone_block" | "netherite_block" | "amethyst_block" | "copper_block" | "ancient_debris") {
        Category::Ore
    } else if id.contains("log") || id.contains("planks") || id.contains("wood") || id.contains("bamboo") || id.contains("stem") || id.contains("hyphae") || matches!(id, "bookshelf" | "crafting_table" | "barrel" | "jukebox") {
        Category::Wood
    } else if id.contains("leaves") || id.contains("sapling") || id.contains("flower") || id.contains("tulip") || id.contains("fungus") || id.contains("azalea") || matches!(id, "poppy" | "dandelion" | "allium" | "blue_orchid" | "cornflower" | "oxeye_daisy" | "lily_of_the_valley" | "wither_rose" | "fern" | "short_grass" | "dead_bush" | "sugar_cane" | "melon" | "pumpkin" | "hay_block" | "moss_block") {
        Category::Plants
    } else if id.contains("wool") || id.contains("concrete") || id.contains("terracotta") || id.contains("stained_glass") || id.contains("glazed") {
        Category::Color
    } else if id.contains("stone") || id.contains("brick") || id.contains("deepslate") || id.contains("granite") || id.contains("diorite") || id.contains("andesite") || id.contains("basalt") || id.contains("blackstone") || id.contains("prismarine") || id.contains("quartz") || id.contains("obsidian") || id.contains("tuff") || id.contains("calcite") || id.contains("mud") {
        Category::Stone
    } else {
        Category::Natural
    }
}

fn skip_texture(name: &str) -> bool {
    const EXACT: [&str; 6] = ["debug", "debug2", "water_flow", "lava_flow", "destroy_stage_0", "missingno"];
    if EXACT.contains(&name) {
        return true;
    }
    const CONTAINS: [&str; 6] = ["destroy_stage", "_overlay", "_particle", "_stage", "command_block", "frosted_ice_"];
    if CONTAINS.iter().any(|p| name.contains(p)) {
        return true;
    }
    const PREFIXES: [&str; 5] = ["fire_", "breaking_", "structure_block", "jigsaw_", "test_"];
    if PREFIXES.iter().any(|p| name.starts_with(p)) {
        return true;
    }
    const SUFFIXES: [&str; 25] = [
        "_bottom", "_top", "_side", "_front", "_back", "_inner", "_outer", "_end", "_on", "_off", "_open", "_closed",
        "_empty", "_full", "_lit", "_powered", "_conditional", "_occupied", "_head", "_foot", "_upper", "_lower", "_stem",
        "_tip", "_moist",
    ];
    if SUFFIXES.iter().any(|s| name.ends_with(s)) {
        return true;
    }
    name.rsplit_once('_').is_some_and(|(_, tail)| tail.len() == 1 && tail.chars().all(|c| c.is_ascii_digit()))
}

fn scan_materials(tex_dir: &Path) -> Vec<Material> {
    let curated: [(&str, &str, &str, Category); 50] = [
        ("grass_block", "Grass Block", "grass_block_top@79c05a", Category::Natural),
        ("dirt", "Dirt", "dirt", Category::Natural),
        ("coarse_dirt", "Coarse Dirt", "coarse_dirt", Category::Natural),
        ("podzol", "Podzol", "podzol_top", Category::Natural),
        ("mycelium", "Mycelium", "mycelium_top", Category::Natural),
        ("moss_block", "Moss Block", "moss_block", Category::Plants),
        ("sand", "Sand", "sand", Category::Natural),
        ("red_sand", "Red Sand", "red_sand", Category::Natural),
        ("gravel", "Gravel", "gravel", Category::Natural),
        ("snow", "Snow", "snow", Category::Natural),
        ("ice", "Ice", "ice", Category::Natural),
        ("water", "Water", "water_still", Category::Natural),
        ("stone", "Stone", "stone", Category::Stone),
        ("cobblestone", "Cobblestone", "cobblestone", Category::Stone),
        ("mossy_cobblestone", "Mossy Cobble", "mossy_cobblestone", Category::Stone),
        ("deepslate", "Deepslate", "deepslate_top", Category::Stone),
        ("cobbled_deepslate", "Cobbled Deepslate", "cobbled_deepslate", Category::Stone),
        ("sandstone", "Sandstone", "sandstone", Category::Stone),
        ("red_sandstone", "Red Sandstone", "red_sandstone", Category::Stone),
        ("bricks", "Bricks", "bricks", Category::Stone),
        ("stone_bricks", "Stone Bricks", "stone_bricks", Category::Stone),
        ("quartz_block", "Quartz Block", "quartz_block_side", Category::Stone),
        ("basalt", "Basalt", "basalt_side", Category::Stone),
        ("obsidian", "Obsidian", "obsidian", Category::Stone),
        ("oak_log", "Oak Log", "oak_log", Category::Wood),
        ("oak_planks", "Oak Planks", "oak_planks", Category::Wood),
        ("oak_leaves", "Oak Leaves", "oak_leaves@59ae30", Category::Plants),
        ("spruce_log", "Spruce Log", "spruce_log", Category::Wood),
        ("spruce_planks", "Spruce Planks", "spruce_planks", Category::Wood),
        ("spruce_leaves", "Spruce Leaves", "spruce_leaves@619961", Category::Plants),
        ("birch_log", "Birch Log", "birch_log", Category::Wood),
        ("birch_planks", "Birch Planks", "birch_planks", Category::Wood),
        ("cherry_log", "Cherry Log", "cherry_log", Category::Wood),
        ("cherry_planks", "Cherry Planks", "cherry_planks", Category::Wood),
        ("cherry_leaves", "Cherry Leaves", "cherry_leaves", Category::Plants),
        ("bamboo_block", "Bamboo Block", "bamboo_block", Category::Wood),
        ("bookshelf", "Bookshelf", "bookshelf", Category::Props),
        ("crafting_table", "Crafting Table", "crafting_table_top", Category::Props),
        ("lantern", "Lantern", "lantern", Category::Props),
        ("soul_lantern", "Soul Lantern", "soul_lantern", Category::Props),
        ("campfire", "Campfire", "campfire_fire", Category::Props),
        ("soul_campfire", "Soul Campfire", "soul_campfire_fire", Category::Props),
        ("chest", "Chest", "oak_planks", Category::Props),
        ("flower_pot", "Flower Pot", "flower_pot", Category::Props),
        ("torch", "Torch", "torch", Category::Props),
        ("soul_torch", "Soul Torch", "soul_torch", Category::Props),
        ("barrel", "Barrel", "barrel_top", Category::Props),
        ("jukebox", "Jukebox", "jukebox_top", Category::Props),
        ("sculk", "Sculk", "sculk", Category::Natural),
        ("sculk_catalyst", "Sculk Catalyst", "sculk_catalyst_top", Category::Natural),
    ];

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (id_str, label, tile, cat) in curated {
        seen.insert(id_str.to_string());
        out.push(Material {
            id: id_str.into(),
            label: label.into(),
            tile: tile.into(),
            category: cat,
        });
    }

    let mut extra = Vec::new();
    if let Ok(entries) = std::fs::read_dir(tex_dir.join("block")) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    let id_str = stem.to_string();
                    if !seen.contains(&id_str) && !skip_texture(&id_str) {
                        seen.insert(id_str.clone());
                        let tile = match id_str.as_str() {
                            "birch_leaves" => "birch_leaves@80a755".into(),
                            "jungle_leaves" => "jungle_leaves@48b518".into(),
                            "acacia_leaves" => "acacia_leaves@79c05a".into(),
                            "dark_oak_leaves" => "dark_oak_leaves@59ae30".into(),
                            _ => id_str.clone(),
                        };
                        let category = categorize(&id_str);
                        let label = title_case(&id_str);
                        extra.push(Material { id: id_str, label, tile, category });
                    }
                }
            }
        }
    }
    extra.sort_by(|a, b| a.label.cmp(&b.label));
    out.extend(extra);
    out
}

impl IslandEditor {
    fn push_undo(&mut self) {
        self.undo.push(self.edits.clone());
        if self.undo.len() > 60 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn note_recent(&mut self, mat_id: &str) {
        self.recent.retain(|r| r != mat_id);
        self.recent.insert(0, mat_id.to_string());
        self.recent.truncate(8);
    }

    fn set_voxel(&mut self, pos: [i32; 3], block: &str) -> bool {
        let mut changed = false;
        let pts = match self.symmetry {
            Symmetry::Off => vec![pos],
            Symmetry::MirrorX => vec![pos, [-pos[0], pos[1], pos[2]]],
            Symmetry::MirrorZ => vec![pos, [pos[0], pos[1], -pos[2]]],
            Symmetry::FourWay => vec![pos, [-pos[0], pos[1], pos[2]], [pos[0], pos[1], -pos[2]], [-pos[0], pos[1], -pos[2]]],
        };
        let half = self.brush_size / 2;
        let range = if self.brush_size == 1 {
            0..=0
        } else if self.brush_size == 2 {
            0..=1
        } else {
            -half..=half
        };
        for base in pts {
            for dy in range.clone() {
                for dz in range.clone() {
                    for dx in range.clone() {
                        let p = [base[0] + dx, base[1] + dy, base[2] + dz];
                        if p[0].abs() > 16 || p[2].abs() > 16 || !(-18..=16).contains(&p[1]) {
                            continue;
                        }
                        let sp = self.spawn.unwrap_or([0, 0, 0]);
                        if !block.is_empty() && p[0] == sp[0] && p[2] == sp[2] && (sp[1] + 1..=sp[1] + 2).contains(&p[1]) {
                            continue;
                        }
                        self.edits.retain(|e| !(e.x == p[0] && e.y == p[1] && e.z == p[2]));
                        self.edits.push(IslandEdit { x: p[0], y: p[1], z: p[2], block: block.to_string() });
                        changed = true;
                    }
                }
            }
        }
        changed
    }
}

impl App {
    pub(super) fn custom_biome_key(&self, id: &str, base: &str) -> (String, String) {
        let style = if base.is_empty() { "forest".to_string() } else { base.to_string() };
        if self.custom_islands.contains_key(id) {
            (format!("custom:{id}"), style)
        } else {
            (style.clone(), style)
        }
    }

    pub(super) fn sync_custom_island(&mut self, id: &str, base: &str, g: &mut Gfx) {
        if !self.textures {
            return;
        }
        if let Some(file) = load_island(&self.store.root, id) {
            if !file.edits.is_empty() || file.replace || file.spawn.is_some() {
                let biome = if file.biome.is_empty() { if base.is_empty() { "forest" } else { base } } else { &file.biome };
                if g.set_custom_island(&format!("custom:{id}"), biome, &file.edits, file.replace, file.spawn).is_ok() {
                    self.scene.set_spawn(file.spawn);
                    self.custom_islands.insert(id.to_string(), file);
                    return;
                }
            }
        }
        self.scene.set_spawn(None);
        self.custom_islands.remove(id);
    }

    pub(super) fn open_island_editor(&mut self, g: &mut Gfx) {
        let Some(i) = self.current().cloned() else { return };
        let existing = load_island(&self.store.root, &i.id);
        let base_biome = existing
            .as_ref()
            .map(|f| f.biome.clone())
            .filter(|b| !b.is_empty())
            .unwrap_or_else(|| if i.biome.is_empty() { "forest".into() } else { i.biome.clone() });
        let (replace, spawn, edits) = existing.map_or((false, None, Vec::new()), |f| (f.replace, f.spawn, f.edits));
        let _ = g.set_custom_island(&format!("custom:{}", i.id), &base_biome, &edits, replace, spawn);
        self.scene.set_spawn(spawn);
        let materials = scan_materials(&self.tex_dir);
        let selected = materials.first().map_or_else(|| "grass_block".into(), |m| m.id.clone());
        let recent = materials.iter().take(6).map(|m| m.id.clone()).collect();
        self.island_editor = Some(IslandEditor {
            instance_id: i.id,
            base_biome,
            replace,
            spawn,
            edits,
            undo: Vec::new(),
            redo: Vec::new(),
            tab: EditorTab::Materials,
            tool: Tool::Place,
            brush_size: 1,
            symmetry: Symmetry::Off,
            category: Category::All,
            search: Field::default(),
            materials,
            selected,
            recent,
            drag_start: None,
            rdrag_start: None,
            orbiting: false,
        });
        self.scene.island_edit = true;
    }

    pub(super) fn apply_imported_island(&mut self, file: IslandFile, g: &mut Gfx) {
        let Some(i) = self.current().cloned() else {
            self.say("Select an instance first to apply this island.");
            return;
        };
        let biome = if file.biome.is_empty() { if i.biome.is_empty() { "forest".into() } else { i.biome.clone() } } else { file.biome.clone() };
        let saved = IslandFile { version: 1, biome: biome.clone(), replace: file.replace, spawn: file.spawn, edits: file.edits };
        if let Err(e) = save_island(&self.store.root, &i.id, &saved) {
            self.say(e);
            return;
        }
        self.record(|inst| inst.biome = biome.clone());
        let _ = g.set_custom_island(&format!("custom:{}", i.id), &biome, &saved.edits, saved.replace, saved.spawn);
        self.scene.set_spawn(saved.spawn);
        if let Some(ed) = &mut self.island_editor {
            if ed.instance_id == i.id {
                ed.push_undo();
                ed.base_biome = biome;
                ed.replace = saved.replace;
                ed.spawn = saved.spawn;
                ed.edits = saved.edits.clone();
            }
        }
        if saved.edits.is_empty() && !saved.replace && saved.spawn.is_none() {
            self.custom_islands.remove(&i.id);
        } else {
            self.custom_islands.insert(i.id, saved);
        }
        self.say("Custom island applied.");
    }

    fn commit_island_edits(&mut self, g: &mut Gfx) {
        let Some(ed) = &self.island_editor else { return };
        let file = IslandFile { version: 1, biome: ed.base_biome.clone(), replace: ed.replace, spawn: ed.spawn, edits: ed.edits.clone() };
        if let Err(e) = save_island(&self.store.root, &ed.instance_id, &file) {
            self.say(e);
            return;
        }
        let _ = g.set_custom_island(&format!("custom:{}", ed.instance_id), &ed.base_biome, &ed.edits, ed.replace, ed.spawn);
        self.scene.set_spawn(ed.spawn);
        if ed.edits.is_empty() && !ed.replace && ed.spawn.is_none() {
            self.custom_islands.remove(&ed.instance_id);
        } else {
            self.custom_islands.insert(ed.instance_id.clone(), file);
        }
    }

    pub(super) fn island_editor_ui(&mut self, u: &mut Ui, g: &mut Gfx) {
        let t = u.theme;
        let [w, h] = u.size;
        let Some(mut ed) = self.island_editor.take() else { return };

        let pw = (w * 0.34).clamp(340.0, 440.0);
        let p = r(w - 24.0 - pw, 24.0 + 1.5 * up(), pw, h - 48.0 - 1.5 * up());
        let stage_cx = (w - pw - 24.0) / 2.0;

        // Bottom-left recent materials hotbar + hint
        let hotbar_count = ed.recent.len().min(8);
        if hotbar_count > 0 {
            let tile_sz = 38.0;
            let gap = 4.0;
            let hw = hotbar_count as f32 * (tile_sz + gap) - gap + 16.0;
            let hb = r((stage_cx - hw / 2.0).max(24.0), h - 82.0, hw, 54.0);
            u.panel(hb, 16.0);
            let mut hx = hb.x + 8.0;
            for mat_id in ed.recent.clone().into_iter().take(8) {
                if let Some(mat) = ed.materials.iter().find(|m| m.id == mat_id) {
                    let b = r(hx, hb.y + 8.0, tile_sz, tile_sz);
                    let k = id(&format!("hot {mat_id}"));
                    let (hover, _, chosen) = u.hit(k, b);
                    let on = ed.selected == mat.id;
                    if on {
                        u.fill(b, 9.0, t.leaf);
                    } else if hover {
                        u.fill(b, 9.0, t.sunk);
                    }
                    let dir = self.tex_dir.clone();
                    let tn = mat.tile.clone();
                    let inner = b.grow(-5.0);
                    u.picture(&format!("pal {tn}"), || Some(tex::tile(&dir, &tn)), r(0.0, 0.0, 16.0, 16.0), [inner.x, inner.y], [inner.w, 0.0], [0.0, inner.h], 0.0);
                    if hover {
                        u.tip(b, &mat.label);
                    }
                    if chosen {
                        ed.selected = mat.id.clone();
                        if ed.tool == Tool::Erase || ed.tool == Tool::Pick {
                            ed.tool = Tool::Place;
                        }
                    }
                    hx += tile_sz + gap;
                }
            }
        }
        let hint = "Click: edit · Right-click: break · Drag: orbit · Scroll: zoom";
        let hint_w = u.measure(hint, 13.0, false) + 24.0;
        u.text(hint, (stage_cx - hint_w / 2.0 + 12.0).max(24.0), h - 106.0, hint_w, 13.0, false, t.soft);

        // Right-side Island Builder drawer
        u.panel(p, 26.0);
        let (x, iw) = (p.x + 18.0, p.w - 36.0);
        u.text("Island Builder", x, p.y + 20.0, iw - 90.0, 20.0, true, t.ink);
        let done_w = u.button_width("Done", false, false);
        let mut close_editor = false;
        if u.button("island done", r(p.x + p.w - 18.0 - done_w, p.y + 14.0, done_w, 38.0), Kind::Primary, None, "Done", "", true) {
            close_editor = true;
        }

        // Tabs: Materials | Customize
        let mut tx = x;
        for (tab, label) in [(EditorTab::Materials, "Materials"), (EditorTab::Customize, "Customize")] {
            let bw = u.measure(label, 14.0, true) + 26.0;
            if self.choice(u, label, r(tx, p.y + 62.0, bw, 36.0), ed.tab == tab) {
                ed.tab = tab;
            }
            tx += bw + 6.0;
        }

        let mut do_commit = false;
        let mut do_export = false;
        let mut do_import = false;
        let mut biome_changed: Option<String> = None;

        match ed.tab {
            EditorTab::Materials => {
                let mut y = p.y + 110.0;
                // Tool selector
                let mut tool_x = x;
                for (tool, label) in [(Tool::Place, "Place"), (Tool::Paint, "Paint"), (Tool::Erase, "Erase"), (Tool::Pick, "Pick"), (Tool::Spawn, "Spawn")] {
                    let bw = u.measure(label, 12.5, true) + 16.0;
                    if self.choice(u, label, r(tool_x, y, bw, 32.0), ed.tool == tool) {
                        ed.tool = tool;
                    }
                    tool_x += bw + 4.0;
                }
                y += 40.0;

                // Brush size + Symmetry
                let mut bx = x;
                for (sz, label) in [(1, "1x1"), (2, "2x2"), (3, "3x3")] {
                    let bw = u.measure(label, 12.5, true) + 16.0;
                    if self.choice(u, label, r(bx, y, bw, 30.0), ed.brush_size == sz) {
                        ed.brush_size = sz;
                    }
                    bx += bw + 4.0;
                }
                bx += 8.0;
                for (sym, label) in [(Symmetry::Off, "1x"), (Symmetry::MirrorX, "X"), (Symmetry::MirrorZ, "Z"), (Symmetry::FourWay, "4x")] {
                    let bw = u.measure(label, 12.5, true) + 14.0;
                    if bx + bw <= x + iw && self.choice(u, label, r(bx, y, bw, 30.0), ed.symmetry == sym) {
                        ed.symmetry = sym;
                    }
                    bx += bw + 3.0;
                }
                y += 38.0;

                // Search box
                u.field("mat search", r(x, y, iw, 40.0), &mut ed.search, "Search all blocks...", Some("search"));
                y += 48.0;

                // Category filter chips (wrap across 2 neat rows if needed)
                let mut cx = x;
                for (cat, label) in [
                    (Category::All, "All"),
                    (Category::Natural, "Natural"),
                    (Category::Wood, "Wood"),
                    (Category::Stone, "Stone"),
                    (Category::Color, "Color"),
                    (Category::Plants, "Plants"),
                    (Category::Ore, "Ore"),
                    (Category::Props, "Props"),
                ] {
                    let bw = u.measure(label, 12.5, true) + 18.0;
                    if cx + bw > x + iw {
                        cx = x;
                        y += 34.0;
                    }
                    if self.choice(u, label, r(cx, y, bw, 28.0), ed.category == cat) {
                        ed.category = cat;
                        u.scroll_to("island mats", 0.0);
                    }
                    cx += bw + 4.0;
                }
                y += 36.0;

                // Filtered materials list
                let q = ed.search.text.trim().to_lowercase();
                let filtered: Vec<Material> = ed
                    .materials
                    .iter()
                    .filter(|m| {
                        (ed.category == Category::All || m.category == ed.category)
                            && (q.is_empty() || m.label.to_lowercase().contains(&q) || m.id.to_lowercase().contains(&q))
                    })
                    .cloned()
                    .collect();

                let sel_label = ed.materials.iter().find(|m| m.id == ed.selected).map_or(ed.selected.as_str(), |m| m.label.as_str());
                u.text(&format!("{} · {} blocks", sel_label, filtered.len()), x, y, iw, 13.0, true, t.soft);
                y += 22.0;

                let foot_h = 54.0;
                let grid_view = r(x - 4.0, y, iw + 8.0, (p.y + p.h - foot_h - y - 8.0).max(80.0));
                let cols = ((grid_view.w - 10.0) / 52.0).floor().max(4.0);
                let cell = ((grid_view.w - 10.0) / cols).floor();
                let rows = (filtered.len() as f32 / cols).ceil().max(1.0);
                let off = u.scroll("island mats", grid_view, rows * cell);
                u.clip_to(Some(grid_view));
                if filtered.is_empty() {
                    u.text("No blocks match that search.", x + 4.0, grid_view.y + 12.0, iw - 8.0, 14.0, false, t.soft);
                } else {
                    for (n, mat) in filtered.iter().enumerate() {
                        let col = (n as f32) % cols;
                        let row = (n as f32 / cols).floor();
                        let b = r(grid_view.x + col * cell + 2.0, grid_view.y + row * cell - off + 2.0, cell - 4.0, cell - 4.0);
                        if b.y + b.h < grid_view.y || b.y > grid_view.y + grid_view.h {
                            continue;
                        }
                        let k = id(&format!("mat {}", mat.id));
                        let (hover, _, chosen) = u.hit(k, b);
                        let on = ed.selected == mat.id;
                        if on {
                            u.fill(b, 10.0, t.leaf);
                        } else if hover {
                            u.fill(b, 10.0, t.sunk);
                        }
                        let dir = self.tex_dir.clone();
                        let tn = mat.tile.clone();
                        let inner = b.grow(-5.0);
                        u.picture(&format!("pal {tn}"), || Some(tex::tile(&dir, &tn)), r(0.0, 0.0, 16.0, 16.0), [inner.x, inner.y], [inner.w, 0.0], [0.0, inner.h], 0.0);
                        if hover {
                            u.tip(b, &mat.label);
                        }
                        if chosen {
                            ed.selected = mat.id.clone();
                            ed.note_recent(&mat.id);
                            if ed.tool == Tool::Erase || ed.tool == Tool::Pick {
                                ed.tool = Tool::Place;
                            }
                        }
                    }
                }
                u.clip_to(None);

                // Footer actions
                let fy = p.y + p.h - 48.0;
                let mut fx = x;
                for (key, label, enabled) in [
                    ("island undo", "Undo", !ed.undo.is_empty()),
                    ("island redo", "Redo", !ed.redo.is_empty()),
                    ("island export", "Export", true),
                    ("island import", "Import", true),
                ] {
                    let bw = u.button_width(label, false, false);
                    if u.button(key, r(fx, fy, bw, 36.0), Kind::Quiet, None, label, "", enabled) {
                        match key {
                            "island undo" => {
                                if let Some(prev) = ed.undo.pop() {
                                    ed.redo.push(ed.edits.clone());
                                    ed.edits = prev;
                                    do_commit = true;
                                }
                            }
                            "island redo" => {
                                if let Some(next) = ed.redo.pop() {
                                    ed.undo.push(ed.edits.clone());
                                    ed.edits = next;
                                    do_commit = true;
                                }
                            }
                            "island export" => do_export = true,
                            "island import" => do_import = true,
                            _ => {}
                        }
                    }
                    fx += bw + 6.0;
                }
            }
            EditorTab::Customize => {
                let cv = r(x - 4.0, p.y + 108.0, iw + 8.0, p.h - 120.0);
                let tall = u.last_height("island custom");
                let off = u.scroll("island custom", cv, tall);
                u.clip_to(Some(cv));
                let mut y = cv.y - off;

                u.text("Base Biome", x, y, iw, 15.0, true, t.ink);
                y += 24.0;
                let cw = (iw - 10.0) / 3.0;
                for (n, (bkey, bname)) in PLACES.iter().enumerate() {
                    let col = (n % 3) as f32;
                    let row = (n / 3) as f32;
                    let b = r(x + col * (cw + 5.0), y + row * 72.0, cw, 66.0);
                    let k = id(&format!("cbiome {bkey}"));
                    let (hover, _, chosen) = u.hit(k, b);
                    let on = ed.base_biome == *bkey;
                    if on || hover {
                        u.fill(b, 14.0, t.sunk);
                    }
                    self.block_icon(u, bkey, b.x + cw / 2.0 - 16.0, b.y + 6.0, 32.0);
                    u.centred(bname, r(b.x + 2.0, b.y + 42.0, b.w - 4.0, 18.0), 12.5, on, if on { t.ink } else { t.soft });
                    if chosen && !on {
                        ed.base_biome = bkey.to_string();
                        biome_changed = Some(bkey.to_string());
                        do_commit = true;
                    }
                }
                y += 156.0;

                u.text("Quick Presets", x, y, iw, 15.0, true, t.ink);
                y += 26.0;
                let mut px = x;
                for (key, label) in [("preset flat", "Flat Platform"), ("preset clear", "Clear Foliage"), ("preset reset", "Reset All")] {
                    let bw = u.button_width(label, false, false);
                    if px + bw > x + iw {
                        px = x;
                        y += 42.0;
                    }
                    if u.button(key, r(px, y, bw, 36.0), Kind::Quiet, None, label, "", true) {
                        ed.push_undo();
                        ed.replace = false;
                        ed.edits = match key {
                            "preset flat" => flat_platform_edits(&ed.base_biome),
                            "preset clear" => clear_above_ground_edits(&ed.base_biome),
                            _ => {
                                ed.spawn = None;
                                self.scene.set_spawn(None);
                                Vec::new()
                            }
                        };
                        do_commit = true;
                    }
                    px += bw + 6.0;
                }
                y += 52.0;

                u.text("Player Standing Block", x, y, iw, 15.0, true, t.ink);
                y += 22.0;
                let spawn_label = ed.spawn.map_or_else(|| "Default (0, 0, 0)".into(), |[sx, sy, sz]| format!("Standing on ({sx}, {sy}, {sz})"));
                u.text(&spawn_label, x, y, iw, 13.5, false, t.soft);
                y += 24.0;
                let pbw = u.button_width("Pick Block", false, false);
                if u.button("pick spawn block", r(x, y, pbw, 36.0), Kind::Quiet, None, "Pick Block", "", true) {
                    ed.tab = EditorTab::Materials;
                    ed.tool = Tool::Spawn;
                }
                let rbw = u.button_width("Reset Spawn", false, false);
                if u.button("reset spawn block", r(x + pbw + 8.0, y, rbw, 36.0), Kind::Quiet, None, "Reset Spawn", "", ed.spawn.is_some()) {
                    ed.spawn = None;
                    self.scene.set_spawn(None);
                    do_commit = true;
                }
                y += 50.0;

                u.text("Sky Preview", x, y, iw, 15.0, true, t.ink);
                y += 26.0;
                let mut sx = x;
                for (val, label) in [("live", "Live"), ("day", "Day"), ("sunset", "Sunset"), ("night", "Night")] {
                    let bw = u.measure(label, 13.5, true) + 22.0;
                    if self.choice(u, label, r(sx, y, bw, 34.0), self.store.settings.time_of_day == val) {
                        self.store.settings.time_of_day = val.into();
                        self.save();
                    }
                    sx += bw + 6.0;
                }
                y += 50.0;

                u.text("Camera", x, y, iw, 15.0, true, t.ink);
                y += 26.0;
                let mut cx = x;
                for (key, label) in [("cam reset", "Reset View"), ("cam up", "Higher"), ("cam down", "Lower")] {
                    let bw = u.button_width(label, false, false);
                    if u.button(key, r(cx, y, bw, 36.0), Kind::Quiet, None, label, "", true) {
                        match key {
                            "cam reset" => {
                                self.scene.orbit_yaw = -35.0;
                                self.scene.orbit_pitch = 28.0;
                                self.scene.orbit_dist = 48.0;
                                self.scene.orbit_target = [0.5, 0.5, 0.0];
                            }
                            "cam up" => self.scene.orbit_target[1] = (self.scene.orbit_target[1] + 2.0).min(14.0),
                            _ => self.scene.orbit_target[1] = (self.scene.orbit_target[1] - 2.0).max(-14.0),
                        }
                    }
                    cx += bw + 6.0;
                }
                y += 52.0;

                u.text("Share & Schematic", x, y, iw, 15.0, true, t.ink);
                y += 26.0;
                let ew = u.button_width("Export (.json)", false, false);
                if u.button("custom export", r(x, y, ew, 38.0), Kind::Quiet, None, "Export (.json)", "", true) {
                    do_export = true;
                }
                let imw = u.button_width("Import Schematic / .json", false, false);
                if u.button("custom import", r(x + ew + 8.0, y, imw, 38.0), Kind::Quiet, None, "Import Schematic / .json", "", true) {
                    do_import = true;
                }
                y += 46.0;
                let ccw = u.button_width("Copy Code", false, false);
                if u.button("copy island code", r(x, y, ccw, 36.0), Kind::Quiet, None, "Copy Code", "", true) {
                    let cur = IslandFile { version: 1, biome: ed.base_biome.clone(), replace: ed.replace, spawn: ed.spawn, edits: ed.edits.clone() };
                    match crate::world::encode_share_code(&cur) {
                        Ok(code) => {
                            let _ = win::copy(&code);
                            self.say("Island share code copied to clipboard.");
                        }
                        Err(e) => self.say(e),
                    }
                }
                let pcw = u.button_width("Paste Code", false, false);
                if u.button("paste island code", r(x + ccw + 8.0, y, pcw, 36.0), Kind::Quiet, None, "Paste Code", "", true) {
                    let clip = win::clipboard();
                    match crate::world::decode_share_code(&clip) {
                        Ok(file) => {
                            ed.push_undo();
                            ed.base_biome = if file.biome.is_empty() { ed.base_biome.clone() } else { file.biome };
                            ed.replace = file.replace;
                            ed.spawn = file.spawn;
                            ed.edits = file.edits;
                            self.scene.set_spawn(ed.spawn);
                            do_commit = true;
                            self.say("Applied island from share code.");
                        }
                        Err(e) => self.say(e),
                    }
                }
                y += 50.0;

                u.clip_to(None);
                u.set_height("island custom", y - cv.y + off);
            }
        }

        // Live 3D wireframe ghost preview under the cursor
        if !u.over && !ed.orbiting {
            let ndc = [u.mouse[0] / w * 2.0 - 1.0, 1.0 - u.mouse[1] / h * 2.0];
            let ray = self.scene.ray(ndc);
            if let Some((hit, adj, _)) = raycast_island_with_block(&ed.base_biome, &ed.edits, ed.replace, self.scene.eye, ray) {
                let target = match ed.tool {
                    Tool::Place => adj,
                    _ => hit,
                };
                let color = match ed.tool {
                    Tool::Erase => t.bad,
                    Tool::Pick => t.ink,
                    _ => t.leaf,
                };
                let [bx, by, bz] = target.map(|v| v as f32);
                let corners = [
                    [bx, by, bz], [bx + 1.0, by, bz], [bx + 1.0, by, bz + 1.0], [bx, by, bz + 1.0],
                    [bx, by + 1.0, bz], [bx + 1.0, by + 1.0, bz], [bx + 1.0, by + 1.0, bz + 1.0], [bx, by + 1.0, bz + 1.0],
                ];
                let pts: Vec<Option<[f32; 2]>> = corners.iter().map(|&c| self.scene.project(c, u.size)).collect();
                for (a, b) in [(0,1),(1,2),(2,3),(3,0),(4,5),(5,6),(6,7),(7,4),(0,4),(1,5),(2,6),(3,7)] {
                    if let (Some(pa), Some(pb)) = (pts[a], pts[b]) {
                        u.segment(pa, pb, 2.0, color);
                    }
                }
            }
        }

        // 3D viewport interaction strictly when pointer is not over UI
        if u.wheel != 0.0 && !u.over {
            self.scene.orbit_dist = (self.scene.orbit_dist - u.wheel * 3.5).clamp(16.0, 95.0);
        }
        if let Some(p) = u.press {
            if !u.over {
                ed.drag_start = Some(p);
                ed.orbiting = false;
            }
        }
        if let Some(rp) = u.rpress {
            if !u.over {
                ed.rdrag_start = Some(rp);
                ed.orbiting = false;
            }
        }
        if u.down {
            if let Some(start) = ed.drag_start {
                let dx = u.mouse[0] - start[0];
                let dy = u.mouse[1] - start[1];
                if dx.hypot(dy) > 5.0 {
                    ed.orbiting = true;
                    self.scene.orbit_yaw += dx * 0.45;
                    self.scene.orbit_pitch = (self.scene.orbit_pitch + dy * 0.35).clamp(-45.0, 80.0);
                    ed.drag_start = Some(u.mouse);
                }
            }
        }
        if u.rdown {
            if let Some(start) = ed.rdrag_start {
                let dx = u.mouse[0] - start[0];
                let dy = u.mouse[1] - start[1];
                if dx.hypot(dy) > 5.0 {
                    ed.orbiting = true;
                    self.scene.orbit_yaw += dx * 0.45;
                    self.scene.orbit_pitch = (self.scene.orbit_pitch + dy * 0.35).clamp(-45.0, 80.0);
                    ed.rdrag_start = Some(u.mouse);
                }
            }
        }
        if let Some(click) = u.click {
            if ed.drag_start.is_some() && !ed.orbiting && !u.over {
                let ndc = [click[0] / w * 2.0 - 1.0, 1.0 - click[1] / h * 2.0];
                let ray = self.scene.ray(ndc);
                if let Some((hit, adj, picked)) = raycast_island_with_block(&ed.base_biome, &ed.edits, ed.replace, self.scene.eye, ray) {
                    match ed.tool {
                        Tool::Place => {
                            let mat = ed.selected.clone();
                            ed.push_undo();
                            if ed.set_voxel(adj, &mat) {
                                ed.note_recent(&mat);
                                do_commit = true;
                            } else {
                                ed.undo.pop();
                            }
                        }
                        Tool::Paint => {
                            let mat = ed.selected.clone();
                            ed.push_undo();
                            if ed.set_voxel(hit, &mat) {
                                ed.note_recent(&mat);
                                do_commit = true;
                            } else {
                                ed.undo.pop();
                            }
                        }
                        Tool::Erase => {
                            ed.push_undo();
                            if ed.set_voxel(hit, "") {
                                do_commit = true;
                            } else {
                                ed.undo.pop();
                            }
                        }
                        Tool::Pick => {
                            if !picked.is_empty() {
                                ed.selected = picked.clone();
                                ed.note_recent(&picked);
                                ed.tool = Tool::Place;
                            }
                        }
                        Tool::Spawn => {
                            ed.spawn = Some(hit);
                            do_commit = true;
                            self.scene.set_spawn(Some(hit));
                            self.say(format!("Player will stand on ({}, {}, {}).", hit[0], hit[1], hit[2]));
                        }
                    }
                }
            }
            ed.drag_start = None;
            ed.orbiting = false;
        }
        if let Some(rclick) = u.rclick {
            if ed.rdrag_start.is_some() && !ed.orbiting && !u.over {
                let ndc = [rclick[0] / w * 2.0 - 1.0, 1.0 - rclick[1] / h * 2.0];
                let ray = self.scene.ray(ndc);
                if let Some((hit, _adj, _)) = raycast_island_with_block(&ed.base_biome, &ed.edits, ed.replace, self.scene.eye, ray) {
                    ed.push_undo();
                    if ed.set_voxel(hit, "") {
                        do_commit = true;
                    } else {
                        ed.undo.pop();
                    }
                }
            }
            ed.rdrag_start = None;
            ed.orbiting = false;
        }

        let export_file = IslandFile { version: 1, biome: ed.base_biome.clone(), replace: ed.replace, spawn: ed.spawn, edits: ed.edits.clone() };
        self.island_editor = Some(ed);

        if let Some(b) = biome_changed {
            self.record(|inst| inst.biome = b);
        }
        if do_commit {
            self.commit_island_edits(g);
        }
        if do_export {
            let name = self.current().map_or("island", |i| i.name.as_str());
            if let Some(to) = win::save_as(self.hwnd, "Export custom island", "Overgrove island (*.json)|*.json", &format!("{name}-island.json")) {
                match serde_json::to_vec_pretty(&export_file) {
                    Ok(bytes) => {
                        if let Err(e) = std::fs::write(&to, bytes) {
                            self.say(format!("Could not export island: {e}"));
                        } else {
                            self.say(format!("Island saved to {}.", to.display()));
                        }
                    }
                    Err(e) => self.say(format!("Could not export island: {e}")),
                }
            }
        }
        if do_import {
            if let Some(from) = win::pick(
                self.hwnd,
                "Import schematic or island",
                "Schematics & Islands (*.schem;*.schematic;*.litematic;*.json)|*.schem;*.schematic;*.litematic;*.json",
            ) {
                let ext = from.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                if ext == "json" {
                    match std::fs::read(&from).ok().and_then(|b| serde_json::from_slice::<IslandFile>(&b).ok()) {
                        Some(file) => self.apply_imported_island(file, g),
                        None => self.say("That file isn't a valid Overgrove island."),
                    }
                } else {
                    let biome = self.current().map_or("forest", |i| if i.biome.is_empty() { "forest" } else { i.biome.as_str() }).to_string();
                    match crate::schematic::load_schematic(&from, &biome) {
                        Ok((file, count)) => {
                            self.apply_imported_island(file, g);
                            self.say(format!("Imported {count} blocks from schematic."));
                        }
                        Err(e) => self.say(e),
                    }
                }
            }
        }
        if close_editor {
            self.island_editor = None;
            self.scene.island_edit = false;
        }
    }
}
