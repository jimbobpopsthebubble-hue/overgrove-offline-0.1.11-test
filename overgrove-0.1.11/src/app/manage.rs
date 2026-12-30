//! One instance up close: what is in it, its worlds, pictures, log and options.
use super::*;
use crate::modrinth::Kind as What;
use std::{fs, io, time::SystemTime};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Content,
    Worlds,
    Pictures,
    Log,
    Options,
}
pub struct World {
    folder: String,
    size: u64,
    played: Option<SystemTime>,
}
pub struct Backup {
    file: PathBuf,
    world: String,
    made: SystemTime,
    size: u64,
}
#[derive(Default)]
pub struct Manage {
    pub tab: Option<Tab>,
    of: String,
    worlds: Option<(Vec<World>, Vec<Backup>)>,
    shots: Option<Vec<PathBuf>>,
    log: Option<Vec<String>>,
    crashes: Option<Vec<(PathBuf, SystemTime)>>,
    javas: Option<Vec<JavaRuntime>>,
    issues: Option<Vec<crate::modrinth::ModIssue>>,
    profile_name: Field,
    adding_profile: bool,
    checking: bool,
    checked: Option<String>,
    name: Field,
    group: Field,
    java: Field,
    args: Field,
    width: Field,
    height: Field,
    loaders: HashMap<(String, Loader), Result<Vec<LoaderVersion>, String>>,
    asked: Option<(String, Loader)>,
}
impl Manage {
    /// After the mods changed as a whole, what was found out about them no longer holds.
    pub fn forget_checks(&mut self) {
        (self.checked, self.issues) = (None, None);
    }
}
pub fn when(t: SystemTime) -> String {
    let [y, m, d, h, n] = win::local(t);
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    format!("{d} {} {y}, {h:02}:{n:02}", MONTHS[(m as usize).clamp(1, 12) - 1])
}
pub fn megabytes(n: u64) -> String {
    if n >= 1 << 30 { format!("{:.1} GB", n as f64 / (1u64 << 30) as f64) } else { if n < 1 << 20 { "under 1 MB".into() } else { format!("{} MB", n.div_ceil(1 << 20)) } }
}
pub fn format_playtime(secs: u64) -> String {
    let mins = secs / 60;
    if mins >= 60 { format!("{}h {}m", mins / 60, mins % 60) } else { format!("{mins}m") }
}
fn folder_size(p: &Path) -> u64 {
    fs::read_dir(p).into_iter().flatten().flatten().map(|e| match e.file_type() {
        Ok(t) if t.is_dir() => folder_size(&e.path()),
        Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
        _ => 0,
    }).sum()
}
fn files(root: &Path, at: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    for e in fs::read_dir(at)? {
        let e = e?;
        let t = e.file_type()?;
        if t.is_dir() {
            files(root, &e.path(), out)?;
        } else if t.is_file() && e.file_name() != "session.lock" {
            out.push(e.path().strip_prefix(root).unwrap_or(&e.path()).to_path_buf());
        }
    }
    Ok(())
}
/// A world as a .zip next to the instance, never inside it, so deleting the instance keeps the backups.
fn back_up(world: &Path, to: &Path, tick: jobs::Tick) -> Result<(), String> {
    let e = |e: &dyn std::fmt::Display| format!("The backup stopped: {e}");
    let mut list = vec![];
    files(world, world, &mut list).map_err(|x| e(&x))?;
    fs::create_dir_all(to.parent().unwrap_or(to)).map_err(|x| e(&x))?;
    let part = to.with_extension("part");
    let done = (|| {
        let mut z = zip::ZipWriter::new(io::BufWriter::new(fs::File::create(&part).map_err(|x| e(&x))?));
        let o = zip::write::SimpleFileOptions::default().large_file(true);
        for (n, f) in list.iter().enumerate() {
            if !tick(&format!("File {} of {}", n + 1, list.len()), n as f32 / list.len() as f32) {
                return Err(crate::net::CANCELLED.to_string());
            }
            z.start_file(f.to_string_lossy().replace('\\', "/"), o).map_err(|x| e(&x))?;
            let mut from = fs::File::open(world.join(f)).map_err(|x| e(&x))?;
            io::copy(&mut from, &mut z).map_err(|_| "Minecraft is using this world. Leave the world, then back it up.".to_string())?;
        }
        z.finish().map_err(|x| e(&x))?;
        Ok(())
    })();
    match done {
        Ok(()) => fs::rename(&part, to).map_err(|x| e(&x)),
        Err(x) => {
            let _ = fs::remove_file(&part);
            Err(x)
        }
    }
}
/// Always into a new folder: no world is ever replaced.
fn restore(zip: &Path, saves: &Path, name: &str, tick: jobs::Tick) -> Result<String, String> {
    let e = |e: &dyn std::fmt::Display| format!("The backup could not be opened: {e}");
    let mut z = zip::ZipArchive::new(io::BufReader::new(fs::File::open(zip).map_err(|x| e(&x))?)).map_err(|x| e(&x))?;
    fs::create_dir_all(saves).map_err(|x| e(&x))?;
    let mut folder = format!("{name} (restored)");
    for n in 2.. {
        match fs::create_dir(saves.join(&folder)) {
            Ok(()) => break,
            Err(x) if x.kind() == io::ErrorKind::AlreadyExists && n < 1000 => folder = format!("{name} (restored {n})"),
            Err(x) => return Err(e(&x)),
        }
    }
    let to = saves.join(&folder);
    let done = (|| {
        let all = z.len();
        for n in 0..all {
            if !tick(&format!("File {} of {all}", n + 1), n as f32 / all as f32) {
                return Err(crate::net::CANCELLED.to_string());
            }
            let mut f = z.by_index(n).map_err(|x| e(&x))?;
            let Some(rel) = f.enclosed_name() else { continue };
            let p = to.join(rel);
            if f.is_dir() {
                continue;
            }
            fs::create_dir_all(p.parent().unwrap_or(&to)).map_err(|x| e(&x))?;
            io::copy(&mut f, &mut fs::File::create(&p).map_err(|x| e(&x))?).map_err(|x| e(&x))?;
        }
        Ok(())
    })();
    if let Err(x) = done {
        // Only the folder made a moment ago.
        let _ = fs::remove_dir_all(&to);
        return Err(x);
    }
    Ok(folder)
}
/// What went wrong, in words, when the log says something known.
fn diagnose(log: &str) -> Option<&'static str> {
    const KNOWN: [(&str, &str); 9] = [
        ("OutOfMemoryError", "Minecraft ran out of memory. Give this instance more in Options."),
        ("Incompatible mods found", "Some mods don't fit together. The lines below name them; update or turn one off in Content."),
        ("ModResolutionException", "Some mods don't fit together. The lines below name them; update or turn one off in Content."),
        ("Missing or unsupported mandatory dependencies", "A mod needs another mod that isn't here. The lines below name it; add it from Browse."),
        ("requires any version of", "A mod needs another mod that isn't here. The lines below name it; add it from Browse."),
        ("Pixel format not accelerated", "The graphics driver could not start the game. Update your graphics driver."),
        ("GLFW error 65542", "The graphics driver could not start the game. Update your graphics driver."),
        ("UnsupportedClassVersionError", "This needs a different Java. Clear the Java choice in Options to use the right one."),
        ("Could not reserve enough space", "This PC doesn't have that much free memory. Give the instance less in Options."),
    ];
    KNOWN.iter().find(|k| log.contains(k.0)).map(|k| k.1)
}

