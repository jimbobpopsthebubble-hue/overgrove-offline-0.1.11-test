//! The mod tools of an instance: earlier setups, what an update changes, groups, another Minecraft, the broken mod, share codes.
use super::*;
use crate::{
    modrinth::{Block, Kind as What, Lock},
    modset::{Hunt, Setup, Shared},
};
use overgrove_core::ModList;
use std::collections::BTreeSet;

#[derive(Default)]
pub struct Mods {
    setups: Vec<Setup>,
    about: Option<Item>,
    words: Option<Result<Vec<Block>, String>>,
    list_name: Field,
    picks: BTreeSet<String>,
    ready: Option<Result<Vec<Item>, String>>,
    pub hunt: Option<Hunt>,
    /// Horizon instances whose mods were compared with its library.
    pub looked: BTreeSet<String>,
}
/// What a list remembers of a thing: its project, which outlives an update, or else its file.
fn mark(i: &Item) -> &str {
    if i.project.is_empty() { &i.file } else { &i.project }
}
pub fn place_of(s: &Store, i: &Instance) -> Place {
    Place { game: s.game_dir(&i.id), list: s.root.join("instances").join(&i.id).join("content.json"), lock: Lock::of(i) }
}
/// Draws a description. Gives back where it ends.
pub fn blocks(u: &mut Ui, all: &[Block], x: f32, top: f32, iw: f32, view: Rect) -> f32 {
    let t = u.theme;
    let mut y = top;
    for b in all {
        let (s, size, bold, dx) = match b { Block::Title(s) => (s, 18.0, true, 0.0), Block::Text(s) => (s, 15.0, false, 0.0), Block::Point(s) => (s, 15.0, false, 18.0) };
        if bold && y > top {
            y += 10.0;
        }
        let bh = u.block_height(s, iw - dx, size, bold);
        if y + bh > view.y && y < view.y + view.h {
            u.block(s, x + dx, y, iw - dx, size, bold, t.ink);
            if dx > 0.0 {
                u.fill(r(x + 4.0, y + 7.0, 5.0, 5.0), 2.5, t.soft);
            }
        }
        y += bh + if dx > 0.0 { 6.0 } else { 12.0 };
    }
    y
}
fn named(all: &[String]) -> String {
    match all.len() {
        0..=4 => all.join(", "),
        n => format!("{} and {} more", all[..3].join(", "), n - 3),
    }
}

impl App {
    pub(super) fn open_mods(&mut self, s: &Sheet) {
        let Some(i) = self.current().cloned() else { return };
        match s {
            Sheet::Earlier => self.mods.setups = self.place(&i).setups(),
            Sheet::Changes => {
                self.mods.words = None;
                let Some(about) = self.mods.about.clone() else { return };
                let lock = Lock::of(&i);
                self.later(move || (about.version.clone(), crate::modset::changes(&about, &lock)), |a, (of, w)| {
                    if a.mods.about.as_ref().is_some_and(|i| i.version == of) {
                        a.mods.words = Some(w);
                    }
                });
            }
            Sheet::List(at) => {
                let l = at.and_then(|n| i.lists.get(n)).cloned();
                self.mods.list_name.set(l.as_ref().map_or("", |l| &l.name));
                self.mods.picks = l.map(|l| l.holds.into_iter().collect()).unwrap_or_default();
            }
            Sheet::Version(v) => {
                self.mods.ready = None;
                let mut place = self.place(&i);
                place.lock.mc = v.clone();
                let of = v.clone();
                if i.loader == Loader::Horizon || self.items.is_empty() {
                    self.mods.ready = Some(Ok(vec![]));
                    return;
                }
                self.later(move || place.check(), move |a, r| {
                    if a.sheet == Some(Sheet::Version(of)) {
                        a.mods.ready = Some(r);
                    }
                });
            }
            Sheet::Hunt => self.mods.hunt = self.place(&i).hunt(),
            _ => {}
        }
    }

