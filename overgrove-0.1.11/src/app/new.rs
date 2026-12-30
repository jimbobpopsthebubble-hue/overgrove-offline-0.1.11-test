//! Making an instance, or bringing one in from a file or another launcher.
use super::*;

#[derive(Default)]
pub struct New {
    kind: usize,
    /// Which loader versions belong to what is chosen, and which of them.
    of: Option<(String, Loader)>,
    loaders: HashMap<(String, Loader), Result<Vec<LoaderVersion>, String>>,
    at: usize,
    found: Option<Vec<Found>>,
}
const KINDS: [(&str, &str); 4] = [("release", "Releases"), ("snapshot", "Snapshots"), ("old_beta", "Beta"), ("old_alpha", "Alpha")];

impl App {
    pub(super) fn new_sheet(&mut self, u: &mut Ui, x: f32, y: f32, iw: f32, foot: f32) {
        let t = u.theme;
        let bw = u.button_width("Bring one in", true, false);
        u.field("name", r(x, y + 4.0, iw - bw - 8.0, 44.0), &mut self.name, "Name (optional)", None);
        if u.button("bring in", r(x + iw - bw, y + 4.0, bw, 44.0), Kind::Quiet, Some("import"), "Bring one in", "", true) {
            self.open(Sheet::Import);
        }
        let mut bx = x - 2.0;
        let mut by = y + 58.0;
        for l in Loader::ALL {
            let n = if l == Loader::Vanilla { "No mods" } else { l.label() };
            let bw = u.measure(n, 15.0, true) + 24.0;
            if bx + bw > x + iw + 2.0 {
                bx = x - 2.0;
                by += 44.0;
            }
            if self.choice(u, n, r(bx, by, bw, 38.0), self.loader == l) {
                self.loader = l;
            }
            bx += bw + 4.0;
        }
        let body_y = by + 48.0;
        if self.loader == Loader::Horizon {
            let box_r = r(x, body_y + 4.0, iw, 132.0);
            u.fill(box_r, 16.0, t.sunk);
            u.text("Horizon (Rust Minecraft 26.4.1)", x + 16.0, body_y + 18.0, iw - 32.0, 16.0, true, t.ink);
            u.block("Open-source Rust rewrite of Minecraft: Java Edition (LGPL-3.0). Overgrove downloads the official Windows nightly from github.com/horizon-rust/horizon, and Browse automatically switches to the Horizon mod library.", x + 16.0, body_y + 44.0, iw - 32.0, 14.0, false, t.soft);
            if u.button("create", r(x, foot, iw, 48.0), Kind::Primary, None, "Create Horizon", "", true) {
                self.create();
            }
            return;
        }
        let kinds: Vec<String> = KINDS.iter().map(|k| k.1.to_string()).collect();
        let half = (iw - 8.0) / 2.0;
        if let Some(n) = self.dropdown(u, "version kind", r(x, body_y, if self.loader == Loader::Vanilla { iw } else { half }, 42.0), "Kind of version", &kinds, self.fresh.kind) {
            self.fresh.kind = n;
            u.scroll_to("versions", 0.0);
        }
        let mut fits = true;
        if self.loader != Loader::Vanilla {
            let b = r(x + half + 8.0, body_y, half, 42.0);
            if let Some(v) = self.version.clone() {
                let key = (v, self.loader);
                if self.fresh.of.as_ref() != Some(&key) {
                    (self.fresh.of, self.fresh.at) = (Some(key.clone()), 0);
                    if !self.fresh.loaders.contains_key(&key) {
                        let root = self.store.root.clone();
                        self.later(move || { let v = loader_versions(&root, key.1, &key.0); (key, v) }, |a, (k, v)| { a.fresh.loaders.insert(k, v); });
                    }
                }
            }
            let got = self.fresh.of.as_ref().and_then(|k| self.fresh.loaders.get(k)).cloned();
            match got {
                Some(Ok(l)) if !l.is_empty() => {
                    let names: Vec<String> = std::iter::once("Newest stable".to_string()).chain(l.iter().map(|v| if v.stable { v.id.clone() } else { format!("{} (test version)", v.id) })).collect();
                    if let Some(n) = self.dropdown(u, "loader version", b, "Loader version", &names, self.fresh.at) {
                        self.fresh.at = n;
                    }
                }
                got => {
                    u.fill(b, 13.0, t.sunk);
                    let words = match &got { None => "Checking", Some(Err(_)) => "Couldn't check", _ => { fits = false; "Not for this version yet" } };
                    u.text(words, b.x + 14.0, b.y + 12.0, b.w - 20.0, 15.0, false, if fits { t.soft } else { t.bad });
                }
            }
        }
        let view = r(x - 6.0, body_y + 52.0, iw + 12.0, foot - body_y - 68.0);
        match &self.versions {
            None => u.text("Asking Mojang for the list of versions", x, view.y + 8.0, iw, 15.0, false, t.soft),
            Some(Err(e)) => {
                let e = e.clone();
                let eh = u.block(&e, x, view.y + 8.0, iw, 15.0, false, t.bad);
                if u.button("again", r(x, view.y + 20.0 + eh, 104.0, 42.0), Kind::Quiet, None, "Try again", "", true) {
                    self.versions = None;
                    let root = self.store.root.clone();
                    self.background(move || News::Versions(versions(&root)));
                }
            }
            Some(Ok(v)) => {
                let v: Vec<String> = v.iter().filter(|v| v.kind == KINDS[self.fresh.kind].0).map(|v| v.id.clone()).collect();
                let off = u.scroll("versions", view, v.len() as f32 * 42.0);
                u.clip_to(Some(view));
                for (n, v) in v.iter().enumerate().skip((off / 42.0).max(0.0) as usize).take((view.h / 42.0) as usize + 2) {
                    let b = r(view.x, view.y + n as f32 * 42.0 - off, view.w - 10.0, 42.0);
                    let k = id(v) ^ 21;
                    let (hover, _, chosen) = u.hit(k, b);
                    let on = self.version.as_ref() == Some(v);
                    if on || hover {
                        u.fill(b, 13.0, t.sunk);
                    }
                    u.text(v, b.x + 14.0, b.y + 12.0, b.w - 50.0, 15.0, on, t.ink);
                    if on {
                        u.icon("check", b.x + b.w - 34.0, b.y + 12.0, 18.0, t.leaf);
                    }
                    u.state(k, on);
                    u.focus_ring(k, b.grow(-3.0), 10.0);
                    if chosen {
                        self.version = Some(v.clone());
                    }
                }
                u.clip_to(None);
            }
        }
        let ready = matches!(self.versions, Some(Ok(_))) && self.version.is_some() && fits;
        let label = self.version.as_ref().map_or("Create".into(), |v| format!("Create {v}"));
        if u.button("create", r(x, foot, iw, 48.0), Kind::Primary, None, &label, "", ready) {
            self.create();
        }
    }
    pub(super) fn create(&mut self) {
        let v = if self.loader == Loader::Horizon {
            "26.4.1".to_string()
        } else {
            let Some(v) = self.version.clone() else { return };
            v
        };
        let typed = self.name.text.trim().to_string();
        let biome = self.free_biome();
        let name = if !typed.is_empty() {
            typed
        } else if self.loader == Loader::Horizon {
            "Horizon".into()
        } else if self.loader == Loader::Vanilla {
            v.clone()
        } else {
            format!("{} {v}", self.loader.label())
        };
        match self.store.create(&name, &v, self.loader) {
            Ok(mut i) => {
                i.biome = biome;
                if self.fresh.at > 0 {
                    i.loader_version = self.fresh.of.as_ref().and_then(|k| self.fresh.loaders.get(k)).and_then(|l| l.as_ref().ok()).and_then(|l| l.get(self.fresh.at - 1)).map(|l| l.id.clone());
                }
                if let Err(e) = self.store.save_instance(&i) {
                    self.say(e);
                }
                if let Some(o) = self.store.instances.iter_mut().find(|o| o.id == i.id) {
                    *o = i.clone();
                }
                self.sheet = None;
                self.select(&i.id);
            }
            Err(e) => self.say(e),
        }
    }

