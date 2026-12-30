//! How much was played, and on which days. Only ever kept on this PC.
use crate::{Instance, SessionRecord};
use std::collections::BTreeMap;

const DAY: u64 = 86_400;
/// Days are counted from 1970 on the player's own clock, which is `offset` seconds ahead of UTC.
pub fn day_of(unix: u64, offset: i64) -> u32 {
    (unix.saturating_add_signed(offset) / DAY) as u32
}
/// Month and day of a day counted from 1970.
pub fn month_day(day: u32) -> (u32, u32) {
    // Years that start in March put the odd month last. From Howard Hinnant's date algorithms.
    let z = day + 719_468;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let m = (5 * doy + 2) / 153;
    (if m < 10 { m + 3 } else { m - 9 }, doy - (153 * m + 2) / 5 + 1)
}

impl Instance {
    /// Adds a finished game. Days from before Overgrove counted them come from the last few games.
    pub fn played(&mut self, s: SessionRecord, offset: i64) {
        if self.days.is_empty() {
            for old in std::mem::take(&mut self.sessions).iter().rev() {
                self.spread(old, offset);
                self.sessions.insert(0, old.clone());
            }
        }
        self.spread(&s, offset);
        self.total_seconds += s.seconds;
        self.sessions.insert(0, s);
        self.sessions.truncate(20);
    }
    /// A game past midnight belongs to both days.
    fn spread(&mut self, s: &SessionRecord, offset: i64) {
        let (mut at, end) = (s.started, s.started + s.seconds);
        while at < end {
            let day = day_of(at, offset);
            let next = ((day as u64 + 1) * DAY).saturating_add_signed(-offset).min(end);
            *self.days.entry(day).or_default() += (next - at) as u32;
            at = next;
        }
    }
}

#[derive(Default, Debug, PartialEq)]
pub struct Recap {
    pub seconds: u64,
    /// Id and seconds.
    pub favourite: Option<(String, u64)>,
    pub days: BTreeMap<u32, u32>,
    pub longest_streak: u32,
    /// Still going: played today or yesterday.
    pub streak: u32,
    pub best: Option<(u32, u32)>,
}
pub fn recap(instances: &[Instance], today: u32, offset: i64) -> Recap {
    let mut r = Recap::default();
    for i in instances {
        r.seconds += i.total_seconds;
        if i.total_seconds > r.favourite.as_ref().map_or(0, |f| f.1) {
            r.favourite = Some((i.id.clone(), i.total_seconds));
        }
        let mut i = i.clone();
        if i.days.is_empty() {
            std::mem::take(&mut i.sessions).iter().for_each(|s| i.spread(s, offset));
        }
        i.days.iter().for_each(|(d, s)| *r.days.entry(*d).or_default() += s);
    }
    // A game that closed at once is no day of playing.
    r.days.retain(|_, s| *s >= 60);
    let (mut run, mut last) = (0, 0);
    for (&d, &s) in &r.days {
        run = if d == last + 1 { run + 1 } else { 1 };
        last = d;
        r.longest_streak = r.longest_streak.max(run);
        if s > r.best.map_or(0, |b| b.1) {
            r.best = Some((d, s));
        }
    }
    r.streak = if last + 1 >= today { run } else { 0 };
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn days_streaks_and_favourites() {
        assert_eq!((month_day(0), month_day(20_816), month_day(19_782)), ((1, 1), (12, 29), (2, 29)));
        let new = |id: &str| serde_json::from_str::<Instance>(&format!(r#"{{"id":"{id}","name":"{id}","version":"1.21","loader":"Vanilla","loader_version":null,"biome":"forest"}}"#)).unwrap();
        let game = |day: u64, hour: u64, seconds| SessionRecord { started: day * DAY + hour * 3600, seconds, crashed: false, summary: String::new() };
        let (mut a, mut b) = (new("a"), new("b"));
        // From an older Overgrove: no days yet.
        (a.sessions, a.total_seconds) = (vec![game(100, 5, 3600)], 50_000);
        a.played(game(101, 23, 7200), 0); // past midnight
        b.played(game(103, 5, 600), 0);
        b.played(game(110, 5, 20), 0);
        let r = recap(&[a.clone(), b], 104, 0);
        assert_eq!(r.days, BTreeMap::from([(100, 3600), (101, 3600), (102, 3600), (103, 600)]));
        assert_eq!((r.longest_streak, r.streak, r.best), (4, 4, Some((100, 3600))));
        assert_eq!((r.seconds, r.favourite), (57_820, Some(("a".into(), 57_200))));
        assert_eq!(recap(&[a], 105, 0).streak, 0);
        // Seven hours ahead, 23:00 is already the next day.
        assert_eq!(day_of(23 * 3600, 7 * 3600), 1);
    }
}