    /* ---------- earlier setups ---------- */
    pub(super) fn earlier_sheet(&mut self, u: &mut Ui, x: f32, y: f32, iw: f32, foot: f32) {
        let t = u.theme;
        let Some(i) = self.current().cloned() else { return };
        let said = u.block("Overgrove remembers your mods, packs and shaders before every update. Going back leaves worlds and mod settings alone.", x, y, iw, 15.0, false, t.soft);
        let v = r(x - 12.0, y + said + 12.0, iw + 24.0, foot + 48.0 - y - said - 12.0);
        let all = std::mem::take(&mut self.mods.setups);
        if all.is_empty() {
            u.block("Nothing yet. The first one is made the next time you update something here.", x, v.y + 10.0, iw, 15.0, false, t.ink);
        }
        const ROW: f32 = 66.0;
        let off = u.scroll("earlier", v, all.len() as f32 * ROW);
        let mut go = None;
        u.clip_to(Some(v));
        for (n, s) in all.iter().enumerate() {
            let b = r(v.x, v.y + n as f32 * ROW - off, v.w - 8.0, ROW);
            let bw = u.button_width("Go back", true, false);
            u.text(&s.why, b.x + 12.0, b.y + 12.0, b.w - bw - 36.0, 16.0, true, t.ink);
            u.text(&format!("{}, {}, {} {}", manage::when(s.made()), count(s.count() as u64, "thing"), s.loader.label(), s.version), b.x + 12.0, b.y + 36.0, b.w - bw - 36.0, 13.0, false, t.soft);
            if u.button(&format!("setup {n}"), r(b.x + b.w - bw - 6.0, b.y + 12.0, bw, 42.0), Kind::Quiet, Some("undo"), "Go back", "", !self.busy("go back")) {
                go = Some(n);
            }
        }
        u.clip_to(None);
        if let Some(n) = go && !self.in_use(&i.id) {
            self.sheet = None;
            let (place, s) = (self.place(&i), all[n].clone());
            let (id, old) = (i.id.clone(), s.clone());
            self.job("go back", "Going back to the earlier setup", move |_| {
                place.keep(&i, "Before going back")?;
                place.go_back(&s)
            }, move |a, _| {
                if let Some(i) = a.store.instances.iter_mut().find(|i| i.id == id) {
                    (i.version, i.loader, i.loader_version) = (old.version.clone(), old.loader, old.loader_version.clone());
                    let i = i.clone();
                    if let Err(e) = a.store.save_instance(&i) {
                        a.say(e);
                        return;
                    }
                }
                a.manage.forget_checks();
                a.say(format!("Your mods are back to {}.", manage::when(old.made())));
            });
        }
        self.mods.setups = all;
    }

    /* ---------- what's new ---------- */
    pub(super) fn show_changes(&mut self, i: &Item) {
        self.mods.about = Some(i.clone());
        self.open(Sheet::Changes);
    }
    pub(super) fn changes_sheet(&mut self, u: &mut Ui, x: f32, y: f32, iw: f32, foot: f32) {
        let t = u.theme;
        let Some(i) = self.mods.about.clone() else { return };
        let to = i.newer.as_ref().map_or(String::new(), |v| v.version_number.clone());
        u.text(&i.title, x, y, iw, 15.0, true, t.ink);
        u.text(&format!("You have {}. The newest is {to}.", i.number), x, y + 22.0, iw, 14.0, false, t.soft);
        let v = r(x, y + 54.0, iw + 10.0, foot - y - 68.0);
        match &self.mods.words {
            None => u.text("Asking Modrinth", x, v.y + 6.0, iw, 15.0, false, t.soft),
            Some(Err(e)) => {
                u.block(e, x, v.y + 6.0, iw, 15.0, false, t.bad);
            }
            Some(Ok(all)) => {
                let tall = u.last_height("changes");
                let off = u.scroll("changes", v, tall);
                u.clip_to(Some(v));
                let top = v.y - off + 6.0;
                let end = blocks(u, all, x, top, iw - 8.0, v);
                u.clip_to(None);
                u.set_height("changes", end - top);
            }
        }
        if u.button("update this", r(x, foot, iw, 48.0), Kind::Primary, Some("sync"), &format!("Update to {to}"), "", !self.busy(&i.project)) {
            self.sheet = None;
            self.update(vec![i]);
        }
    }

