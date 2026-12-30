//! The first window of the downloaded file: install, and watch the land grow in when the textures land.
use super::*;
use crate::setup;

#[derive(PartialEq, Clone)]
pub enum Stage {
    Ask,
    Copying,
    Ready,
    Failed(String),
}
pub struct Welcome {
    menu: bool,
    desktop: bool,
    pub stage: Stage,
    again: bool,
}
impl Welcome {
    pub fn new() -> Welcome {
        Welcome { menu: true, desktop: true, stage: Stage::Ask, again: setup::installed() }
    }
}
impl App {
    pub(super) fn begin_install(&mut self) {
        let Some(w) = &mut self.welcome else { return };
        w.stage = Stage::Copying;
        let (menu, desktop) = (w.menu, w.desktop);
        if !self.textures {
            self.fetch_textures();
        }
        self.later(move || setup::install(menu, desktop), |a, r| {
            if let Some(w) = &mut a.welcome {
                w.stage = match r { Ok(()) => Stage::Ready, Err(e) => Stage::Failed(e) };
            }
        });
    }
    pub(super) fn welcome_panel(&mut self, u: &mut Ui) {
        let t = u.theme;
        let Some(w) = &self.welcome else { return };
        let (stage, menu, desktop, again) = (w.stage.clone(), w.menu, w.desktop, w.again);
        (u.alpha, u.live) = (1.0, true);
        let ph = 430.0;
        let p = r(48.0, (u.size[1] - ph) / 2.0, 428.0, ph);
        u.panel(p, 30.0);
        let (x, iw) = (p.x + 28.0, p.w - 56.0);
        u.icon("mark", x, p.y + 30.0, 46.0, t.ink);
        let done = stage == Stage::Ready && self.textures;
        u.text(if done { "Overgrove is ready" } else if stage != Stage::Ask { "Installing" } else if again { "Update Overgrove" } else { "Install Overgrove" }, x, p.y + 94.0, iw, 28.0, true, t.ink);
        let foot = p.y + ph - 80.0;
        if stage == Stage::Ask {
            u.block(&format!("Goes to {}. Minecraft's textures come straight from Mojang while it installs, about 40 MB.", setup::dir().display()), x, p.y + 138.0, iw, 14.0, false, t.soft);
            if u.switch("start menu", r(x - 12.0, p.y + 216.0, iw + 24.0, 46.0), "In the Start menu", "", menu) {
                self.welcome.as_mut().unwrap().menu ^= true;
            }
            if u.switch("on desktop", r(x - 12.0, p.y + 264.0, iw + 24.0, 46.0), "On the desktop", "", desktop) {
                self.welcome.as_mut().unwrap().desktop ^= true;
            }
            let bw = u.button_width("Just run it", false, false);
            if u.button("install", r(x, foot, iw - bw - 8.0, 52.0), Kind::Primary, None, if again { "Update" } else { "Install" }, "", true) {
                self.begin_install();
            }
            if u.button("just run", r(x + iw - bw, foot, bw, 52.0), Kind::Quiet, None, "Just run it", "", true) {
                self.welcome = None;
                if !self.textures {
                    self.fetch_textures();
                }
            }
            return;
        }
        let failed = self.waiting.clone().filter(|_| !self.fetching);
        let rows = [
            ("Overgrove", matches!(stage, Stage::Ready), if let Stage::Failed(e) = &stage { Some(e.clone()) } else { None }),
            ("Minecraft's textures, from Mojang", self.textures, failed.clone()),
        ];
        let mut y = p.y + 146.0;
        for (words, ok, bad) in rows {
            let a = if ok { 1.0 } else { 0.35 + 0.35 * (u.time * 3.0).sin().abs() * self.scene.motion as i32 as f32 };
            let was = u.alpha;
            u.alpha = if bad.is_some() { 1.0 } else { a };
            u.icon(if bad.is_some() { "close" } else { "check" }, x, y, 22.0, if bad.is_some() { t.bad } else if ok { t.leaf } else { t.soft });
            u.alpha = was;
            u.text(words, x + 34.0, y + 1.0, iw - 34.0, 16.0, true, t.ink);
            y += 32.0;
            if let Some(e) = bad {
                y += u.block(&e, x + 34.0, y - 4.0, iw - 34.0, 14.0, false, t.bad) + 10.0;
            }
        }
        if self.fetching {
            let b = r(x, y + 14.0, iw, 8.0);
            u.fill(b, 4.0, t.sunk);
            u.fill(r(b.x, b.y, (iw * self.fetched).max(8.0), 8.0), 4.0, t.leaf);
        }
        if done {
            if u.button("open it", r(x, foot, iw, 52.0), Kind::Primary, None, "Open Overgrove", "", true) {
                match setup::open_installed() {
                    Ok(()) => self.quit = true,
                    Err(e) => self.say(e),
                }
            }
        } else if failed.is_some() || matches!(stage, Stage::Failed(_)) {
            if u.button("try install", r(x, foot, iw, 52.0), Kind::Primary, None, "Try again", "", true) {
                self.begin_install();
            }
        }
        u.moving |= !done;
    }
}