impl App {
    pub(super) fn tab(&mut self, t: Tab) {
        let Some(i) = self.current().cloned() else { return };
        self.manage.tab = Some(t);
        self.manage.of = i.id.clone();
        self.reload_items();
        let game = self.store.game_dir(&i.id);
        match t {
            Tab::Content => {
                self.mods.hunt = self.place(&i).hunt();
                // Horizon's library takes mods back, so its instances are looked at without being asked, once each time Overgrove runs.
                if i.loader == Loader::Horizon && self.mods.looked.insert(i.id.clone()) {
                    self.check_updates();
                }
            }
            Tab::Worlds => self.read_worlds(),
            Tab::Pictures => {
                let game_shots = game.clone();
                self.later(
                    move || {
                        let mut s: Vec<(SystemTime, PathBuf)> = fs::read_dir(game_shots.join("screenshots")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "png")).filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p))).collect();
                        s.sort_by(|a, b| b.cmp(a));
                        s.into_iter().map(|s| s.1).collect()
                    },
                    |a, s| a.manage.shots = Some(s),
                );
            }
            Tab::Log => {
                let ours = self.store.log_path(&i.id);
                let game_crashes = game.clone();
                self.later(
                    move || {
                        use io::{Read, Seek};
                        // The game's own log is plain text; ours also has what happened before the game could write.
                        let own = game.join("logs").join("latest.log");
                        let newer = |a: &Path, b: &Path| a.metadata().and_then(|m| m.modified()).ok() >= b.metadata().and_then(|m| m.modified()).ok().map(|t| t - std::time::Duration::from_secs(20));
                        let p = if own.exists() && newer(&own, &ours) { own } else { ours };
                        let mut b = vec![];
                        if let Ok(mut f) = fs::File::open(p) {
                            let n = f.metadata().map_or(0, |m| m.len());
                            let _ = f.seek(io::SeekFrom::Start(n.saturating_sub(200 << 10)));
                            let _ = f.read_to_end(&mut b);
                        }
                        String::from_utf8_lossy(&b).lines().map(|l| l.replace('\t', "    ").chars().take(400).collect()).collect::<Vec<String>>()
                    },
                    |a, l| a.manage.log = Some(l),
                );
                self.later(
                    move || {
                        let mut c: Vec<(SystemTime, PathBuf)> = fs::read_dir(game_crashes.join("crash-reports"))
                            .into_iter()
                            .flatten()
                            .flatten()
                            .map(|e| e.path())
                            .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("txt")))
                            .filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p)))
                            .collect();
                        c.sort_by(|a, b| b.cmp(a));
                        c.into_iter().map(|(t, p)| (p, t)).collect()
                    },
                    |a, c| a.manage.crashes = Some(c),
                );
            }
            Tab::Options => {
                let m = &mut self.manage;
                m.name.set(&i.name);
                m.group.set(&i.group);
                m.java.set(i.java.as_deref().unwrap_or(""));
                m.args.set(&i.jvm_args);
                m.width.set(&i.window.map_or(String::new(), |w| w[0].to_string()));
                m.height.set(&i.window.map_or(String::new(), |w| w[1].to_string()));
                let root = self.store.root.clone();
                self.later(move || detect_javas(&root), |a, j| a.manage.javas = Some(j));
            }
        }
    }
    fn read_worlds(&mut self) {
        let Some(i) = self.current() else { return };
        let (game, backups) = (self.store.game_dir(&i.id), self.store.root.join("backups").join(&i.id));
        self.later(
            move || {
                let mut w: Vec<World> = fs::read_dir(game.join("saves")).into_iter().flatten().flatten().filter(|e| e.path().join("level.dat").exists()).map(|e| World { folder: e.file_name().to_string_lossy().into_owned(), size: folder_size(&e.path()), played: e.path().join("level.dat").metadata().and_then(|m| m.modified()).ok() }).collect();
                w.sort_by_key(|w| std::cmp::Reverse(w.played));
                let mut b: Vec<Backup> = fs::read_dir(&backups).into_iter().flatten().flatten().flat_map(|d| {
                    let world = d.file_name().to_string_lossy().into_owned();
                    fs::read_dir(d.path()).into_iter().flatten().flatten().filter(|f| f.path().extension().is_some_and(|x| x == "zip")).filter_map(move |f| Some(Backup { file: f.path(), world: world.clone(), made: f.metadata().ok()?.modified().ok()?, size: f.metadata().ok()?.len() }))
                }).collect();
                b.sort_by_key(|b| std::cmp::Reverse(b.made));
                (w, b)
            },
            |a, w| a.manage.worlds = Some(w),
        );
    }
    /// Asks Modrinth about newer versions of everything here, and names files it knows.
    pub(super) fn check_updates(&mut self) {
        let Some(i) = self.current().cloned() else { return };
        if self.manage.checking || self.items.is_empty() {
            return;
        }
        self.manage.checking = true;
        let place = self.place(&i);
        let is_horizon = i.loader == Loader::Horizon;
        let id_updates = i.id.clone();
        self.later(
            move || (id_updates, if is_horizon { crate::horizon_mods::check_updates(&place) } else { place.check() }),
            |a, (of, r)| {
                a.manage.checking = false;
                match r {
                    Ok(items) if a.items_of == of => {
                        let n = items.iter().filter(|i| i.newer.is_some()).count();
                        a.manage.checked = Some(if n == 0 { "Everything is up to date".into() } else { format!("{} to update", count(n as u64, "thing")) });
                        if let Some(i) = items.iter().find(|i| !i.withdrawn.is_empty()) {
                            a.say(format!("Horizon's library withdrew {}, so it is switched off. {}", i.title, i.withdrawn));
                        }
                        a.items = items;
                    }
                    Ok(_) => {}
                    Err(e) => a.say(e),
                }
            },
        );
        if !is_horizon {
            let place2 = self.place(&i);
            let id_issues = i.id.clone();
            self.later(
                move || (id_issues, place2.check_issues()),
                |a, (of, r)| {
                    if a.items_of == of {
                        if let Ok(list) = r {
                            a.manage.issues = Some(list);
                        }
                    }
                },
            );
        }
    }
    pub(super) fn update(&mut self, which: Vec<Item>) {
        let Some(i) = self.current().cloned() else { return };
        let why = if let [one] = &which[..] { format!("Before updating {}", one.title) } else { format!("Before updating {} things", which.len()) };
        if let Err(e) = self.place(&i).keep(&i, &why) {
            self.say(e);
            return;
        }
        let is_horizon = i.loader == Loader::Horizon;
        for n in which {
            let Some(v) = n.newer.clone() else { continue };
            let place = self.place(&i);
            let world = n.file.strip_prefix("saves/").and_then(|f| f.split_once('/')).map(|f| f.0.to_string());
            let (kind, project) = (n.kind, n.project.clone());
            let item = n.clone();
            self.job(
                &project.clone(),
                &format!("Updating {}", n.title),
                move |tick| {
                    if is_horizon {
                        crate::horizon_mods::install(&place, &crate::horizon_mods::fetch_index(place.root())?, &item.project, tick).map(|()| vec![item.title.clone()])
                    } else {
                        place.install(kind, &project, Some(*v), world.as_deref(), tick)
                    }
                },
                |a, _| {
                    a.manage.checked = None;
                    a.reload_items();
                },
            );
        }
    }

    /// The large panel beside the list of instances.
    pub(super) fn manage(&mut self, u: &mut Ui, c: Rect, i: &Instance) {
        let t = u.theme;
        let Some(tab) = self.manage.tab else { return };
        if self.manage.of != i.id {
            (self.manage.worlds, self.manage.shots, self.manage.log, self.manage.crashes, self.manage.javas, self.manage.issues, self.manage.checked) = (None, None, None, None, None, None, None);
            self.manage.adding_profile = false;
            self.tab(tab);
        }
        u.panel(c, 28.0);
        let pw = u.button_width("Play", true, false);
        let x = c.x + c.w - 20.0 - pw;
        if u.button("play managed", r(x - 50.0, c.y + 20.0, pw, 44.0), Kind::Primary, Some("play"), "Play", "", true) {
            self.start(&i.id, None);
        }
        if u.button("done managing", r(c.x + c.w - 62.0, c.y + 20.0, 44.0, 44.0), Kind::Ghost, Some("close"), "", "Done", true) {
            self.manage.tab = None;
        }
        self.block_icon(u, &i.biome, c.x + 20.0, c.y + 20.0, 44.0);
        u.text(&i.name, c.x + 76.0, c.y + 20.0, x - c.x - 134.0, 19.0, true, t.ink);
        u.text(&describe(i), c.x + 76.0, c.y + 45.0, x - c.x - 134.0, 13.0, false, t.soft);
        let mut x = c.x + 18.0;
        for q in [Tab::Content, Tab::Worlds, Tab::Pictures, Tab::Log, Tab::Options] {
            let n = format!("{q:?}");
            let cw = u.measure(&n, 15.0, true) + 24.0;
            if self.choice(u, &n, r(x, c.y + 80.0, cw, 38.0), q == tab) {
                u.scroll_to("managed", 0.0);
                self.tab(q);
            }
            x += cw + 2.0;
        }
        let v = r(c.x + 12.0, c.y + 130.0, c.w - 24.0, c.h - 142.0);
        match tab {
            Tab::Content => self.content(u, v, i),
            Tab::Worlds => self.worlds(u, v, i),
            Tab::Pictures => self.pictures(u, v, i),
            Tab::Log => self.log(u, v, i),
            Tab::Options => self.options(u, v, i),
        }
    }

    fn content(&mut self, u: &mut Ui, v: Rect, i: &Instance) {
        let t = u.theme;
        let bw = u.button_width("Add", true, false);
        let mut x = v.x + v.w - 8.0 - bw;
        if u.button("add content", r(x, v.y, bw, 42.0), Kind::Primary, Some("plus"), "Add", "", true) {
            self.go(Page::Browse);
        }
        let ow = u.button_width("Optimize", true, false);
        x -= ow + 6.0;
        if u.button("optimize", r(x, v.y, ow, 42.0), Kind::Quiet, Some("bolt"), "Optimize", "", true) {
            self.open(Sheet::Optimize);
        }
        x -= 48.0;
        if u.button("earlier setups", r(x, v.y, 42.0, 42.0), Kind::Quiet, Some("undo"), "", "Earlier mod setups", true) {
            self.open(Sheet::Earlier);
        }
        let new: Vec<Item> = self.items.iter().filter(|i| i.newer.is_some()).cloned().collect();
        let (label, on) = if self.manage.checking { ("Checking".to_string(), false) } else if new.is_empty() { ("Check updates".into(), !self.items.is_empty()) } else { (format!("Update all ({})", new.len()), true) };
        let cw = u.button_width(&label, true, false);
        x -= cw + 6.0;
        if u.button("updates", r(x, v.y, cw, 42.0), if new.is_empty() { Kind::Quiet } else { Kind::Primary }, Some("sync"), &label, "", on) {
            if new.is_empty() { self.check_updates() } else { self.update(new) }
        }
        let words = self.manage.checked.clone().unwrap_or_else(|| match self.items.len() { 0 => String::new(), n => count(n as u64, "thing").to_string() });
        u.text(&words, v.x + 12.0, v.y + 12.0, x - v.x - 20.0, 14.0, false, t.soft);
        let mut top_y = v.y + 50.0;
        // Visual Profiles (One-Click Loadouts)
        if !self.items.is_empty() {
            let mut px = v.x + 8.0;
            let profiles = i.profiles.clone();
            for prof in &profiles {
                let cw = u.measure(&prof.name, 13.0, true) + 20.0;
                if px + cw > v.x + v.w - 110.0 {
                    break;
                }
                let on = i.active_profile == prof.name;
                if self.choice(u, &prof.name, r(px, top_y, cw, 32.0), on) {
                    let place = self.place(i);
                    let mut errs = false;
                    for item in &self.items {
                        let want_off = prof.disabled_files.contains(&item.file);
                        if item.off != want_off {
                            if place.toggle(item).is_err() {
                                errs = true;
                            }
                        }
                    }
                    let pname = prof.name.clone();
                    self.record(|inst| inst.active_profile = pname.clone());
                    self.reload_items();
                    if errs {
                        self.say("Some items could not be toggled because the game is using them.");
                    } else {
                        self.say(format!("Applied preset \"{}\".", prof.name));
                    }
                }
                px += cw + 4.0;
            }
            if !i.active_profile.is_empty() && profiles.iter().any(|p| p.name == i.active_profile) {
                if u.button("del preset", r(px, top_y, 32.0, 32.0), Kind::Ghost, Some("trash"), "", "Delete active preset", true) {
                    let active = i.active_profile.clone();
                    self.record(|inst| {
                        inst.profiles.retain(|p| p.name != active);
                        inst.active_profile.clear();
                    });
                }
                px += 36.0;
            }
            if self.manage.adding_profile {
                let sw = u.button_width("Save", false, false);
                let fw = (v.x + v.w - 16.0 - px - sw - 6.0).clamp(90.0, 170.0);
                let enter = u.field("preset name", r(px, top_y, fw, 32.0), &mut self.manage.profile_name, "Preset name", None);
                let can_save = !self.manage.profile_name.text.trim().is_empty();
                if (u.button("save preset", r(px + fw + 6.0, top_y, sw, 32.0), Kind::Primary, None, "Save", "", can_save) || enter) && can_save {
                    let pname = self.manage.profile_name.text.trim().to_string();
                    let disabled_files: Vec<String> = self.items.iter().filter(|it| it.off).map(|it| it.file.clone()).collect();
                    self.record(|inst| {
                        inst.profiles.retain(|p| p.name != pname);
                        inst.profiles.push(overgrove_core::VisualProfile { name: pname.clone(), disabled_files });
                        inst.active_profile = pname;
                    });
                    self.manage.profile_name.set("");
                    self.manage.adding_profile = false;
                }
            } else {
                let pw = u.button_width("Save preset", true, false);
                if u.button("new preset", r(px, top_y, pw, 32.0), Kind::Quiet, Some("plus"), "Save preset", "", true) {
                    self.manage.adding_profile = true;
                    self.manage.profile_name.set("");
                }
                // The first list has no row of its own yet.
                let lw = u.button_width("New list", true, false);
                if i.lists.is_empty() && u.button("first list", r(px + pw + 6.0, top_y, lw, 32.0), Kind::Quiet, Some("plus"), "New list", "Things you switch on and off together", true) {
                    self.open(Sheet::List(None));
                }
            }
            top_y += 40.0;
        }
        if !self.items.is_empty() && !i.lists.is_empty() {
            top_y += self.lists_row(u, v.x + 8.0, top_y, v.w - 16.0, i);
        }
        // A search leaves mods off, so it stays in sight until it ends.
        if self.mods.hunt.is_some() {
            u.fill(r(v.x + 8.0, top_y, v.w - 16.0, 50.0), 15.0, t.sunk);
            let bw = u.button_width("Continue", false, false);
            u.text("Looking for the broken mod, so some are off.", v.x + 22.0, top_y + 16.0, v.w - bw - 60.0, 14.0, true, t.ink);
            if u.button("continue hunt", r(v.x + v.w - 16.0 - bw, top_y + 8.0, bw, 34.0), Kind::Primary, None, "Continue", "", true) {
                self.open(Sheet::Hunt);
            }
            top_y += 58.0;
        }
        // Mod Conflict & Missing Dependency Banner
        if let Some(issues) = self.manage.issues.clone().filter(|list| !list.is_empty()) {
            let shown = issues.len().min(3);
            let missing_ids: Vec<(String, String)> = issues
                .iter()
                .filter(|x| x.kind == crate::modrinth::IssueKind::MissingRequired)
                .map(|x| (x.target_id.clone(), x.target_title.clone()))
                .collect();
            let bh = 22.0 + shown as f32 * 22.0 + if missing_ids.is_empty() { 0.0 } else { 10.0 };
            u.fill(r(v.x + 8.0, top_y, v.w - 16.0, bh), 15.0, t.sunk);
            let iw_btn = if missing_ids.is_empty() { 0.0 } else { u.button_width("Install missing", false, false) + 12.0 };
            for (idx, issue) in issues.iter().take(3).enumerate() {
                let msg = match issue.kind {
                    crate::modrinth::IssueKind::MissingRequired => format!("{} requires {}", issue.source_title, issue.target_title),
                    crate::modrinth::IssueKind::Incompatible => format!("{} conflicts with {}", issue.source_title, issue.target_title),
                };
                u.text(&msg, v.x + 20.0, top_y + 11.0 + idx as f32 * 22.0, v.w - 40.0 - iw_btn, 13.0, true, t.bad);
            }
            if !missing_ids.is_empty() {
                let bw = u.button_width("Install missing", false, false);
                if u.button("install missing deps", r(v.x + v.w - 18.0 - bw, top_y + (bh - 34.0) / 2.0, bw, 34.0), Kind::Primary, None, "Install missing", "", !self.busy("install deps")) {
                    let place = self.place(i);
                    self.job(
                        "install deps",
                        "Installing missing dependencies",
                        move |tick| {
                            let mut added = Vec::new();
                            for (pid, _) in missing_ids {
                                added.extend(place.install(What::Mod, &pid, None, None, tick)?);
                            }
                            Ok(added)
                        },
                        |a, _| {
                            a.manage.issues = None;
                            a.reload_items();
                        },
                    );
                }
            }
            top_y += bh + 8.0;
        }
        let view = r(v.x, top_y, v.w, (v.y + v.h - top_y).max(60.0));
        if self.items.is_empty() {
            let s = if i.loader == Loader::Vanilla { "Nothing added yet. Resource packs work as it is; the first mod you choose also sets up a mod loader." } else { "Nothing added yet. Choose Add to find mods, packs and shaders." };
            u.block(s, view.x + 12.0, view.y + 12.0, view.w - 24.0, 15.0, false, t.soft);
            return;
        }
        const ROW: f32 = 62.0;
        let horizon = i.loader == Loader::Horizon;
        // Headings take a row of their own.
        let mut rows: Vec<Option<Item>> = vec![];
        let mut heads = vec![];
        for k in [What::Mod, What::ResourcePack, What::Shader, What::DataPack] {
            let these: Vec<Item> = self.items.iter().filter(|i| i.kind == k).cloned().collect();
            if !these.is_empty() {
                heads.push((rows.len(), format!("{}, {}", k.plural(), these.len())));
                rows.push(None);
                rows.extend(these.into_iter().map(Some));
            }
        }
        let off = u.scroll("managed", view, rows.len() as f32 * ROW);
        u.clip_to(Some(view));
        for (n, i) in rows.iter().enumerate().skip((off / ROW) as usize).take((view.h / ROW) as usize + 2) {
            let b = r(view.x, view.y + n as f32 * ROW - off, view.w - 10.0, ROW);
            let Some(i) = i else {
                let h = &heads.iter().find(|h| h.0 == n).unwrap().1;
                u.text(h, b.x + 12.0, b.y + 32.0, b.w - 24.0, 15.0, true, t.ink);
                continue;
            };
            let outer = u.alpha;
            if i.off {
                u.alpha *= 0.55;
            }
            self.picture(u, i.icon.as_deref().unwrap_or(""), 96, r(b.x + 12.0, b.y + 9.0, 44.0, 44.0), 11.0);
            let tw = b.w - if i.newer.is_some() { 296.0 } else { 250.0 };
            u.text(&i.title, b.x + 70.0, b.y + 12.0, tw, 15.0, true, t.ink);
            let line = if !i.withdrawn.is_empty() { format!("{} {}", if i.off { "Switched off." } else { "Withdrawn." }, i.withdrawn) } else { match (&i.newer, i.number.is_empty()) { (Some(v), _) => format!("{} can become {}", i.number, v.version_number), (_, true) => "Added by hand".into(), _ => i.number.clone() } };
            u.text(&line, b.x + 70.0, b.y + 34.0, tw, 13.0, false, if !i.withdrawn.is_empty() { t.bad } else if i.newer.is_some() { t.leaf } else { t.soft });
            u.alpha = outer;
            let mut x = b.x + b.w - 50.0;
            if u.button(&format!("bin {}", i.file), r(x, b.y + 10.0, 42.0, 42.0), Kind::Ghost, Some("trash"), "", &format!("Remove {}", i.title), true) {
                let of = self.current().cloned();
                if let Some(e) = of.and_then(|o| self.place(&o).remove(i).err()) {
                    self.say(e);
                }
                self.reload_items();
            }
            if i.newer.is_some() {
                x -= 46.0;
                if u.button(&format!("new {}", i.file), r(x, b.y + 10.0, 42.0, 42.0), Kind::Ghost, Some("sync"), "", &format!("Update {}", i.title), !self.busy(&i.project)) {
                    self.update(vec![i.clone()]);
                }
            }
            if i.newer.is_some() && !horizon && u.button(&format!("news {}", i.file), r(b.x + b.w - 212.0, b.y + 10.0, 42.0, 42.0), Kind::Ghost, Some("news"), "", &format!("What's new in {}", i.title), true) {
                self.show_changes(i);
            }
            if u.switch(&format!("on {}", i.file), r(b.x + b.w - 170.0 + if i.newer.is_some() { 0.0 } else { 46.0 }, b.y + 9.0, 70.0, 44.0), "", "", !i.off) {
                let of = self.current().cloned();
                if let Some(e) = of.and_then(|o| self.place(&o).toggle(i).err()) {
                    self.say(e);
                }
                self.reload_items();
            }
            u.named(id(&format!("on {}", i.file)), &format!("{} is on", i.title));
        }
        u.clip_to(None);
    }

    fn worlds(&mut self, u: &mut Ui, v: Rect, i: &Instance) {
        let t = u.theme;
        let Some((worlds, backups)) = self.manage.worlds.take() else {
            u.text("Reading your worlds", v.x + 12.0, v.y + 12.0, v.w, 15.0, false, t.soft);
            return;
        };
        let game = self.store.game_dir(&i.id);
        if worlds.is_empty() && backups.is_empty() {
            u.block("No worlds yet. Those you make in Minecraft appear here, and you can back them up.", v.x + 12.0, v.y + 12.0, v.w - 24.0, 15.0, false, t.soft);
        }
        const ROW: f32 = 66.0;
        let gap = if backups.is_empty() { 0.0 } else { 50.0 };
        let off = u.scroll("managed", v, (worlds.len() + backups.len()) as f32 * ROW + gap);
        u.clip_to(Some(v));
        let mut y = v.y - off;
        for w in &worlds {
            let b = r(v.x, y, v.w - 10.0, ROW);
            y += ROW;
            let bw = u.button_width("Back up", false, false);
            u.text(&w.folder, b.x + 12.0, b.y + 13.0, b.w - bw - 90.0, 16.0, true, t.ink);
            u.text(&format!("{}, {}", w.played.map_or("Never saved".into(), when), megabytes(w.size)), b.x + 12.0, b.y + 37.0, b.w - bw - 90.0, 13.0, false, t.soft);
            if u.button(&format!("world {}", w.folder), r(b.x + b.w - 50.0, b.y + 12.0, 42.0, 42.0), Kind::Ghost, Some("folder"), "", "Open folder", true) {
                win::open(&game.join("saves").join(&w.folder));
            }
            let key = format!("back up {}", w.folder);
            if u.button(&key, r(b.x + b.w - 58.0 - bw, b.y + 12.0, bw, 42.0), Kind::Quiet, None, "Back up", "", !self.busy(&key)) {
                let [y, m, d, h, n] = win::local(SystemTime::now());
                let to = self.store.root.join("backups").join(&i.id).join(&w.folder).join(format!("{y}-{m:02}-{d:02} {h:02}.{n:02}.zip"));
                let from = game.join("saves").join(&w.folder);
                let name = w.folder.clone();
                self.job(&key, &format!("Backing up {name}"), move |tick| back_up(&from, &to, tick), move |a, _| {
                    a.read_worlds();
                    a.say(format!("{name} is backed up."));
                });
            }
        }
        if !backups.is_empty() {
            u.text("Backups", v.x + 12.0, y + 18.0, v.w - 24.0, 15.0, true, t.ink);
            y += gap;
        }
        for w in &backups {
            let b = r(v.x, y, v.w - 10.0, ROW);
            y += ROW;
            let bw = u.button_width("Restore", false, false);
            u.text(&w.world, b.x + 12.0, b.y + 13.0, b.w - bw - 90.0, 16.0, true, t.ink);
            u.text(&format!("{}, {}", when(w.made), megabytes(w.size)), b.x + 12.0, b.y + 37.0, b.w - bw - 90.0, 13.0, false, t.soft);
            let key = format!("restore {}", w.file.display());
            if u.button(&format!("bin {}", w.file.display()), r(b.x + b.w - 50.0, b.y + 12.0, 42.0, 42.0), Kind::Ghost, Some("trash"), "", "Move backup to the Recycle Bin", true) {
                if let Err(e) = win::recycle(&w.file) {
                    self.say(e);
                }
                self.read_worlds();
            }
            if u.button(&key, r(b.x + b.w - 58.0 - bw, b.y + 12.0, bw, 42.0), Kind::Quiet, None, "Restore", "", !self.busy(&key)) {
                let (file, saves, name) = (w.file.clone(), game.join("saves"), w.world.clone());
                self.job(&key, &format!("Restoring {name}"), move |tick| restore(&file, &saves, &name, tick), |a, folder| {
                    a.read_worlds();
                    a.say(format!("Restored as {folder}. Your other worlds are untouched."));
                });
            }
        }
        u.clip_to(None);
        self.manage.worlds = Some((worlds, backups));
    }

    fn pictures(&mut self, u: &mut Ui, v: Rect, i: &Instance) {
        let t = u.theme;
        let game = self.store.game_dir(&i.id);
        let rw = u.button_width("Refresh", true, false);
        let ow = u.button_width("Open folder", true, false);
        if u.button("refresh shots", r(v.x + v.w - 8.0 - rw, v.y, rw, 36.0), Kind::Quiet, Some("sync"), "Refresh", "", true) {
            self.tab(Tab::Pictures);
        }
        if u.button("open shots dir", r(v.x + v.w - 14.0 - rw - ow, v.y, ow, 36.0), Kind::Quiet, Some("folder"), "Open folder", "", true) {
            let dir = game.join("screenshots");
            let _ = fs::create_dir_all(&dir);
            win::open(&dir);
        }
        let Some(shots) = self.manage.shots.clone() else {
            u.text("Looking for screenshots", v.x + 12.0, v.y + 46.0, v.w, 15.0, false, t.soft);
            return;
        };
        let count_text = match shots.len() {
            0 => "No screenshots yet".into(),
            n => count(n as u64, "screenshot").to_string(),
        };
        u.text(&count_text, v.x + 12.0, v.y + 10.0, v.w - rw - ow - 36.0, 14.0, false, t.soft);
        let view = r(v.x, v.y + 46.0, v.w, (v.h - 46.0).max(60.0));
        if shots.is_empty() {
            u.block("Press F2 while you play and your screenshots appear here.", view.x + 12.0, view.y + 12.0, view.w - 24.0, 15.0, false, t.soft);
            return;
        }
        let cols = (view.w / 230.0).floor().max(2.0);
        let gw = (view.w - 22.0 - (cols - 1.0) * 10.0) / cols;
        let gh = gw * 9.0 / 16.0;
        let off = u.scroll("managed", view, (shots.len() as f32 / cols).ceil() * (gh + 10.0));
        u.clip_to(Some(view));
        for (n, s) in shots.iter().enumerate() {
            let b = r(view.x + 6.0 + (n as f32 % cols) * (gw + 10.0), view.y + (n as f32 / cols).floor() * (gh + 10.0) - off, gw, gh);
            if b.y + gh < view.y || b.y > view.y + view.h {
                continue;
            }
            let key = s.to_string_lossy();
            self.picture(u, &key, 420, b, 13.0);
            let k = id(&key);
            let (hover, _, chosen) = u.hit(k, b);
            let name = s.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            u.named(k, &format!("Screenshot {name}"));
            u.focus_ring(k, b, 13.0);
            let copy_r = r(b.x + b.w - 40.0, b.y + 8.0, 32.0, 32.0);
            let open_r = r(b.x + b.w - 76.0, b.y + 8.0, 32.0, 32.0);
            if hover || copy_r.has(u.mouse) || open_r.has(u.mouse) {
                u.fill(r(b.x, b.y + b.h - 28.0, b.w, 28.0), 10.0, [t.panel[0], t.panel[1], t.panel[2], 0.85]);
                u.text(&name, b.x + 10.0, b.y + b.h - 22.0, b.w - 20.0, 12.0, true, t.ink);
                if u.button(&format!("copy shot {n}"), copy_r, Kind::Quiet, Some("copy"), "", "Copy image to clipboard", true) {
                    let ok = win::copy_image(s);
                    self.say(if ok { format!("Copied {name} to clipboard.") } else { "Could not copy image to clipboard.".into() });
                } else if u.button(&format!("open shot {n}"), open_r, Kind::Quiet, Some("folder"), "", "Open file", true) {
                    win::open(s);
                }
            } else if chosen {
                win::open(s);
            }
        }
        u.clip_to(None);
    }

    fn log(&mut self, u: &mut Ui, v: Rect, i: &Instance) {
        let t = u.theme;
        let Some(lines) = self.manage.log.take() else {
            u.text("Reading the log", v.x + 12.0, v.y + 12.0, v.w, 15.0, false, t.soft);
            return;
        };
        let mut x = v.x + v.w - 8.0;
        for (key, label, icon) in [("open log", "Open", "folder"), ("share log", "Share", "import"), ("copy log", "Copy", "copy"), ("read log", "Refresh", "sync")] {
            let bw = u.button_width(label, true, false);
            x -= bw;
            if u.button(key, r(x, v.y, bw, 42.0), Kind::Quiet, Some(icon), label, "", (!lines.is_empty() && !self.busy(key)) || key == "read log") {
                match key {
                    "open log" => {
                        let own = self.store.game_dir(&i.id).join("logs").join("latest.log");
                        win::open(&if own.exists() { own } else { self.store.log_path(&i.id) });
                    }
                    "share log" => {
                        let cleaned = crate::report::clean(&lines.join("\n"));
                        self.later(
                            move || -> Result<String, String> {
                                let v: serde_json::Value = crate::net::post_form("https://api.mclo.gs/1/log", &[("content", &cleaned)])?;
                                if v["success"].as_bool() == Some(true) {
                                    v["url"].as_str().map(String::from).ok_or_else(|| "No URL returned from mclo.gs.".into())
                                } else {
                                    Err(v["error"].as_str().unwrap_or("mclo.gs rejected the log.").into())
                                }
                            },
                            |a, r| match r {
                                Ok(url) => {
                                    let _ = win::copy(&url);
                                    a.say(format!("Log link copied: {url}"));
                                }
                                Err(e) => a.say(e),
                            },
                        );
                    }
                    "copy log" => {
                        let ok = win::copy(&crate::report::clean(&lines.join("\r\n")));
                        self.say(if ok { "Copied, without your Windows user name." } else { "Another program is using the clipboard. Try again." });
                    }
                    _ => self.tab(Tab::Log),
                }
            }
            x -= 6.0;
        }
        if i.loader != Loader::Vanilla {
            let (w, bw) = (x - v.x - 6.0, u.button_width("Find the broken mod", true, false));
            let (words, bw) = if bw > w { ("", 42.0) } else { ("Find the broken mod", bw) };
            if u.button("find broken", r(v.x + 4.0, v.y, bw, 42.0), Kind::Quiet, Some("search"), words, "For a game that keeps crashing", true) {
                self.open(Sheet::Hunt);
            }
        }
        let mut top = v.y + 54.0;
        let crashes = self.manage.crashes.clone().unwrap_or_default();
        let crash_sessions = i.sessions.iter().filter(|s| s.crashed).count();
        let total_crashes = crashes.len().max(crash_sessions);
        let stats_h = 54.0 + (crashes.len().min(3) as f32) * 36.0;
        u.fill(r(v.x + 4.0, top, v.w - 12.0, stats_h), 15.0, t.sunk);
        u.text(
            &format!("Playtime: {}  ·  {}  ·  {} sessions  ·  {} crashes", format_playtime(i.total_seconds), ago(i.last_played), i.sessions.len(), total_crashes),
            v.x + 18.0,
            top + 16.0,
            v.w - 40.0,
            13.5,
            true,
            if total_crashes > 0 { t.ink } else { t.soft },
        );
        for (idx, (path, time)) in crashes.iter().take(3).enumerate() {
            let cy = top + 46.0 + idx as f32 * 36.0;
            let cname = path.file_name().unwrap_or_default().to_string_lossy();
            let sw = u.button_width("Share", false, false);
            let ow = u.button_width("Open", false, false);
            u.text(&format!("{cname} · {}", when(*time)), v.x + 18.0, cy + 7.0, v.w - sw - ow - 60.0, 12.5, false, t.bad);
            if u.button(&format!("open crash {idx}"), r(v.x + v.w - 20.0 - ow, cy, ow, 28.0), Kind::Quiet, None, "Open", "", true) {
                win::open(path);
            }
            if u.button(&format!("share crash {idx}"), r(v.x + v.w - 26.0 - ow - sw, cy, sw, 28.0), Kind::Quiet, None, "Share", "", true) {
                let p = path.clone();
                self.later(
                    move || -> Result<String, String> {
                        let raw = fs::read_to_string(&p).map_err(|e| format!("Couldn't read crash report: {e}"))?;
                        let cleaned = crate::report::clean(&raw);
                        let v: serde_json::Value = crate::net::post_form("https://api.mclo.gs/1/log", &[("content", &cleaned)])?;
                        if v["success"].as_bool() == Some(true) {
                            v["url"].as_str().map(String::from).ok_or_else(|| "No URL returned from mclo.gs.".into())
                        } else {
                            Err(v["error"].as_str().unwrap_or("mclo.gs rejected the crash report.").into())
                        }
                    },
                    |a, r| match r {
                        Ok(url) => {
                            let _ = win::copy(&url);
                            a.say(format!("Crash link copied: {url}"));
                        }
                        Err(e) => a.say(e),
                    },
                );
            }
        }
        top += stats_h + 10.0;
        let all = lines.join("\n");
        if let Some(d) = diagnose(&all) {
            let bh = u.block_height(d, v.w - 60.0, 15.0, true) + 28.0;
            u.fill(r(v.x + 4.0, top, v.w - 12.0, bh), 15.0, t.sunk);
            u.block(d, v.x + 20.0, top + 14.0, v.w - 60.0, 15.0, true, t.bad);
            top += bh + 10.0;
        }
        let view = r(v.x + 4.0, top, v.w - 12.0, v.y + v.h - top);
        if lines.is_empty() {
            u.text("Nothing yet. The log fills when you play.", v.x + 12.0, top, v.w - 24.0, 15.0, false, t.soft);
        } else {
            u.fill(view, 15.0, t.sunk);
            let inner = r(view.x + 14.0, view.y + 10.0, view.w - 20.0, view.h - 20.0);
            const ROW: f32 = 19.0;
            // Opens at the end, where the news is.
            if u.last_height("log") != lines.len() as f32 {
                u.set_height("log", lines.len() as f32);
                u.scroll_to("log lines", (lines.len() as f32 * ROW - inner.h).max(0.0));
            }
            let off = u.scroll("log lines", inner, lines.len() as f32 * ROW);
            u.clip_to(Some(inner));
            for (n, l) in lines.iter().enumerate().skip((off / ROW) as usize).take((inner.h / ROW) as usize + 2) {
                let bad = l.contains("ERROR") || l.contains("FATAL") || l.contains("Exception") || l.starts_with("Caused by");
                u.text(l, inner.x, inner.y + n as f32 * ROW - off, inner.w - 12.0, 13.0, false, if bad { t.bad } else { t.ink });
            }
            u.clip_to(None);
        }
        self.manage.log = Some(lines);
    }

    fn options(&mut self, u: &mut Ui, v: Rect, i: &Instance) {
        let t = u.theme;
        let tall = u.last_height("options");
        let off = u.scroll("managed", v, tall);
        u.clip_to(Some(v));
        let top = v.y - off;
        let (x, iw) = (v.x + 10.0, v.w - 30.0);
        let half = (iw - 10.0) / 2.0;
        let mut y = top + 4.0;
        let mut m = std::mem::take(&mut self.manage);
        let mut new = i.clone();
        u.text("Name", x, y, half, 13.0, false, t.soft);
        u.text("Group", x + half + 10.0, y, half, 13.0, false, t.soft);
        u.field("option name", r(x, y + 22.0, half, 44.0), &mut m.name, "Name", None);
        u.field("option group", r(x + half + 10.0, y + 22.0, half, 44.0), &mut m.group, "e.g. Survival, Modpacks", None);
        if !m.name.text.trim().is_empty() {
            new.name = m.name.text.trim().into();
        }
        new.group = m.group.text.trim().into();
        y += 82.0;

        u.text("Minecraft version", x, y, half, 13.0, false, t.soft);
        u.text("Mod loader", x + half + 10.0, y, half, 13.0, false, t.soft);
        let mut all: Vec<String> = match &self.versions { Some(Ok(v)) => v.iter().filter(|v| v.release).map(|v| v.id.clone()).collect(), _ => vec![] };
        if !all.contains(&i.version) {
            all.insert(0, i.version.clone());
        }
        if self.versions.is_none() && m.asked.is_none() {
            let root = self.store.root.clone();
            self.background(move || News::Versions(versions(&root)));
        }
        let at = all.iter().position(|v| *v == i.version).unwrap_or(0);
        if let Some(n) = self.dropdown(u, "option version", r(x, y + 22.0, half, 44.0), "Minecraft version", &all, at) {
            if all[n] != i.version {
                self.open(Sheet::Version(all[n].clone()));
            }
        }
        let names: Vec<String> = Loader::ALL.iter().map(|l| if *l == Loader::Vanilla { "None".into() } else { l.label().to_string() }).collect();
        let at = Loader::ALL.iter().position(|l| *l == i.loader).unwrap_or(0);
        if let Some(n) = self.dropdown(u, "option loader", r(x + half + 10.0, y + 22.0, half, 44.0), "Mod loader", &names, at) {
            (new.loader, new.loader_version) = (Loader::ALL[n], None);
        }
        y += 82.0;
        if i.loader != Loader::Vanilla {
            let key = (i.version.clone(), i.loader);
            if !m.loaders.contains_key(&key) && m.asked.as_ref() != Some(&key) {
                m.asked = Some(key.clone());
                let root = self.store.root.clone();
                self.later(
                    move || {
                        let v = loader_versions(&root, key.1, &key.0);
                        (key, v)
                    },
                    |a, (k, v)| {
                        a.manage.loaders.insert(k, v);
                    },
                );
            }
            let list = m.loaders.get(&(i.version.clone(), i.loader));
            u.text(&format!("{} version", i.loader.label()), x, y, iw, 13.0, false, t.soft);
            match list {
                None => u.text("Asking which versions there are", x, y + 34.0, iw, 15.0, false, t.soft),
                Some(Err(e)) => {
                    u.text(&e.clone(), x, y + 34.0, iw, 15.0, false, t.bad);
                }
                Some(Ok(l)) if l.is_empty() => u.text(&format!("{} doesn't support Minecraft {} yet.", i.loader.label(), i.version), x, y + 34.0, iw, 15.0, false, t.bad),
                Some(Ok(l)) => {
                    let mut n = vec!["Newest stable".to_string()];
                    n.extend(l.iter().map(|v| if v.stable { v.id.clone() } else { format!("{} (test version)", v.id) }));
                    let ids: Vec<String> = l.iter().map(|v| v.id.clone()).collect();
                    let at = i.loader_version.as_ref().and_then(|v| ids.iter().position(|l| l == v)).map_or(0, |p| p + 1);
                    if let Some(p) = self.dropdown(u, "option loader version", r(x, y + 22.0, iw, 44.0), "Loader version", &n, at) {
                        new.loader_version = (p > 0).then(|| ids[p - 1].clone());
                    }
                }
            }
            y += 82.0;
        }

        let own = i.memory_mb.is_some();
        if u.switch("own memory", r(x - 12.0, y, iw + 24.0, 56.0), "Its own amount of memory", &if own { "Only for this instance".to_string() } else { format!("Uses the {:.1} GB from Settings", self.store.settings.memory_mb as f32 / 1024.0) }, own) {
            new.memory_mb = if own { None } else { Some(self.store.settings.memory_mb) };
        }
        y += 60.0;
        if let Some(mb) = i.memory_mb {
            let most = win::memory().saturating_sub(2048).max(2048);
            if u.button("option less", r(x, y, 42.0, 42.0), Kind::Quiet, Some("minus"), "", "Less memory", mb > 1024) {
                new.memory_mb = Some(mb - 512);
            }
            u.centred(&format!("{:.1} GB", mb as f32 / 1024.0), r(x + 42.0, y, 88.0, 42.0), 15.0, true, t.ink);
            if u.button("option more", r(x + 130.0, y, 42.0, 42.0), Kind::Quiet, Some("plus"), "", "More memory", mb + 512 <= most) {
                new.memory_mb = Some(mb + 512);
            }
            y += 54.0;
        }
        if u.switch("option fullscreen", r(x - 12.0, y, iw + 24.0, 44.0), "Start in full screen", "", i.fullscreen) {
            new.fullscreen ^= true;
        }
        y += 50.0;
        if u.switch("option auto backup", r(x - 12.0, y, iw + 24.0, 56.0), "Auto-backup latest world before launch", "Keeps the last 3 automatic backups", i.auto_backup) {
            new.auto_backup ^= true;
        }
        y += 60.0;
        u.text("Window size, if you want a fixed one", x, y, iw, 13.0, false, t.soft);
        u.field("option width", r(x, y + 22.0, half, 44.0), &mut m.width, "Width", None);
        u.field("option height", r(x + half + 10.0, y + 22.0, half, 44.0), &mut m.height, "Height", None);
        new.window = match (m.width.text.trim().parse::<u32>(), m.height.text.trim().parse::<u32>()) { (Ok(w), Ok(h)) if (320..=16000).contains(&w) && (240..=16000).contains(&h) => Some([w, h]), _ => None };
        y += 82.0;
        u.text("Java runtime. Leave Auto and Overgrove picks the right one", x, y, iw, 13.0, false, t.soft);
        let javas = m.javas.clone().unwrap_or_default();
        let mut java_opts = vec!["Auto (Mojang recommended)".to_string()];
        for j in &javas {
            java_opts.push(j.label.clone());
        }
        java_opts.push("Custom path".to_string());
        let current_java = m.java.text.trim().to_string();
        let java_at = if current_java.is_empty() {
            0
        } else if let Some(pos) = javas.iter().position(|j| j.path.to_string_lossy().eq_ignore_ascii_case(&current_java)) {
            pos + 1
        } else {
            java_opts.len() - 1
        };
        if let Some(n) = self.dropdown(u, "option java pick", r(x, y + 22.0, iw, 44.0), "Java runtime", &java_opts, java_at) {
            if n == 0 {
                m.java.set("");
            } else if n <= javas.len() {
                m.java.set(&javas[n - 1].path.to_string_lossy());
            }
        }
        y += 76.0;
        let cw = u.button_width("Choose", false, false);
        let rw = u.button_width("Rescan", false, false);
        u.field("option java", r(x, y, iw - cw - rw - 16.0, 44.0), &mut m.java, "Path to javaw.exe", None);
        if u.button("choose java", r(x + iw - cw - rw - 8.0, y, cw, 44.0), Kind::Quiet, None, "Choose", "", true) {
            if let Some(p) = win::pick(self.hwnd, "Choose Java", "Java (javaw.exe)|javaw.exe|Programs (*.exe)|*.exe") {
                m.java.set(&p.to_string_lossy());
            }
        }
        if u.button("rescan java", r(x + iw - rw, y, rw, 44.0), Kind::Quiet, None, "Rescan", "", true) {
            let root = self.store.root.clone();
            self.later(move || detect_javas(&root), |a, j| {
                let count = j.len();
                a.manage.javas = Some(j);
                a.say(format!("Found {count} Java runtime(s)."));
            });
        }
        y += 52.0;
        let mut jx = x;
        for major in [21u32, 17, 8] {
            let label = format!("Install JDK {major}");
            let bw = u.button_width(&label, false, false);
            let key = format!("install jdk {major}");
            if u.button(&key, r(jx, y, bw, 36.0), Kind::Quiet, None, &label, "", !self.busy(&key)) {
                let root = self.store.root.clone();
                let inst_id = i.id.clone();
                self.job(
                    &key,
                    &format!("Installing Java {major}"),
                    move |tick| install_adoptium(&root, major, tick),
                    move |a, p| {
                        let p_str = p.to_string_lossy().into_owned();
                        if a.current().is_some_and(|c| c.id == inst_id) {
                            a.manage.java.set(&p_str);
                            a.record(|inst| inst.java = Some(p_str.clone()));
                        }
                        let root = a.store.root.clone();
                        a.later(move || detect_javas(&root), |a, j| a.manage.javas = Some(j));
                        a.say(format!("Java {major} installed and selected."));
                    },
                );
            }
            jx += bw + 8.0;
        }
        new.java = Some(m.java.text.trim().to_string()).filter(|j| !j.is_empty());
        y += 52.0;
        u.text("Extra Java arguments, for people who know what they need", x, y, iw, 13.0, false, t.soft);
        u.field("option args", r(x, y + 22.0, iw, 44.0), &mut m.args, "None", None);
        new.jvm_args = m.args.text.trim().into();
        y += 90.0;

        let mut bx = x;
        for (key, label, icon) in [("option copy", "Duplicate", "copy"), ("option desk", "Desktop shortcut", "play"), ("option code", "Copy share code", "copy"), ("option share", "Export .mrpack", "import"), ("option move", "Export .zip bundle", "folder"), ("option repair", "Repair", "sync"), ("option delete", "Delete", "trash")] {
            let bw = u.button_width(label, true, false);
            if bx + bw > x + iw {
                bx = x;
                y += 50.0;
            }
            if u.button(key, r(bx, y, bw, 42.0), Kind::Quiet, Some(icon), label, "", !self.busy(key)) {
                let of = i.clone();
                match key {
                    "option copy" => {
                        let biome = self.free_biome();
                        self.job(key, &format!("Copying {}", i.name), move |tick| {
                            let mut s = Store::open();
                            let mut n = duplicate(&mut s, &of.id, &format!("{} copy", of.name), tick)?;
                            n.biome = biome;
                            s.save_instance(&n)?;
                            Ok(n)
                        }, |a, i| a.welcome_in(i));
                        self.jobs.makes_instance(key);
                    }
                    "option desk" => {
                        let r = crate::desktop::on_desktop(&i.name, &crate::desktop::Ask { id: i.id.clone(), join: None });
                        self.say(r.map_or_else(|e| e, |()| format!("{} is on your desktop. It goes straight into the game.", i.name)));
                    }
                    "option code" => self.share_code(i),
                    "option share" | "option move" => {
                        let (ext, what, filter) = if key == "option share" { ("mrpack", Export::Modrinth, "Modrinth modpack (*.mrpack)|*.mrpack") } else { ("zip", Export::Everything, "Overgrove instance (*.zip)|*.zip") };
                        if let Some(to) = win::save_as(self.hwnd, label, filter, &format!("{}.{ext}", i.name)) {
                            self.job(key, &format!("Saving {}", i.name), move |tick| {
                                export(&Store::open(), &of.id, &to, what, tick)?;
                                Ok(to)
                            }, |a, to| a.say(format!("Saved to {}.", to.display())));
                        }
                    }
                    "option repair" | "option delete" if self.in_use(&i.id) => {}
                    "option repair" => {
                        let root = self.store.root.clone();
                        self.job(key, &format!("Repairing {}", i.name), move |tick| repair(&root, &of, tick), |a, r| a.say(if r.fixed == 0 { format!("All {} files are fine.", r.checked) } else { format!("Repaired {} of {} files. Your worlds and mods were not touched.", r.fixed, r.checked) }));
                    }
                    _ => self.open(Sheet::Remove(i.id.clone())),
                }
            }
            bx += bw + 8.0;
        }
        y += 60.0;
        u.clip_to(None);
        u.set_height("options", y - top);
        // What a job or another page put there meanwhile stays.
        let since = std::mem::replace(&mut self.manage, m);
        self.manage.loaders.extend(since.loaders);
        if new.version != i.version || new.loader != i.loader || new.name != i.name || new.group != i.group || new.loader_version != i.loader_version || new.memory_mb != i.memory_mb || new.java != i.java || new.jvm_args != i.jvm_args || new.window != i.window || new.fullscreen != i.fullscreen || new.auto_backup != i.auto_backup {
            self.record(|i| *i = new);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_world_comes_back_whole_and_beside_the_old_one() {
        let d = std::env::temp_dir().join(format!("overgrove-test-{}", std::process::id()));
        let saves = d.join("saves");
        fs::create_dir_all(saves.join("Home/region")).unwrap();
        fs::write(saves.join("Home/level.dat"), b"level").unwrap();
        fs::write(saves.join("Home/region/r.0.0.mca"), vec![7u8; 70_000]).unwrap();
        let z = d.join("b/Home.zip");
        back_up(&saves.join("Home"), &z, &|_, _| true).unwrap();
        for want in ["Home (restored)", "Home (restored 2)"] {
            assert_eq!(restore(&z, &saves, "Home", &|_, _| true).unwrap(), want);
            assert_eq!(fs::read(saves.join(want).join("region/r.0.0.mca")).unwrap(), vec![7u8; 70_000]);
        }
        assert!(restore(&z, &saves, "Home", &|_, _| false).is_err());
        assert!(!saves.join("Home (restored 3)").exists());
        assert_eq!(fs::read(saves.join("Home/level.dat")).unwrap(), b"level");
        fs::remove_dir_all(d).unwrap();
    }
}