    /* ---------- lists ---------- */
    /// A row of groups to switch together. Gives back how much room it took.
    pub(super) fn lists_row(&mut self, u: &mut Ui, x: f32, y: f32, w: f32, i: &Instance) -> f32 {
        let (mut px, mut py) = (x, y);
        for (n, l) in i.lists.iter().enumerate() {
            let its: Vec<&Item> = self.items.iter().filter(|i| l.holds.iter().any(|h| h == mark(i))).collect();
            let on = !its.is_empty() && its.iter().all(|i| !i.off);
            let label = format!("{}, {}", l.name, its.len());
            let cw = (u.measure(&label, 15.0, true) + 24.0).min(w - 40.0);
            if px > x && px + cw + 36.0 > x + w {
                (px, py) = (x, py + 38.0);
            }
            if self.choice(u, &label, r(px, py, cw, 32.0), on) && !its.is_empty() && !self.in_use(&i.id) {
                let holds = l.holds.clone();
                if let Err(e) = self.place(i).arrange(&|i| holds.iter().any(|h| h == mark(i)).then_some(!on)) {
                    self.say(e);
                }
                self.reload_items();
            }
            if u.button(&format!("edit list {n}"), r(px + cw + 2.0, py, 32.0, 32.0), Kind::Ghost, Some("edit"), "", &format!("Change the list {}", l.name), true) {
                self.open(Sheet::List(Some(n)));
            }
            px += cw + 40.0;
        }
        let bw = u.button_width("New list", true, false);
        if px > x && px + bw > x + w {
            (px, py) = (x, py + 38.0);
        }
        if u.button("new list", r(px, py, bw, 32.0), Kind::Quiet, Some("plus"), "New list", "Things you switch on and off together", true) {
            self.open(Sheet::List(None));
        }
        py + 40.0 - y
    }
    pub(super) fn list_sheet(&mut self, u: &mut Ui, x: f32, y: f32, iw: f32, foot: f32, at: Option<usize>) {
        let t = u.theme;
        u.block("Choose what belongs together, such as everything for PvP. One click in Content then switches all of it.", x, y, iw, 15.0, false, t.soft);
        u.field("list name", r(x, y + 50.0, iw, 44.0), &mut self.mods.list_name, "Name, such as PvP or Building", None);
        const ROW: f32 = 44.0;
        let v = r(x - 12.0, y + 106.0, iw + 24.0, foot - y - 120.0);
        let items = self.items.clone();
        let off = u.scroll("list items", v, items.len() as f32 * ROW);
        u.clip_to(Some(v));
        for (n, i) in items.iter().enumerate().skip((off / ROW) as usize).take((v.h / ROW) as usize + 2) {
            let b = r(v.x, v.y + n as f32 * ROW - off, v.w - 8.0, ROW);
            let k = id(&format!("pick {}", i.file));
            let (hover, _, chosen) = u.hit(k, b);
            let on = self.mods.picks.contains(mark(i));
            if hover {
                u.fill(b, 12.0, t.sunk);
            }
            u.fill(r(b.x + 12.0, b.y + 11.0, 22.0, 22.0), 7.0, if on { t.leaf } else { t.hover });
            if on {
                u.icon("check", b.x + 15.0, b.y + 14.0, 16.0, t.panel);
            }
            u.text(&i.title, b.x + 46.0, b.y + 12.0, b.w - 60.0, 15.0, on, t.ink);
            u.state(k, on);
            u.named(k, &i.title);
            u.focus_ring(k, b.grow(-3.0), 10.0);
            if chosen && !self.mods.picks.remove(mark(i)) {
                self.mods.picks.insert(mark(i).into());
            }
        }
        u.clip_to(None);
        let name = self.mods.list_name.text.trim().to_string();
        let ok = !name.is_empty() && !self.mods.picks.is_empty();
        let bw = if at.is_some() { iw - 116.0 } else { iw };
        if u.button("save list", r(x, foot, bw, 48.0), Kind::Primary, None, "Save", "", ok) {
            let new = ModList { name, holds: self.mods.picks.iter().cloned().collect() };
            self.record(|i| match at {
                Some(n) if n < i.lists.len() => i.lists[n] = new,
                _ => i.lists.push(new),
            });
            self.sheet = None;
        }
        if let Some(n) = at && u.button("forget list", r(x + iw - 106.0, foot, 106.0, 48.0), Kind::Quiet, None, "Remove", "", true) {
            self.record(|i| {
                if n < i.lists.len() {
                    i.lists.remove(n);
                }
            });
            self.sheet = None;
        }
    }

