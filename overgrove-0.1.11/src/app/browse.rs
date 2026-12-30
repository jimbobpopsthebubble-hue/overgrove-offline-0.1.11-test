//! Browse: everything on Modrinth, held to what the chosen instance can run.
use super::*;
use crate::modrinth::{self, Block, Hit, Kind as What, Lock, Project, Query, SORTS, Version};

#[derive(Clone, Copy, PartialEq)]
enum Part {
    About,
    Pictures,
    Versions,
}
struct Detail {
    id: String,
    title: String,
    icon: Option<String>,
    kind: What,
    part: Part,
    project: Option<Result<(Project, Vec<Block>), String>>,
    versions: Option<Result<Vec<Version>, String>>,
}
pub struct Browse {
    pub text: Field,
    q: Query,
    fits: bool,
    mc: String,
    loader: Loader,
    world: usize,
    worlds: Vec<String>,
    hits: Vec<Hit>,
    total: u32,
    error: Option<String>,
    asked: Option<Query>,
    turn: u64,
    loading: bool,
    typed: Option<(String, Instant)>,
    open: Option<Detail>,
    horizon_index: Option<Result<std::sync::Arc<crate::horizon_mods::Library>, String>>,
    horizon_loading: bool,
}
impl Default for Browse {
    fn default() -> Self {
        Browse { text: Field::default(), q: Query::default(), fits: true, mc: String::new(), loader: Loader::Vanilla, world: 0, worlds: vec![], hits: vec![], total: 0, error: None, asked: None, turn: 0, loading: false, typed: None, open: None, horizon_index: None, horizon_loading: false }
    }
}
fn short(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1000..=999_999 => format!("{:.0}k", n as f64 / 1e3),
        _ => format!("{:.1}M", n as f64 / 1e6),
    }
}
fn nice(tag: &str) -> String {
    let s = tag.replace('-', " ").replace("8x ", "8x or less").replace("gui", "menus").replace("pbr", "PBR");
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

impl App {
    pub(super) fn kind(&mut self, k: What) {
        let b = &mut self.browse;
        if b.q.kind != k {
            b.q = Query { kind: k, sort: b.q.sort, ..Default::default() };
            b.open = None;
            self.look_again();
        }
    }
    pub(super) fn first_detail(&mut self, n: usize) {
        if let Some(h) = self.browse.hits.get(n).cloned() {
            self.detail(&h.project_id, &h.title, h.icon_url.clone());
            self.browse.open.as_mut().unwrap().part = Part::About;
        }
    }
    pub(super) fn first_install(&mut self) {
        if let Some(h) = self.browse.hits.first().cloned() {
            self.install(self.browse.q.kind, &h.project_id, &h.title, None);
        }
    }
    fn is_horizon(&self) -> bool {
        self.current().is_some_and(|i| i.loader == Loader::Horizon)
    }
    fn lock(&self) -> Option<Lock> {
        let b = &self.browse;
        if b.fits && b.q.kind != What::ModPack {
            return self.current().map(Lock::of);
        }
        (!b.mc.is_empty() || b.loader != Loader::Vanilla).then(|| Lock { mc: b.mc.clone(), loader: b.loader })
    }
    /// Searches again when anything about the question changed.
    pub(super) fn look_again(&mut self) {
        if self.is_horizon() {
            if self.browse.horizon_index.is_none() && !self.browse.horizon_loading {
                self.browse.horizon_loading = true;
                let root = self.store.root.clone();
                self.later(move || crate::horizon_mods::fetch_index(&root), |a, r| {
                    a.browse.horizon_loading = false;
                    a.browse.horizon_index = Some(r.map(std::sync::Arc::new));
                });
            }
            return;
        }
        let lock = self.lock();
        let worlds = self.current().map(|i| self.place(i).worlds()).unwrap_or_default();
        if self.versions.is_none() {
            let root = self.store.root.clone();
            self.background(move || News::Versions(versions(&root)));
        }
        let b = &mut self.browse;
        b.worlds = worlds;
        b.q.text = b.text.text.trim().to_string();
        b.q.lock = lock;
        b.q.offset = 0;
        if b.asked.as_ref() != Some(&b.q) || b.error.is_some() {
            self.ask();
        }
    }
    fn ask(&mut self) {
        let b = &mut self.browse;
        b.turn += 1;
        b.loading = true;
        b.error = None;
        b.asked = Some(Query { offset: 0, ..b.q.clone() });
        let (turn, q) = (b.turn, b.q.clone());
        self.later(
            move || modrinth::search(&q).map(|p| (p, q.offset)),
            move |a, r| {
                let b = &mut a.browse;
                if b.turn != turn {
                    return;
                }
                b.loading = false;
                match r {
                    Ok((p, from)) => {
                        if from == 0 {
                            b.hits.clear();
                        }
                        b.hits.extend(p.hits);
                        b.total = p.total_hits;
                    }
                    Err(e) => b.error = Some(e),
                }
            },
        );
    }
    pub(super) fn detail(&mut self, project: &str, title: &str, icon: Option<String>) {
        let kind = self.browse.q.kind;
        self.browse.open = Some(Detail { id: project.into(), title: title.into(), icon, kind, part: Part::About, project: None, versions: None });
        let (p, q, lock) = (project.to_string(), project.to_string(), self.lock());
        self.later(
            move || {
                let r = modrinth::project(&p).map(|x| {
                    let b = modrinth::plain(&x.body);
                    (x, b)
                });
                (p, r)
            },
            |a, (p, r)| {
                if let Some(d) = a.browse.open.as_mut().filter(|d| d.id == p) {
                    if let Ok((x, _)) = &r {
                        (d.title, d.icon) = (x.title.clone(), x.icon_url.clone());
                    }
                    d.project = Some(r);
                }
            },
        );
        self.later(
            move || {
                let r = modrinth::versions(&q, kind, lock.as_ref());
                (q, r)
            },
            |a, (p, r)| {
                if let Some(d) = a.browse.open.as_mut().filter(|d| d.id == p) {
                    d.versions = Some(r);
                }
            },
        );
    }
    /// Adds a project to the chosen instance, with whatever it needs. A modpack becomes an instance of its own.
    pub(super) fn install(&mut self, kind: What, project: &str, title: &str, version: Option<Version>) {
        let (id_, title_) = (project.to_string(), title.to_string());
        if kind == What::ModPack {
            let lock = self.lock();
            let root = self.store.root.clone();
            let icon_biome = self.free_biome();
            self.job(
                project,
                title,
                move |tick| {
                    tick("Looking for the newest version", 0.0);
                    let v = match version {
                        Some(v) => v,
                        None => {
                            let all = modrinth::versions(&id_, What::ModPack, lock.as_ref())?;
                            let at = all.iter().position(|v| v.version_type == "release").unwrap_or(0);
                            all.into_iter().nth(at).ok_or("This modpack has no version that fits your filters.")?
                        }
                    };
                    let f = v.file()?;
                    let to = root.join("cache").join(format!("{}.mrpack", v.id));
                    let size = f.size.max(1);
                    crate::net::download(&f.url, &to, &f.hashes.sha1, &|n| tick("Downloading the modpack", n as f32 / size as f32 * 0.1))?;
                    let mut s = Store::open();
                    let r = import_file(&mut s, &to, &|t, p| tick(t, 0.1 + p * 0.9));
                    // Only the downloaded copy, which can be fetched again.
                    let _ = std::fs::remove_file(&to);
                    let mut i = r?;
                    i.name = title_;
                    i.biome = icon_biome;
                    s.save_instance(&i)?;
                    Ok(i)
                },
                |a, i| a.welcome_in(i),
            );
            self.jobs.makes_instance(project);
            return;
        }
        let Some(i) = self.current().cloned() else {
            self.say("Create an instance first, then add things to it.");
            return;
        };
        if i.loader == Loader::Vanilla && matches!(kind, What::Mod | What::Shader) {
            self.open(Sheet::Loader(kind, id_, title_));
            return;
        }
        let place = self.place(&i);
        let world = self.browse.worlds.get(self.browse.world).cloned();
        if kind == What::DataPack && world.is_none() {
            self.say(format!("{} has no worlds yet. Data packs go into a world, so make one first.", i.name));
            return;
        }
        let name = i.name.clone();
        self.job(
            project,
            title,
            move |tick| place.install(kind, &id_, version, world.as_deref(), tick),
            move |a, added| {
                a.say(match added.len() {
                    0 => format!("{name} already has it."),
                    1 => format!("Added {} to {name}.", added[0]),
                    n => format!("Added {} to {name}, with {} it needs.", added[0], count(n as u64 - 1, "other")),
                });
            },
        );
    }
    /// A new instance made by a job joins the others.
    pub(super) fn welcome_in(&mut self, i: Instance) {
        self.store.instances.retain(|o| o.id != i.id);
        self.store.instances.insert(0, i.clone());
        self.sheet = None;
        self.select(&i.id);
        self.say(format!("{} is ready to play.", i.name));
    }
    fn has(&self, project: &str) -> bool {
        self.items.iter().any(|i| i.project == project)
    }

    pub(super) fn browse(&mut self, u: &mut Ui) {
        let [w, h] = u.size;
        // Typing pauses before a search goes out.
        let typed = self.browse.text.text.trim().to_string();
        if typed != self.browse.q.text {
            if self.browse.typed.as_ref().is_none_or(|t| t.0 != typed) {
                self.browse.typed = Some((typed, Instant::now()));
            } else if self.browse.typed.as_ref().is_some_and(|t| t.1.elapsed().as_millis() > 320) {
                self.browse.typed = None;
                self.browse.open = None;
                self.look_again();
            }
            u.moving = true;
        }
        let fw = if w < 1100.0 { 236.0 } else { 268.0 };
        let p = r(28.0, 96.0 - up(), (w - 56.0 - 12.0 - fw).min(980.0), h - 124.0 + up());
        u.panel(p, 28.0);
        if self.browse.open.is_some() {
            self.detail_page(u, p);
        } else {
            self.results(u, p);
        }
        let f = r(p.x + p.w + 12.0, p.y, fw, p.h);
        u.panel(f, 28.0);
        self.filters(u, f);
    }

    fn results(&mut self, u: &mut Ui, p: Rect) {
        let t = u.theme;
        let sw = 190.0;
        let hint = format!("Search {}", lower(self.browse.q.kind.plural()));
        if u.field("browse find", r(p.x + 20.0, p.y + 20.0, p.w - 50.0 - sw, 44.0), &mut self.browse.text, &hint, Some("search")) {
            self.look_again();
        }
        let names: Vec<String> = SORTS.iter().map(|s| s.1.to_string()).collect();
        if let Some(n) = self.dropdown(u, "sort", r(p.x + p.w - 20.0 - sw, p.y + 20.0, sw, 44.0), "Order", &names, self.browse.q.sort) {
            self.browse.q.sort = n;
            u.scroll_to("results", 0.0);
            self.look_again();
        }
        let mut x = p.x + 20.0;
        for k in What::ALL {
            let bw = u.measure(k.plural(), 15.0, true) + 26.0;
            if self.choice(u, k.plural(), r(x, p.y + 76.0, bw, 38.0), self.browse.q.kind == k) {
                u.scroll_to("results", 0.0);
                u.scroll_to("filters", 0.0);
                self.kind(k);
            }
            x += bw + 2.0;
        }
        let view = r(p.x + 12.0, p.y + 126.0, p.w - 24.0, p.h - 138.0);
        if self.is_horizon() {
            self.horizon_results(u, view);
            return;
        }
        if let Some(e) = self.browse.error.clone() {
            let eh = u.block(&e, view.x + 12.0, view.y + 14.0, view.w - 24.0, 15.0, false, t.bad);
            if u.button("search again", r(view.x + 10.0, view.y + 28.0 + eh, 104.0, 42.0), Kind::Quiet, None, "Try again", "", true) {
                self.look_again();
            }
            return;
        }
        if self.browse.hits.is_empty() {
            let s = if self.browse.loading { "Searching Modrinth".to_string() } else { "Nothing fits. Try fewer filters or other words.".to_string() };
            u.text(&s, view.x + 12.0, view.y + 14.0, view.w - 24.0, 15.0, false, t.soft);
            return;
        }
        const ROW: f32 = 84.0;
        let hits = self.browse.hits.clone();
        let off = u.scroll("results", view, hits.len() as f32 * ROW);
        if !self.browse.loading && (hits.len() as u32) < self.browse.total && off + view.h > (hits.len() as f32 - 5.0) * ROW {
            self.browse.q.offset = hits.len() as u32;
            self.ask();
        }
        u.clip_to(Some(view));
        let kind = self.browse.q.kind;
        for (n, i) in hits.iter().enumerate().skip((off / ROW) as usize).take((view.h / ROW) as usize + 2) {
            let b = r(view.x, view.y + n as f32 * ROW - off, view.w - 10.0, ROW);
            let k = id(&i.project_id);
            let have = self.has(&i.project_id);
            let busy = self.busy(&i.project_id);
            let label = if busy { "Adding" } else if have { "Added" } else if kind == What::ModPack { "Create" } else { "Add" };
            let bw = u.button_width(label, have, false).max(78.0);
            let (hover, _, chosen) = u.hit(k, r(b.x, b.y, b.w - bw - 20.0, b.h));
            if hover {
                u.fill(b, 18.0, t.sunk);
            }
            self.picture(u, i.icon_url.as_deref().unwrap_or(""), 96, r(b.x + 12.0, b.y + 14.0, 56.0, 56.0), 14.0);
            let (x, tw) = (b.x + 84.0, b.w - bw - 118.0);
            let nw = u.measure(&i.title, 16.0, true).min(tw * 0.7);
            u.text(&i.title, x, b.y + 13.0, nw + 1.0, 16.0, true, t.ink);
            u.text(&format!("by {}", i.author), x + nw + 8.0, b.y + 15.0, tw - nw - 8.0, 14.0, false, t.soft);
            u.text(&i.description, x, b.y + 35.0, tw, 14.0, false, t.ink);
            u.text(&format!("{} downloads", short(i.downloads)), x, b.y + 56.0, tw, 13.0, false, t.soft);
            u.focus_ring(k, b.grow(-3.0), 15.0);
            if chosen {
                self.detail(&i.project_id, &i.title, i.icon_url.clone());
                u.scroll_to("detail", 0.0);
            }
            let style = if have || busy { Kind::Ghost } else { Kind::Primary };
            if u.button(&format!("add {}", i.project_id), r(b.x + b.w - bw - 10.0, b.y + 22.0, bw, 40.0), style, have.then_some("check"), label, "", !have && !busy) {
                self.install(kind, &i.project_id, &i.title, None);
            }
        }
        u.clip_to(None);
    }

    fn horizon_results(&mut self, u: &mut Ui, view: Rect) {
        let t = u.theme;
        if matches!(self.browse.q.kind, What::DataPack | What::ModPack) {
            u.block("Overgrove can't add data packs and modpacks to Horizon yet. Mods, resource packs and shaders work.", view.x + 12.0, view.y + 14.0, view.w - 24.0, 15.0, false, t.soft);
            return;
        }
        match self.browse.horizon_index.clone() {
            None => {
                let msg = if self.browse.horizon_loading { "Loading Horizon mod library..." } else { "Starting Horizon mod library..." };
                u.text(msg, view.x + 12.0, view.y + 14.0, view.w - 24.0, 15.0, false, t.soft);
            }
            Some(Err(e)) => {
                let eh = u.block(&e, view.x + 12.0, view.y + 14.0, view.w - 24.0, 15.0, false, t.bad);
                if u.button("horizon again", r(view.x + 10.0, view.y + 28.0 + eh, 104.0, 42.0), Kind::Quiet, None, "Try again", "", true) {
                    self.browse.horizon_index = None;
                    self.look_again();
                }
            }
            Some(Ok(projects)) => {
                let q = self.browse.text.text.trim().to_lowercase();
                let kind = self.browse.q.kind;
                let mut list: Vec<&crate::horizon_mods::HorizonProject> = projects
                    .iter()
                    .filter(|p| p.kind() == Some(kind))
                    .filter(|p| {
                        q.is_empty()
                            || p.name.to_lowercase().contains(&q)
                            || p.summary.to_lowercase().contains(&q)
                            || p.id.to_lowercase().contains(&q)
                            || p.authors.iter().any(|a| a.to_lowercase().contains(&q))
                    })
                    .collect();
                match self.browse.q.sort {
                    1 => list.sort_by(|a, b| b.downloads.cmp(&a.downloads)),
                    2 => list.sort_by(|a, b| {
                        let pa = a.versions.first().map_or("", |v| v.published.as_str());
                        let pb = b.versions.first().map_or("", |v| v.published.as_str());
                        pb.cmp(pa)
                    }),
                    _ => list.sort_by(|a, b| b.downloads.cmp(&a.downloads)),
                }
                if list.is_empty() {
                    u.text("No Horizon projects match that search.", view.x + 12.0, view.y + 14.0, view.w - 24.0, 15.0, false, t.soft);
                    return;
                }
                const ROW: f32 = 84.0;
                let off = u.scroll("results", view, list.len() as f32 * ROW);
                u.clip_to(Some(view));
                let inst = self.current().cloned();
                for (n, p) in list.iter().enumerate().skip((off / ROW) as usize).take((view.h / ROW) as usize + 2) {
                    let b = r(view.x, view.y + n as f32 * ROW - off, view.w - 10.0, ROW);
                    let ver = &p.versions[0];
                    let already = self.items.iter().any(|i| i.file == p.path());
                    let busy = self.busy(&p.id);
                    let label = if busy { "Adding" } else if already { "Added" } else { "Add" };
                    let bw = u.button_width(label, already, false).max(78.0);
                    self.picture(u, p.icon.as_deref().unwrap_or(""), 96, r(b.x + 12.0, b.y + 14.0, 56.0, 56.0), 14.0);
                    let (tx, tw) = (b.x + 84.0, b.w - bw - 118.0);
                    let author = p.authors.first().map_or("Horizon", |a| a.as_str());
                    let nw = u.measure(&p.name, 16.0, true).min(tw * 0.7);
                    u.text(&p.name, tx, b.y + 13.0, nw + 1.0, 16.0, true, t.ink);
                    u.text(&format!("by {author}"), tx + nw + 8.0, b.y + 15.0, tw - nw - 8.0, 14.0, false, t.soft);
                    u.text(&p.summary, tx, b.y + 35.0, tw, 14.0, false, t.ink);
                    u.text(&format!("{} · v{} · {} downloads", p.kind, ver.version, short(p.downloads)), tx, b.y + 56.0, tw, 13.0, false, t.soft);
                    if u.button(&format!("hadd {}", p.id), r(b.x + b.w - bw - 10.0, b.y + 22.0, bw, 40.0), if already || busy { Kind::Ghost } else { Kind::Primary }, already.then_some("check"), label, "", !already && !busy) {
                        if let Some(i) = inst.clone() {
                            let (place, index, pid, pname) = (self.place(&i), projects.clone(), p.id.clone(), p.name.clone());
                            let iname = i.name.clone();
                            self.job(&p.id, &format!("Adding {pname}"), move |tick| {
                                crate::horizon_mods::install(&place, &index, &pid, tick)?;
                                Ok((pname, iname))
                            }, |a, (pname, iname)| {
                                a.reload_items();
                                a.say(format!("Added {pname} to {iname}."));
                            });
                        }
                    }
                }
                u.clip_to(None);
            }
        }
    }

    fn filters(&mut self, u: &mut Ui, p: Rect) {
        let t = u.theme;
        let view = r(p.x + 8.0, p.y + 12.0, p.w - 16.0, p.h - 24.0);
        let (x, iw) = (view.x + 12.0, view.w - 28.0);
        let tall = u.last_height("filters");
        let off = u.scroll("filters", view, tall);
        u.clip_to(Some(view));
        let top = view.y - off;
        let mut y = top + 10.0;
        let kind = self.browse.q.kind;
        let mut changed = false;
        if kind == What::ModPack {
            u.text("A modpack becomes", x, y, iw, 15.0, true, t.ink);
            u.text("an instance of its own", x, y + 20.0, iw, 15.0, true, t.ink);
            y += 52.0;
        } else if let Some(i) = self.current().cloned() {
            u.text("Adding to", x, y, iw, 13.0, false, t.soft);
            let names: Vec<String> = self.store.instances.iter().map(|i| i.name.clone()).collect();
            let at = self.store.instances.iter().position(|o| o.id == i.id).unwrap_or(0);
            if let Some(n) = self.dropdown(u, "target", r(x - 2.0, y + 22.0, iw + 4.0, 42.0), "Adding to", &names, at) {
                let id = self.store.instances[n].id.clone();
                self.select(&id);
                changed = true;
            }
            y += 74.0;
            if i.loader == Loader::Horizon {
                let words = "Mods that work in a finished Horizon. Native mods need Horizon built again, so they aren't shown.";
                let bh = 46.0 + u.block_height(words, iw - 20.0, 12.5, false);
                u.fill(r(x - 2.0, y, iw + 4.0, bh), 14.0, t.sunk);
                u.text("Horizon Mod Library", x + 12.0, y + 12.0, iw - 20.0, 14.0, true, t.ink);
                u.block(words, x + 12.0, y + 34.0, iw - 20.0, 12.5, false, t.soft);
                y += bh + 10.0;
                u.clip_to(None);
                u.set_height("filters", y - top);
                if changed {
                    self.look_again();
                }
                return;
            }
            if u.switch("fits", r(x - 12.0, y, iw + 24.0, 56.0), "Only what fits", &describe(&i), self.browse.fits) {
                self.browse.fits ^= true;
                changed = true;
            }
            y += 64.0;
            if kind == What::DataPack && !self.browse.worlds.is_empty() {
                u.text("World", x, y, iw, 13.0, false, t.soft);
                let worlds = self.browse.worlds.clone();
                if let Some(n) = self.dropdown(u, "world", r(x - 2.0, y + 22.0, iw + 4.0, 42.0), "World", &worlds, self.browse.world) {
                    self.browse.world = n;
                }
                y += 76.0;
            }
        }
        if kind == What::ModPack || !self.browse.fits || self.current().is_none() {
            let mut v = vec!["Any version".to_string()];
            if let Some(Ok(all)) = &self.versions {
                v.extend(all.iter().filter(|v| v.release).map(|v| v.id.clone()));
            }
            let at = v.iter().position(|x| *x == self.browse.mc).unwrap_or(0);
            if let Some(n) = self.dropdown(u, "any version", r(x - 2.0, y, iw + 4.0, 42.0), "Minecraft version", &v, at) {
                self.browse.mc = if n == 0 { String::new() } else { v[n].clone() };
                changed = true;
            }
            y += 50.0;
            if matches!(kind, What::Mod | What::ModPack) {
                let l: Vec<String> = Loader::ALL.iter().map(|l| if *l == Loader::Vanilla { "Any loader".into() } else { l.label().to_string() }).collect();
                let at = Loader::ALL.iter().position(|l| *l == self.browse.loader).unwrap_or(0);
                if let Some(n) = self.dropdown(u, "any loader", r(x - 2.0, y, iw + 4.0, 42.0), "Mod loader", &l, at) {
                    self.browse.loader = Loader::ALL[n];
                    changed = true;
                }
                y += 50.0;
            }
        }
        for (group, tags) in kind.filters() {
            y += 6.0;
            u.text(group, x, y, iw, 15.0, true, t.ink);
            y += 28.0;
            let (mut cx, left) = (x - 2.0, x - 2.0);
            for tag in *tags {
                let state = self.browse.q.tags.iter().position(|q| q.0 == *tag);
                let wanted = state.map(|s| self.browse.q.tags[s].1);
                let words = if wanted == Some(false) { format!("Not {}", lower(&nice(tag))) } else { nice(tag) };
                let cw = u.measure(&words, 13.0, true) + 22.0;
                if cx + cw > left + iw + 4.0 {
                    cx = left;
                    y += 38.0;
                }
                let b = r(cx, y, cw, 32.0);
                let k = id(tag) ^ id(group);
                let (hover, _, chosen) = u.hit(k, b);
                let (bg, fg) = match wanted {
                    Some(true) => (t.leaf, hex(0xffffff)),
                    Some(false) => (t.ink, t.panel),
                    None => (if hover { t.hover } else { t.sunk }, t.ink),
                };
                u.fill(b, 11.0, bg);
                u.centred(&words, b, 13.0, true, fg);
                u.state(k, wanted.is_some());
                u.focus_ring(k, b, 11.0);
                if hover && wanted == Some(true) {
                    u.tip(b, "Click again to leave these out");
                }
                if chosen {
                    match state {
                        None => self.browse.q.tags.push((tag, true)),
                        Some(s) if self.browse.q.tags[s].1 => self.browse.q.tags[s].1 = false,
                        Some(s) => {
                            self.browse.q.tags.remove(s);
                        }
                    }
                    changed = true;
                }
                cx += cw + 6.0;
            }
            y += 44.0;
        }
        y += 2.0;
        for (key, words) in [("only client", "Works on your side"), ("only server", "Works on servers"), ("open source", "Open source")] {
            if key != "open source" && !matches!(kind, What::Mod | What::ModPack) {
                continue;
            }
            let on = match key { "only client" => self.browse.q.client, "only server" => self.browse.q.server, _ => self.browse.q.open_source };
            if u.switch(key, r(x - 12.0, y, iw + 24.0, 44.0), words, "", on) {
                match key { "only client" => self.browse.q.client = !on, "only server" => self.browse.q.server = !on, _ => self.browse.q.open_source = !on }
                changed = true;
            }
            y += 46.0;
        }
        if !self.browse.q.tags.is_empty() || self.browse.q.client || self.browse.q.server || self.browse.q.open_source {
            if u.button("clear filters", r(x - 2.0, y + 8.0, iw + 4.0, 42.0), Kind::Quiet, None, "Clear filters", "", true) {
                let b = &mut self.browse.q;
                (b.tags, b.client, b.server, b.open_source) = (vec![], false, false, false);
                changed = true;
            }
            y += 56.0;
        }
        u.clip_to(None);
        u.set_height("filters", y - top + 10.0);
        if changed {
            u.scroll_to("results", 0.0);
            self.browse.open = None;
            self.look_again();
        }
    }

    fn detail_page(&mut self, u: &mut Ui, p: Rect) {
        let t = u.theme;
        let Some(d) = &self.browse.open else { return };
        let (pid, title, icon, kind, part) = (d.id.clone(), d.title.clone(), d.icon.clone(), d.kind, d.part);
        if u.button("back to results", r(p.x + 16.0, p.y + 18.0, 42.0, 42.0), Kind::Ghost, Some("back"), "", "Back", true) {
            self.browse.open = None;
            return;
        }
        self.picture(u, icon.as_deref().unwrap_or(""), 96, r(p.x + 70.0, p.y + 20.0, 64.0, 64.0), 16.0);
        let Some(d) = &self.browse.open else { return };
        let (have, busy) = (self.has(&pid), self.busy(&pid));
        let label = if busy { "Adding" } else if have { "Added" } else if kind == What::ModPack { "Create instance" } else { "Add" };
        let bw = u.button_width(label, have, false).max(84.0);
        let tw = p.w - 150.0 - bw - 34.0;
        u.text(&title, p.x + 150.0, p.y + 20.0, tw, 22.0, true, t.ink);
        let line = match &d.project {
            Some(Ok((x, _))) => {
                let l = x.license.as_ref().map(|l| l.name.clone()).filter(|l| !l.is_empty()).map_or(String::new(), |l| format!(". {l}"));
                format!("{} downloads, {} followers{l}", short(x.downloads), short(x.followers))
            }
            _ => String::new(),
        };
        let summary = match &d.project { Some(Ok((x, _))) => x.description.clone(), _ => String::new() };
        u.text(&summary, p.x + 150.0, p.y + 47.0, tw, 14.0, false, t.ink);
        u.text(&line, p.x + 150.0, p.y + 67.0, tw, 13.0, false, t.soft);
        if u.button("add this", r(p.x + p.w - 20.0 - bw, p.y + 24.0, bw, 44.0), if have || busy { Kind::Ghost } else { Kind::Primary }, have.then_some("check"), label, "", !have && !busy) {
            self.install(kind, &pid, &title, None);
        }
        let Some(d) = &self.browse.open else { return };
        let shots = match &d.project { Some(Ok((x, _))) => x.gallery.len(), _ => 0 };
        let mut x = p.x + 20.0;
        for (q, n) in [(Part::About, "About"), (Part::Pictures, "Pictures"), (Part::Versions, "Versions")] {
            if q == Part::Pictures && shots == 0 {
                continue;
            }
            let cw = u.measure(n, 15.0, true) + 30.0;
            if self.choice(u, n, r(x, p.y + 100.0, cw, 38.0), part == q) {
                u.scroll_to("detail", 0.0);
                if let Some(d) = &mut self.browse.open {
                    d.part = q;
                }
            }
            x += cw + 4.0;
        }
        if u.button("on modrinth", r(p.x + p.w - 20.0 - 172.0, p.y + 98.0, 172.0, 42.0), Kind::Ghost, None, "Open on Modrinth", "", true) {
            win::browse(&format!("https://modrinth.com/project/{pid}"));
        }
        let view = r(p.x + 12.0, p.y + 150.0, p.w - 24.0, p.h - 162.0);
        let (x, iw) = (view.x + 12.0, view.w - 34.0);
        let Some(d) = &self.browse.open else { return };
        let failed = match part {
            Part::Versions => d.versions.as_ref().and_then(|v| v.as_ref().err().cloned()),
            _ => d.project.as_ref().and_then(|v| v.as_ref().err().cloned()),
        };
        if let Some(e) = failed {
            u.block(&e, x, view.y + 10.0, iw, 15.0, false, t.bad);
            return;
        }
        if if part == Part::Versions { d.versions.is_none() } else { d.project.is_none() } {
            u.text("Asking Modrinth", x, view.y + 10.0, iw, 15.0, false, t.soft);
            return;
        }
        let tall = u.last_height("detail");
        let off = u.scroll("detail", view, tall);
        u.clip_to(Some(view));
        let top = view.y - off + 6.0;
        let mut y = top;
        match part {
            Part::About => {
                let blocks = match &d.project { Some(Ok((_, b))) => b.clone(), _ => vec![] };
                y = mods::blocks(u, &blocks, x, top, iw, view);
                if blocks.is_empty() {
                    u.text("Its author wrote no description.", x, y, iw, 15.0, false, t.soft);
                }
            }
            Part::Pictures => {
                let urls: Vec<String> = match &d.project { Some(Ok((x, _))) => x.gallery.iter().map(|g| g.url.clone()).collect(), _ => vec![] };
                let gw = (iw - 12.0) / 2.0;
                let gh = gw * 9.0 / 16.0;
                for (n, g) in urls.iter().enumerate() {
                    let b = r(x + (n % 2) as f32 * (gw + 12.0), top + (n / 2) as f32 * (gh + 12.0), gw, gh);
                    if b.y + gh > view.y && b.y < view.y + view.h {
                        self.picture(u, g, 720, b, 14.0);
                        let k = id(g);
                        let (hover, _, chosen) = u.hit(k, b);
                        u.named(k, &format!("Picture {}", n + 1));
                        u.focus_ring(k, b, 14.0);
                        if hover {
                            u.tip(b, "Open full size");
                        }
                        if chosen {
                            win::browse(g);
                        }
                    }
                }
                y = top + urls.len().div_ceil(2) as f32 * (gh + 12.0);
            }
            Part::Versions => {
                let all = match &d.versions { Some(Ok(v)) => v.clone(), _ => vec![] };
                if all.is_empty() {
                    u.block("No version fits this instance. Turn off \"Only what fits\" to see the others.", x, y, iw, 15.0, false, t.soft);
                }
                const ROW: f32 = 62.0;
                let mine = self.items.iter().find(|i| i.project == pid).map(|i| i.version.clone());
                for (n, v) in all.iter().enumerate().skip((off / ROW) as usize).take((view.h / ROW) as usize + 2) {
                    let b = r(view.x, top + n as f32 * ROW, view.w - 10.0, ROW);
                    u.text(&v.version_number, b.x + 12.0, b.y + 11.0, b.w * 0.5, 15.0, true, t.ink);
                    let games = match v.game_versions.len() { 0 => String::new(), 1 => v.game_versions[0].clone(), n => format!("{} to {}", v.game_versions[0], v.game_versions[n - 1]) };
                    let loaders = v.loaders.iter().map(|l| nice(l)).collect::<Vec<_>>().join(", ");
                    u.text(&format!("{}, {games}, {loaders}, {}", nice(&v.version_type), v.date_published.get(..10).unwrap_or("")), b.x + 12.0, b.y + 33.0, b.w - 130.0, 13.0, false, t.soft);
                    let on = mine.as_ref() == Some(&v.id);
                    if u.button(&format!("take {}", v.id), r(b.x + b.w - 98.0, b.y + 11.0, 88.0, 40.0), if on { Kind::Ghost } else { Kind::Quiet }, None, if on { "Added" } else { "Choose" }, "", !on && !busy) {
                        self.install(kind, &pid, &title, Some(v.clone()));
                    }
                }
                y = top + all.len() as f32 * ROW;
            }
        }
        u.clip_to(None);
        u.set_height("detail", y - top + 20.0);
    }
}
