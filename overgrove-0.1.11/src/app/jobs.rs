//! Work off the main thread: quick questions, queued jobs with progress, and pictures.
use super::*;
use crate::{net, tex::Image};
use std::{
    collections::HashSet,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

type Task = Box<dyn FnOnce() + Send>;
pub type Tick<'a> = &'a (dyn Fn(&str, f32) -> bool + Sync);

pub struct JobState {
    now: Mutex<(String, f32)>,
    pub(super) steps: Steps,
    stop: AtomicBool,
}
pub struct Job {
    id: u64,
    pub key: String,
    pub title: String,
    /// It ends in a new instance, which the scene shows.
    pub makes: bool,
    state: Arc<JobState>,
}
impl Job {
    pub(super) fn is(&self, state: &Arc<JobState>) -> bool {
        Arc::ptr_eq(&self.state, state)
    }
    pub fn now(&self) -> (String, f32) {
        self.state.now.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}
#[derive(Default)]
pub struct Jobs {
    pub list: Vec<Job>,
    queue: Option<mpsc::Sender<Task>>,
    count: u64,
    pictures: Option<mpsc::Sender<(String, u32)>>,
    asked: HashSet<String>,
    pub(super) arrived: HashMap<String, Option<Image>>,
}

impl App {
    /// Runs `f` on its own thread and hands the answer back here.
    pub(super) fn later<T: Send + 'static>(&self, f: impl FnOnce() -> T + Send + 'static, then: impl FnOnce(&mut App, T) + Send + 'static) {
        self.background(move || {
            let v = f();
            News::Do(Box::new(move |a| then(a, v)))
        });
    }
    /// Long work: one at a time, with progress and a way to stop it.
    pub(super) fn job<T: Send + 'static>(&mut self, key: &str, title: &str, f: impl FnOnce(Tick) -> Result<T, String> + Send + 'static, then: impl FnOnce(&mut App, T) + Send + 'static) {
        if self.jobs.list.iter().any(|j| j.key == key) {
            return;
        }
        self.jobs.count += 1;
        let id = self.jobs.count;
        let state = Arc::new(JobState { now: Mutex::new(("Waiting".into(), 0.0)), steps: Default::default(), stop: AtomicBool::new(false) });
        self.jobs.list.push(Job { id, key: key.into(), title: title.into(), makes: false, state: state.clone() });
        let tx = self.tx.clone();
        let task: Task = Box::new(move || {
            let tick = |t: &str, p: f32| {
                step(&state.steps, t);
                *state.now.lock().unwrap_or_else(|e| e.into_inner()) = (t.into(), p);
                !state.stop.load(Relaxed)
            };
            let r = if state.stop.load(Relaxed) { Err(net::CANCELLED.into()) } else { std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&tick))).unwrap_or_else(|_| Err("Overgrove hit an internal error. Please report it.".into())) };
            let stopped = state.stop.load(Relaxed);
            step(&state.steps, match &r {
                Ok(_) => "Done",
                Err(_) if stopped => "Cancelled",
                Err(e) => e,
            });
            let _ = tx.send(News::Do(Box::new(move |a| {
                a.jobs.list.retain(|j| j.id != id);
                match r {
                    Ok(v) => then(a, v),
                    Err(_) if stopped => {}
                    Err(e) => a.say(e),
                }
                a.reload_items();
            })));
        });
        let q = self.jobs.queue.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel::<Task>();
            std::thread::spawn(move || rx.into_iter().for_each(|t| t()));
            tx
        });
        let _ = q.send(task);
    }
    pub(super) fn busy(&self, key: &str) -> bool {
        self.jobs.list.iter().any(|j| j.key == key)
    }

    pub(super) fn ask_picture(&mut self, key: &str, max: u32) {
        if key.is_empty() || !self.jobs.asked.insert(key.into()) {
            return;
        }
        let tx = self.tx.clone();
        let q = self.jobs.pictures.get_or_insert_with(|| {
            let (q, rx) = mpsc::channel::<(String, u32)>();
            let rx = Arc::new(Mutex::new(rx));
            for _ in 0..3 {
                let (rx, tx) = (rx.clone(), tx.clone());
                std::thread::spawn(move || {
                    loop {
                        let Ok((k, max)) = ({ rx.lock().unwrap_or_else(|e| e.into_inner()).recv() }) else { return };
                        let b = if k.starts_with("https://") || k.starts_with("http://") {
                            let url = k.strip_prefix("http://textures.minecraft.net/").map(|r| format!("https://textures.minecraft.net/{r}"));
                            net::bytes(url.as_deref().unwrap_or(&k), 12 << 20).ok()
                        } else {
                            std::fs::read(&k).ok()
                        };
                        let i = b.and_then(|b| net::picture(&b, max));
                        if tx.send(News::Do(Box::new(move |a| { a.jobs.arrived.insert(k, i); }))).is_err() {
                            return;
                        }
                    }
                });
            }
            q
        });
        let _ = q.send((key.into(), max));
    }
    /// A picture by web address or full path. Asks for it the first time, and shows a quiet square meanwhile.
    pub(super) fn picture(&mut self, u: &mut Ui, key: &str, max: u32, a: Rect, radius: f32) {
        if !u.has_photo(key) {
            self.ask_picture(key, max);
            match self.jobs.arrived.remove(key) {
                Some(Some(i)) => {
                    u.add_photo(key, &i);
                    self.jobs.asked.remove(key);
                }
                Some(None) => {
                    self.jobs.arrived.insert(key.into(), None);
                }
                None => {}
            }
        }
        if u.has_photo(key) {
            u.photo(key, a, radius, false);
        } else {
            u.fill(a, radius, u.theme.hover);
        }
    }
    /// Part of a small picture, texels sharp: a cape's back.
    pub(super) fn picture_part(&mut self, u: &mut Ui, key: &str, from: [f32; 4], a: Rect) {
        let name = format!("part {key}");
        if let Some(Some(Some(i))) = self.jobs.arrived.get(key).map(Some) {
            let i = i.clone();
            // High-resolution capes keep the same proportions.
            let k = i.w as f32 / 64.0;
            u.picture(&name, || Some(i), r(from[0] * k, from[1] * k, from[2] * k, from[3] * k), [a.x, a.y], [a.w, 0.0], [0.0, a.h], 0.0);
        } else {
            self.ask_picture(key, 2048);
            u.fill(a, 6.0, u.theme.hover);
        }
    }
    /// Bottom right: what is being fetched, and how far it is.
    pub(super) fn jobs_card(&mut self, u: &mut Ui) {
        let on = !self.jobs.list.is_empty() && self.launch.is_none();
        let a = u.ease(id("jobs"), on as i32 as f32);
        let Some(j) = self.jobs.list.first() else { return };
        if a < 0.02 {
            return;
        }
        let ((words, p), title, more) = (j.now(), j.title.clone(), self.jobs.list.len() - 1);
        let stop = j.state.clone();
        (u.alpha, u.live) = (a.min(1.0), on && self.menu.is_none());
        let t = u.theme;
        let b = r((u.size[0] - 440.0) / 2.0, u.size[1] - 28.0 - 78.0 * a, 440.0, 78.0);
        u.fill(b.grow(6.0), 26.0, [t.ink[0], t.ink[1], t.ink[2], 0.10]);
        u.panel(b, 20.0);
        let title = if more > 0 { format!("{title}, {more} more waiting") } else { title };
        let lw = u.button_width("Logs", false, false);
        let tw = b.w - 92.0 - lw;
        u.text(&title, b.x + 20.0, b.y + 13.0, tw, 15.0, true, t.ink);
        u.text(&words, b.x + 20.0, b.y + 34.0, tw, 13.0, false, t.soft);
        u.fill(r(b.x + 20.0, b.y + 59.0, tw, 5.0), 2.5, t.sunk);
        let p = u.ease(id("job bar"), p.clamp(0.0, 1.0)).clamp(0.0, 1.0);
        if p > 0.01 {
            u.fill(r(b.x + 20.0, b.y + 59.0, tw * p, 5.0), 2.5, t.leaf);
        }
        if u.button("stop job", r(b.x + b.w - 56.0, b.y + 19.0, 40.0, 40.0), Kind::Ghost, Some("close"), "", "Cancel", true) {
            stop.stop.store(true, Relaxed);
        }
        if u.button("job logs", r(b.x + b.w - 62.0 - lw, b.y + 19.0, lw, 40.0), Kind::Quiet, None, "Logs", "", true) {
            if let Some((name, job)) = self.jobs.first() {
                self.watch(name, Watch::Job(job));
            }
        }
    }
}
impl Jobs {
    /// This job ends in a new instance.
    pub(super) fn makes_instance(&mut self, key: &str) {
        if let Some(j) = self.list.iter_mut().find(|j| j.key == key) {
            j.makes = true;
        }
    }
    /// The one that is running.
    pub(super) fn first(&self) -> Option<(String, Arc<JobState>)> {
        self.list.first().map(|j| (j.title.clone(), j.state.clone()))
    }
}
impl JobState {
    pub(super) fn cancel(&self) {
        self.stop.store(true, Relaxed);
    }
}