    /* ---------- another Minecraft ---------- */
    pub(super) fn version_sheet(&mut self, u: &mut Ui, x: f32, y: f32, iw: f32, foot: f32, to: &str) {
        let t = u.theme;
        let Some(i) = self.current().cloned() else { return };
        let at = |v: &str| match &self.versions { Some(Ok(l)) => l.iter().position(|x| x.id == v), _ => None };
        // The list of versions runs from new to old.
        let older = at(to).zip(at(&i.version)).is_some_and(|(to, now)| to > now);
        let mut y = y + u.block(&format!("{} runs {} now. Its mods and packs are updated for {to}, and those that aren't ready are switched off.", i.name, describe(&i)), x, y, iw, 15.0, false, t.ink) + 10.0;
        let risk = if older { "Worlds you opened in a newer Minecraft can break in an older one." } else { "Worlds you open in the newer Minecraft can't go back to the old one." };
        y += u.block(risk, x, y, iw, 14.0, false, if older { t.bad } else { t.soft }) + 14.0;
        let ready = self.mods.ready.take();
        match &ready {
            None => u.text("Asking Modrinth which mods are ready", x, y, iw, 15.0, false, t.soft),
            Some(Err(e)) => {
                u.block(e, x, y, iw, 15.0, false, t.bad);
            }
            Some(Ok(all)) => {
                let late: Vec<&Item> = all.iter().filter(|i| i.kind == What::Mod && !i.fits && !i.off).collect();
                let mods = all.iter().filter(|i| i.kind == What::Mod && !i.off).count();
                let words = match (mods, late.len()) {
                    (0, _) => "There are no mods to move.".to_string(),
                    (n, 0) => format!("All {} are ready for {to}.", count(n as u64, "mod")),
                    (n, l) => format!("{} of {n} mods are ready. {}:", n - l, if l == 1 { "This one isn't".into() } else { format!("These {l} aren't") }),
                };
                u.text(&words, x, y, iw, 15.0, true, t.ink);
                let v = r(x, y + 26.0, iw + 10.0, foot - 74.0 - y - 26.0);
                const ROW: f32 = 28.0;
                let off = u.scroll("late", v, late.len() as f32 * ROW);
                u.clip_to(Some(v));
                for (n, i) in late.iter().enumerate().skip((off / ROW) as usize).take((v.h / ROW) as usize + 2) {
                    let why = if i.project.is_empty() { "added by hand, so Overgrove can't tell" } else { "nothing for this version yet" };
                    let ty = v.y + n as f32 * ROW - off + 4.0;
                    let tw = u.measure(&i.title, 14.0, true).min(iw * 0.55);
                    u.text(&i.title, x, ty, iw * 0.55, 14.0, true, t.ink);
                    u.text(why, x + tw + 10.0, ty, iw - tw - 20.0, 14.0, false, t.soft);
                }
                u.clip_to(None);
            }
        }
        let can = matches!(ready, Some(Ok(_))) && !self.busy("change version");
        self.mods.ready = ready;
        let keep = self.store.settings.back_up_first;
        if u.switch("back up first", r(x - 12.0, foot - 66.0, iw + 24.0, 56.0), "Back it up first", "Keeps a full copy, with its worlds, in the group Backups", keep) {
            self.store.settings.back_up_first = !keep;
            self.save();
        }
        let half = (iw - 8.0) / 2.0;
        if u.button("copy version", r(x, foot, half, 48.0), Kind::Quiet, Some("copy"), &format!("New copy on {to}"), "", can) {
            self.sheet = None;
            let (biome, to) = (self.free_biome(), to.to_string());
            self.job("change version", &format!("Copying {} to {to}", i.name), move |tick| {
                let mut s = Store::open();
                let mut n = duplicate(&mut s, &i.id, &format!("{} {to}", i.name), tick)?;
                (n.biome, n.version, n.loader_version) = (biome, to, None);
                match s.save_instance(&n).and_then(|()| place_of(&s, &n).move_over(tick)) {
                    Ok(late) => Ok((n, late)),
                    Err(e) => {
                        let _ = s.remove(&n.id);
                        Err(e)
                    }
                }
            }, |a, (n, late)| {
                let name = n.name.clone();
                a.welcome_in(n);
                if !late.is_empty() {
                    a.say(format!("{name} is ready. Switched off because they aren't: {}.", named(&late)));
                }
            });
            self.jobs.makes_instance("change version");
            return;
        }
        if u.button("move version", r(x + half + 8.0, foot, half, 48.0), Kind::Primary, None, &format!("Change to {to}"), "", can) && !self.in_use(&i.id) {
            self.sheet = None;
            let (to, id) = (to.to_string(), i.id.clone());
            let now = to.clone();
            self.job("change version", &format!("Changing {} to {to}", i.name), move |tick| {
                let mut s = Store::open();
                let copy = if keep {
                    let mut b = duplicate(&mut s, &i.id, &format!("{} (backup, {})", i.name, i.version), tick)?;
                    b.group = "Backups".into();
                    s.save_instance(&b)?;
                    Some(b)
                } else {
                    None
                };
                let mut place = place_of(&s, &i);
                place.keep(&i, &format!("Before changing to {to}"))?;
                place.lock.mc = to;
                match place.move_over(tick) {
                    Ok(late) => Ok((copy, late)),
                    Err(e) => {
                        // Halfway is worse than not at all.
                        if let Some(was) = place.setups().first() {
                            place.go_back(was)?;
                        }
                        if let Some(b) = copy {
                            let _ = s.remove(&b.id);
                        }
                        Err(e)
                    }
                }
            }, move |a, (copy, late)| {
                a.store.instances.extend(copy);
                if let Some(i) = a.store.instances.iter_mut().find(|i| i.id == id) {
                    (i.version, i.loader_version) = (now.clone(), None);
                    let i = i.clone();
                    if let Err(e) = a.store.save_instance(&i) {
                        a.say(e);
                        return;
                    }
                }
                a.manage.forget_checks();
                a.say(if late.is_empty() { format!("Now on Minecraft {now}.") } else { format!("Now on Minecraft {now}. Switched off because they aren't ready: {}.", named(&late)) });
            });
        }
    }