    pub(super) fn look_for_profiles(&mut self) {
        self.fresh.found = None;
        self.later(find_profiles, |a, f| a.fresh.found = Some(f));
    }
    pub(super) fn import_sheet(&mut self, u: &mut Ui, x: f32, y: f32, iw: f32, foot: f32) {
        let t = u.theme;
        u.block("Copies an instance from another launcher on this PC. The original stays as it is.", x, y, iw, 15.0, false, t.soft);
        let v = r(x - 12.0, y + 50.0, iw + 24.0, foot - y - 66.0);
        match self.fresh.found.clone() {
            None => u.text("Looking for other launchers", x, v.y + 10.0, iw, 15.0, false, t.soft),
            Some(f) if f.is_empty() => {
                u.block("No other launcher's instances found. Overgrove looks for Minecraft Launcher, Prism, MultiMC, the Modrinth App, CurseForge, ATLauncher and GDLauncher.", x, v.y + 10.0, iw, 15.0, false, t.soft);
            }
            Some(f) => {
                const ROW: f32 = 64.0;
                let off = u.scroll("found", v, f.len() as f32 * ROW);
                u.clip_to(Some(v));
                for (n, p) in f.iter().enumerate().skip((off / ROW) as usize).take((v.h / ROW) as usize + 2) {
                    let b = r(v.x, v.y + n as f32 * ROW - off, v.w - 8.0, ROW);
                    let bw = u.button_width("Copy", false, false);
                    u.text(&p.name, b.x + 12.0, b.y + 12.0, b.w - bw - 40.0, 16.0, true, t.ink);
                    let version = if p.version.is_empty() { "newest release" } else { &p.version };
                    u.text(&format!("{}, {} {version}, {}", p.launcher, p.loader.label(), manage::megabytes(p.size)), b.x + 12.0, b.y + 35.0, b.w - bw - 40.0, 13.0, false, t.soft);
                    let key = p.path.to_string_lossy().into_owned();
                    if u.button(&key, r(b.x + b.w - bw - 10.0, b.y + 11.0, bw, 42.0), Kind::Quiet, None, "Copy", "", !self.busy(&key)) {
                        let (p, biome) = (p.clone(), self.free_biome());
                        self.sheet = None;
                        self.job(&key, &format!("Copying {}", p.name), move |tick| {
                            let mut s = Store::open();
                            let mut i = import_found(&mut s, &p, tick)?;
                            i.biome = biome;
                            s.save_instance(&i)?;
                            Ok(i)
                        }, |a, i| a.welcome_in(i));
                        self.jobs.makes_instance(&key);
                    }
                }
                u.clip_to(None);
            }
        }
        let half = (iw - 8.0) / 2.0;
        if u.button("import code", r(x, foot, half, 48.0), Kind::Quiet, Some("copy"), "Paste a code", "From a friend who chose Copy share code in Options", !self.busy("from code")) {
            self.build_from_code();
            return;
        }
        if u.button("import file", r(x + half + 8.0, foot, half, 48.0), Kind::Primary, Some("folder"), "Open a file", "A modpack or an instance", true) {
            if let Some(f) = win::pick(self.hwnd, "Open a modpack or instance", "Modpacks and instances (*.mrpack, *.zip)|*.mrpack;*.zip") {
                self.sheet = None;
                self.bring(f);
            }
        }
    }
    pub(super) fn bring(&mut self, f: PathBuf) {
        let biome = self.free_biome();
        let name = f.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let key = f.to_string_lossy().into_owned();
        self.job(&key, &format!("Opening {name}"), move |tick| {
            let mut s = Store::open();
            let mut i = import_file(&mut s, &f, tick)?;
            i.biome = biome;
            s.save_instance(&i)?;
            Ok(i)
        }, |a, i| a.welcome_in(i));
        self.jobs.makes_instance(&key);
    }
}
