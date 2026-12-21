#[derive(Clone, PartialEq)]
#[non_exhaustive]
pub struct Animation {
    pub duration: f32,
    pub delay: f32,
    pub running: bool,
    pub from: f32,
    pub to: f32,
    pub repeat: bool,
    pub property: String,
    pub key: String,
}
/// Per-mounted-node animation state. Pause preserves progress, changing
/// the key restarts it. The renderer only requests frames while running.
#[derive(Clone, Default)]
pub struct Clock {
    elapsed: f32,
    key: String,
}

impl Clock {
    fn elapsed(&self, a: &Animation) -> f32 {
        if self.key == a.key { self.elapsed } else { 0. }
    }
    pub fn active(&self, a: &Animation) -> bool {
        a.running && (a.repeat || self.elapsed(a) < a.duration + a.delay)
    }
    pub fn advance(&mut self, a: &Animation, seconds: f32) -> bool {
        if self.key != a.key {
            self.elapsed = 0.;
            self.key.clone_from(&a.key);
        }
        if self.active(a) && seconds.is_finite() {
            self.elapsed += seconds.max(0.);
            if a.repeat && self.elapsed >= a.delay + a.duration {
                self.elapsed = a.delay + (self.elapsed - a.delay) % a.duration;
            }
        }
        self.active(a)
    }
    pub fn value(&self, a: &Animation) -> f32 {
        let p = (self.elapsed(a) - a.delay).max(0.) / a.duration;
        let p = if a.repeat {
            p.fract()
        } else {
            1. - (1. - p.min(1.)).powi(3)
        };
        a.from + (a.to - a.from) * p
    }
}
