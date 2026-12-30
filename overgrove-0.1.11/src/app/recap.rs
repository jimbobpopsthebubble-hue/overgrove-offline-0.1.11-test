//! The card with your time in Minecraft.
use super::*;

/// Wide enough for half a year of weeks, and the shape of a picture to share.
pub const CARD: [f32; 2] = [492.0, 392.0];
const WEEKS: u32 = 26;
const DARK: Rgba = hex(0x10261A);

impl App {
    pub(super) fn recap_sheet(&mut self, u: &mut Ui, g: &Gfx, x: f32, y: f32, iw: f32, foot: f32) {
        self.draw_card(u, g, r(x + (iw - CARD[0]) / 2.0, y, CARD[0], CARD[1]), 22.0);
        let half = (iw - 8.0) / 2.0;
        if u.button("save card", r(x, foot, half, 48.0), Kind::Primary, Some("import"), "Save picture", "", true) {
            let hwnd = self.hwnd;
            self.card_to = win::save_as(hwnd, "Save your time in Minecraft", "PNG picture|*.png", "My time in Minecraft.png");
        }
        if u.button("copy card", r(x + half + 8.0, foot, half, 48.0), Kind::Quiet, Some("copy"), "Copy picture", "", true) {
            self.card_to = Some(std::env::temp_dir().join(COPY));
        }
    }
    /// The picture is written: tell the player, or hand it to the clipboard.
    pub fn card_done(&mut self, to: &Path, ok: bool) {
        let copy = to.ends_with(COPY);
        let ok = ok && (!copy || win::copy_image(to));
        if copy {
            let _ = std::fs::remove_file(to);
        }
        self.say(match (ok, copy) {
            (true, true) => "Copied. Paste it anywhere.",
            (true, false) => "Saved.",
            (false, _) => "That picture could not be made.",
        });
    }
    pub fn draw_card(&self, u: &mut Ui, g: &Gfx, c: Rect, radius: f32) {
        let offset = win::offset();
        let today = day_of(now(), offset);
        let sum = recap(&self.store.instances, today, offset);
        let (ink, soft) = (hex(0xFFFFFF), hex(0xB9CFC0));
        let leaf = hex(0x58C27D);
        u.fill(c, radius, DARK);
        let (x, y, w) = (c.x + 26.0, c.y + 24.0, c.w - 52.0);

        let name = self.accounts.current().map_or("Your", |a| &a.name).to_string();
        let key = self.skin();
        if self.textures {
            self.skin_parts(u, g, &key, x, y - 1.0, 2.5, &[[8., 8., 8., 8., 0., 0.], [40., 8., 8., 8., 0., 0.]]);
        }
        u.text(&if name == "Your" { "Your time in Minecraft".into() } else { format!("{name} in Minecraft") }, x + if self.textures { 30.0 } else { 0.0 }, y, w - 140.0, 15.0, true, soft);
        let (big, unit) = if sum.seconds >= 3600 { (sum.seconds / 3600, "hour") } else { (sum.seconds / 60, "minute") };
        let n = thousands(big as u32);
        let nw = u.measure(&n, 64.0, true);
        u.text(&n, x - 3.0, y + 24.0, nw + 8.0, 64.0, true, ink);
        u.text(if big == 1 { unit.to_string() } else { format!("{unit}s") }.as_str(), x + nw + 8.0, y + 60.5, 120.0, 20.0, true, ink);

        // The favourite, as the block it wears on Home.
        if let Some((i, s)) = sum.favourite.as_ref().and_then(|f| Some((self.store.instances.iter().find(|i| i.id == f.0)?, f.1))) {
            self.block_icon(u, &i.biome, c.x + c.w - 26.0 - 84.0, c.y + 20.0, 84.0);
            u.text(&format!("Mostly in {}, {}", i.name, span(s)), x, y + 104.0, w - 100.0, 15.0, false, ink);
        }

        // One square a day, a column a week, today in the last one.
        let (cell, gap) = ((w + 3.0) / WEEKS as f32 - 3.0, 3.0);
        let weekday = |d: u32| (d + 3) % 7; // Monday first
        let first = (today - weekday(today)).saturating_sub((WEEKS - 1) * 7);
        let most = sum.days.range(first..).map(|d| *d.1).max().unwrap_or(1).max(1) as f32;
        let top = y + 144.0;
        for d in first..=today {
            let at = r(x + ((d - first) / 7) as f32 * (cell + gap), top + weekday(d) as f32 * (cell + gap), cell, cell);
            let k = sum.days.get(&d).map_or(0.0, |s| 0.3 + 0.7 * (*s as f32 / most).sqrt());
            u.fill(at, 3.0, [0, 1, 2, 3].map(|c| hex(0x1D3B2A)[c] + (leaf[c] - hex(0x1D3B2A)[c]) * k));
        }
        let low = top + 7.0 * (cell + gap) + 16.0;
        let best = sum.best.map_or("None yet".into(), |(d, s)| {
            let (m, day) = month_day(d);
            format!("{}, {day} {}", span(s as u64), ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][m as usize - 1])
        });
        let days = |n: u32| count(n as u64, "day");
        let third = w / 3.0;
        for (n, (what, much)) in [("Longest streak", days(sum.longest_streak)), ("Days played", days(sum.days.len() as u32)), ("Longest day", best)].iter().enumerate() {
            u.text(much, x + third * n as f32, low, third - 6.0, 15.0, true, ink);
            u.text(what, x + third * n as f32, low + 20.0, third - 6.0, 13.0, false, soft);
        }
        u.icon("mark", c.x + c.w - 26.0 - 96.0, c.y + c.h - 33.0, 15.0, soft);
        u.text("Overgrove", c.x + c.w - 26.0 - 74.0, c.y + c.h - 33.0, 80.0, 13.0, true, soft);
    }
}
const COPY: &str = "overgrove-card.png";
fn span(s: u64) -> String {
    if s >= 3600 { count(s / 3600, "hour") } else { count(s / 60, "minute") }
}
