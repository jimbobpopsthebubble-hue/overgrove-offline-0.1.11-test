//! Optimize: well-known performance mods and a sensible amount of memory, and the way back.
use super::*;
use crate::modrinth::{self, Kind as What, Lock};

/// In order of what they bring. Each is only added when it has a version for this exact profile.
const GOOD: [(&str, &str); 8] = [
    ("sodium", "Sodium"),
    ("embeddium", "Embeddium"),
    ("lithium", "Lithium"),
    ("ferrite-core", "FerriteCore"),
    ("entityculling", "Entity Culling"),
    ("immediatelyfast", "ImmediatelyFast"),
    ("modernfix", "ModernFix"),
    ("dynamic-fps", "Dynamic FPS"),
];
#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Before {
    vanilla: bool,
    memory: Option<u32>,
    files: Vec<String>,
}
impl App {
    fn before_path(&self, id: &str) -> PathBuf {
        self.store.root.join("instances").join(id).join("optimized.json")
    }
    pub(super) fn optimized(&self) -> bool {
        self.current().is_some_and(|i| self.before_path(&i.id).exists())
    }
    /// Half of this PC's memory at most, and no more than the mods can use.
    pub(super) fn good_memory(&self) -> u32 {
        let mods = self.items.iter().filter(|i| i.kind == What::Mod).count();
        let want = match mods { 0..=40 => 4096, 41..=120 => 6144, _ => 8192 };
        want.min(win::memory() / 2 / 512 * 512).max(2048)
    }
    pub(super) fn optimize(&mut self) {
        let Some(i) = self.current().cloned() else { return };
        if self.in_use(&i.id) {
            return;
        }
        let vanilla = i.loader == Loader::Vanilla;
        let have: Vec<String> = self.items.iter().map(|i| i.file.clone()).collect();
        let memory = self.good_memory();
        let lock = Lock { mc: i.version.clone(), loader: if vanilla { Loader::Fabric } else { i.loader } };
        let mut place = self.place(&i);
        place.lock = lock.clone();
        let note = self.before_path(&i.id);
        let old = i.memory_mb;
        self.sheet = None;
        self.job(
            "optimize",
            &format!("Optimizing {}", i.name),
            move |tick| {
                let mut added = vec![];
                let n = GOOD.len() as f32;
                for (k, (slug, name)) in GOOD.iter().enumerate() {
                    if *slug == "embeddium" && added.contains(&"Sodium") {
                        continue;
                    }
                    if !tick(&format!("Checking {name}"), k as f32 / n) {
                        break;
                    }
                    let Ok(p) = modrinth::project(slug) else { continue };
                    if modrinth::versions(&p.id, What::Mod, Some(&lock)).is_ok_and(|v| !v.is_empty()) && place.install(What::Mod, &p.id, None, None, &|t, q| tick(t, (k as f32 + q) / n)).is_ok() {
                        added.push(name);
                    }
                }
                if added.is_empty() {
                    return Err(format!("No performance mods fit {} {} yet, or Modrinth can't be reached.", lock.loader.label(), lock.mc));
                }
                let files = place.items().into_iter().map(|i| i.file).filter(|f| !have.contains(f)).collect();
                // The first way back is the real one, so a second run keeps it and adds to it.
                let mut b: Before = std::fs::read(&note).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Before { vanilla, memory: old, files: vec![] });
                b.files.extend::<Vec<String>>(files);
                std::fs::write(&note, serde_json::to_vec(&b).unwrap_or_default()).map_err(|e| format!("The way back could not be saved: {e}"))?;
                Ok((i.id, added))
            },
            move |a, (id, added)| {
                if let Some(i) = a.store.instances.iter_mut().find(|i| i.id == id) {
                    if i.loader == Loader::Vanilla {
                        (i.loader, i.loader_version) = (Loader::Fabric, None);
                    }
                    i.memory_mb = Some(memory);
                    let i = i.clone();
                    if let Err(e) = a.store.save_instance(&i) {
                        a.say(e);
                        return;
                    }
                }
                a.say(format!("Added {}, and set memory to {:.1} GB. Undo it any time from Optimize.", added.join(", "), memory as f32 / 1024.0));
            },
        );
    }
    pub(super) fn unoptimize(&mut self) {
        let Some(i) = self.current().cloned() else { return };
        if self.in_use(&i.id) {
            return;
        }
        let path = self.before_path(&i.id);
        let Some(b) = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Before>(&b).ok()) else { return };
        let place = self.place(&i);
        let theirs = self.items.iter().any(|i| i.kind == What::Mod && !b.files.contains(&i.file));
        for i in self.items.iter().filter(|i| b.files.contains(&i.file)) {
            if let Err(e) = place.remove(i) {
                self.say(e);
                return;
            }
        }
        // Mods added since still need the loader.
        self.record(|i| {
            i.memory_mb = b.memory;
            if b.vanilla && !theirs {
                (i.loader, i.loader_version) = (Loader::Vanilla, None);
            }
        });
        let _ = std::fs::remove_file(path);
        self.sheet = None;
        self.reload_items();
        self.say("Back to how it was before Optimize.");
    }
    pub(super) fn optimize_sheet(&mut self, u: &mut Ui, x: f32, y: f32, iw: f32, foot: f32) {
        let t = u.theme;
        let Some(i) = self.current().cloned() else { return };
        let done = self.optimized();
        let mb = self.good_memory();
        let first = if i.loader == Loader::Vanilla { format!("{} runs without mods now. Optimize sets up Fabric and adds performance mods. It looks and plays the same, only smoother.", i.name) } else { format!("Adds performance mods that fit {}. The game looks and plays the same, only smoother.", describe(&i)) };
        let mut y = y + u.block(&first, x, y, iw, 15.0, false, t.ink) + 14.0;
        let list = "From Modrinth: Sodium or Embeddium, Lithium, FerriteCore, Entity Culling, ImmediatelyFast, ModernFix and Dynamic FPS, whichever fit.";
        y += u.block(list, x, y, iw, 14.0, false, t.soft) + 14.0;
        u.block(&format!("Memory becomes {:.1} GB, for a PC with {:.0} GB.", mb as f32 / 1024.0, win::memory() as f32 / 1024.0), x, y, iw, 14.0, false, t.soft);
        let half = if done { (iw - 8.0) / 2.0 } else { iw };
        if done && u.button("unoptimize", r(x, foot, half, 48.0), Kind::Quiet, Some("undo"), "Undo it", "", true) {
            self.unoptimize();
        }
        if u.button("do optimize", r(x + iw - half, foot, half, 48.0), Kind::Primary, Some("bolt"), if done { "Run again" } else { "Optimize" }, "", !self.busy("optimize")) {
            self.optimize();
        }
    }
}