    /* ---------- the broken mod ---------- */
    /// A game ended. During a search, that is the moment to ask how it went.
    pub(super) fn ask_how_it_went(&mut self, id: &str) {
        if self.current().is_some_and(|i| i.id == id && self.place(i).hunt().is_some()) {
            self.open(Sheet::Hunt);
        }
    }
    fn hunt_step(&mut self, i: &Instance, key: &'static str, f: impl FnOnce(&Place) -> Result<Option<Hunt>, String> + Send + 'static) {
        if self.in_use(&i.id) {
            return;
        }
        let place = self.place(i);
        self.job(key, "Switching mods", move |_| f(&place), |a, h| a.mods.hunt = h);
    }
    pub(super) fn hunt_sheet(&mut self, u: &mut Ui, x: f32, y: f32, iw: f32, foot: f32) {
        let t = u.theme;
        let Some(i) = self.current().cloned() else { return };
        let half = (iw - 8.0) / 2.0;
        let (left, right) = (r(x, foot, half, 48.0), r(x + half + 8.0, foot, half, 48.0));
        let idle = !self.busy("hunt");
        let titles = |a: &App, h: &Hunt| h.suspects.iter().map(|f| a.items.iter().find(|i| i.file == *f).map_or(f.clone(), |i| i.title.clone())).collect::<Vec<_>>();
        let Some(h) = self.mods.hunt.clone() else {
            let n = self.items.iter().filter(|i| i.kind == What::Mod && !i.off).count();
            let mut y = y + u.block(&format!("{} has {} switched on. If one of them breaks the game, this finds it.", i.name, count(n as u64, "mod")), x, y, iw, 15.0, false, t.ink) + 12.0;
            y += u.block(&format!("Overgrove switches half of them off, you start the game, and say whether it broke. That halves the question each time, so about {} will do.", count((n.max(2) as f32).log2().ceil() as u64, "start")), x, y, iw, 15.0, false, t.soft) + 12.0;
            u.block("Nothing is deleted, and you can stop at any time. Use a test world: worlds can lose blocks from mods that are off.", x, y, iw, 15.0, false, t.soft);
            if u.button("start hunt", r(x, foot, iw, 48.0), Kind::Primary, None, if idle { "Start the search" } else { "Looking at your mods" }, "", idle && n > 1) {
                self.hunt_step(&i, "hunt", |p| {
                    let h = p.new_hunt();
                    p.follow(&h)?;
                    Ok(Some(h))
                });
            }
            return;
        };
        let end = |a: &mut App, leave: bool, h: Hunt| {
            a.sheet = None;
            a.hunt_step(&i, "hunt", move |p| p.end_hunt(&h, leave).map(|()| None));
        };
        if h.found {
            let who = named(&titles(self, &h));
            let words = if h.wrong {
                "It broke without that mod too, so the cause isn't one mod alone. It may be two that don't get along, the loader, or Minecraft itself. The Log tab says more.".to_string()
            } else {
                format!("It looks like {who}. {} off now, and every other mod is on again, except those that need it. Play once to be sure.", if h.suspects.len() == 1 { "It is" } else { "They are" })
            };
            u.block(&words, x, y, iw, 15.0, false, t.ink);
            let third = (iw - 16.0) / 3.0;
            if h.wrong {
                if u.button("hunt end", r(x, foot, iw, 48.0), Kind::Primary, None, "Switch everything back on", "", idle) {
                    end(self, false, h);
                }
                return;
            }
            if u.button("hunt broke", r(x, foot, third, 48.0), Kind::Quiet, None, "Still broken", "", idle) {
                let mut h = h.clone();
                h.answer(true);
                self.hunt_step(&i, "hunt", move |p| p.follow(&h).map(|()| Some(h)));
            }
            if u.button("hunt play", r(x + third + 8.0, foot, third, 48.0), Kind::Quiet, Some("play"), "Play", "", idle) {
                self.sheet = None;
                self.start(&i.id, None);
            }
            if u.button("hunt keep", r(x + 2.0 * (third + 8.0), foot, third, 48.0), Kind::Primary, None, "Leave it off", "", idle) {
                end(self, true, h);
            }
            return;
        }
        let y = y + u.block(&format!("Start {}. {} of {} mods are on, and {} are still in question. About {} to go.", h.round, h.on.len(), h.total(), h.suspects.len(), count(h.left() as u64, "start")), x, y, iw, 15.0, true, t.ink) + 12.0;
        u.block("Play until it breaks, or until it would have. Then say here how it went.", x, y, iw, 15.0, false, t.soft);
        let up = foot - 56.0;
        for (key, b, words, broke) in [("hunt broke", r(left.x, up, left.w, 48.0), "It broke", true), ("hunt fine", r(right.x, up, right.w, 48.0), "It worked", false)] {
            if u.button(key, b, Kind::Quiet, None, words, "", idle) {
                let mut h = h.clone();
                h.answer(broke);
                self.hunt_step(&i, "hunt", move |p| p.follow(&h).map(|()| Some(h)));
            }
        }
        if u.button("hunt stop", left, Kind::Ghost, None, "Stop and switch back", "", idle) {
            end(self, false, h.clone());
        }
        if u.button("hunt play", right, Kind::Primary, Some("play"), "Play", "", idle) {
            self.sheet = None;
            self.start(&i.id, None);
        }
    }

