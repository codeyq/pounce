//! What the machine is doing, for the status cluster (4.3). Sampled while frames are drawn, never by waking an idle window.
use crate::session::Session;
use parking_lot::Mutex;
use pn_base::*;
use pn_ui::prelude::Ui;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

#[derive(Default)]
struct Disk {
    free: Option<u64>,
    /// Bytes of the cache on disk.
    cache: Option<u64>,
}
#[derive(Default)]
pub struct Status {
    /// GPU share of this application, 0..1, and its maximum over five seconds.
    pub gpu: f32,
    pub gpu_max: f32,
    samples: VecDeque<(Instant, u64)>,
    peaks: VecDeque<(Instant, f32)>,
    /// Frames dropped since playback started, and when the number last grew.
    pub dropped: u64,
    grew: Option<Instant>,
    disk: Arc<Mutex<Disk>>,
    disk_at: Option<Instant>,
    cache_at: Option<Instant>,
}
impl Status {
    pub fn tick(&mut self, s: &Session, ui: &mut Ui) {
        let now = Instant::now();
        let d = s.app.engine.playback.stats().dropped + s.app.engine.source.stats().dropped;
        if d > self.dropped {
            self.grew = Some(now);
        }
        self.dropped = d;
        if self.growing() {
            ui.repaint_after(2.0);
        }
        self.disk(s, now);
        if !s.real {
            return;
        }
        // twice a second is readable; more is noise
        if self.samples.back().is_none_or(|l| (now - l.0).as_secs_f32() >= 0.5) {
            self.samples.push_back((now, pn_gpu::busy_us()));
            while self.samples.len() > 2 && (now - self.samples[0].0).as_secs_f32() > 1.2 {
                self.samples.pop_front();
            }
            let (a, b) = (self.samples[0], self.samples[self.samples.len() - 1]);
            let dt = (b.0 - a.0).as_secs_f32();
            self.gpu = if dt > 0.1 { ((b.1 - a.1) as f32 * 1e-6 / dt).clamp(0.0, 1.0) } else { 0.0 };
            self.peaks.push_back((now, self.gpu));
            while self.peaks.front().is_some_and(|p| (now - p.0).as_secs_f32() > 5.0) {
                self.peaks.pop_front();
            }
            self.gpu_max = self.peaks.iter().map(|p| p.1).fold(0.0, f32::max);
        }
        // until what is shown has come to rest
        if self.gpu_max >= 0.005 {
            ui.repaint_after(0.51);
        }
    }
    /// Frames were dropped in the last two seconds.
    pub fn growing(&self) -> bool {
        self.grew.is_some_and(|t| t.elapsed().as_secs_f32() < 2.0)
    }
    fn disk(&mut self, s: &Session, now: Instant) {
        let every = if s.real { 10.0 } else { f32::MAX };
        if self.disk_at.is_some_and(|t| (now - t).as_secs_f32() < every) {
            return;
        }
        self.disk_at = Some(now);
        let (d, p) = (self.disk.clone(), render_volume(s));
        sys::spawn("pounce.disk", sys::Qos::Utility, move || {
            let f = sys::free_space(&p);
            d.lock().free = f;
        });
    }
    pub fn free(&self) -> Option<u64> {
        self.disk.lock().free
    }
    /// Size of the cache on disk; measured in the background when asked for.
    pub fn cache_on_disk(&mut self, ui: &Ui) -> Option<u64> {
        if self.cache_at.is_none_or(|t| t.elapsed().as_secs() > 20) {
            self.cache_at = Some(Instant::now());
            let (d, w) = (self.disk.clone(), ui.waker());
            sys::spawn("pounce.disk", sys::Qos::Utility, move || {
                let n = pn_base::cache::size();
                d.lock().cache = Some(n.bytes + n.kept);
                w.wake();
            });
        }
        self.disk.lock().cache
    }
}
/// Where renders go: the folder of the last job, else the project's, else the movies folder.
pub fn render_volume(s: &Session) -> PathBuf {
    let last = s.app.engine.exporter.list().last().map(|j| PathBuf::from(&j.path));
    let project = (!s.f.p.path.is_empty()).then(|| PathBuf::from(&s.f.p.path));
    last.or(project).and_then(|p| p.parent().map(|p| p.to_path_buf())).unwrap_or_else(|| home_dir().join("Movies"))
}
/// "478 GB", "1.2 TB", "830 MB".
pub fn bytes(n: u64) -> String {
    let g = n as f64 / 1e9;
    if g >= 1000.0 {
        pn_ui::num!("{:.1} TB", g / 1000.0)
    } else if g >= 10.0 {
        format!("{g:.0} GB")
    } else if g >= 1.0 {
        pn_ui::num!("{g:.1} GB")
    } else if n >= 1_000_000 {
        format!("{:.0} MB", n as f64 / 1e6)
    } else {
        format!("{:.0} KB", (n as f64 / 1e3).ceil())
    }
}
/// "62 %" from 0..1.
pub fn percent(v: f32) -> String {
    format!("{:.0} %", v * 100.0)
}
/// "0:42", "1:02:11".
pub fn span(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_read_well() {
        assert_eq!(
            [bytes(478_000_000_000), bytes(1_240_000_000_000), bytes(3_300_000_000), bytes(830_000_000)],
            ["478 GB", "1.2 TB", "3.3 GB", "830 MB"]
        );
        assert_eq!((percent(0.624), span(84.2), span(3731.0)), ("62 %".into(), "1:24".into(), "1:02:11".into()));
    }
}