    /* ---------- share codes ---------- */
    pub(super) fn share_code(&mut self, i: &Instance) {
        let (place, i) = (self.place(i), i.clone());
        self.job("share code", "Making a code", move |_| Shared::code(&i, &place), |a, (code, left)| {
            let ok = win::copy(&code);
            a.say(match (ok, left) {
                (false, _) => "Another program is using the clipboard. Try again.".into(),
                (_, 0) => "Code copied. Send it to a friend, who chooses Import and Paste a code.".into(),
                (_, n) => format!("Code copied, without {} that Modrinth doesn't have. Send those yourself.", count(n as u64, "file")),
            });
        });
    }
    pub(super) fn build_from_code(&mut self) {
        match Shared::read(&win::clipboard()) {
            Err(e) => self.say(e),
            Ok(s) => {
                self.sheet = None;
                let biome = self.free_biome();
                self.job("from code", "Building your friend's instance", move |tick| s.build(&mut Store::open(), biome, &place_of, tick), |a, (i, gone)| {
                    a.welcome_in(i);
                    if gone > 0 {
                        a.say(format!("Ready, but {} from your friend's instance can't be downloaded any more.", count(gone as u64, "thing")));
                    }
                });
                self.jobs.makes_instance("from code");
            }
        }
    }
}
