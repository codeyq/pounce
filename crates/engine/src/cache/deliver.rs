//! Kept pictures in renders: only when a job asks for it, and only as long as they prove to be what rendering gives. The first of every stretch that
//! is kept, and one in so many after it, are rendered as well and compared in every bit; one difference, and the rest of the job is rendered.
use super::worker::same;
use super::*;
use crate::frames::Reader;

const PROOF: i64 = 48;
pub struct Deliver {
    cache: Arc<Cache>,
    /// Frames that were taken, and how many of them were compared.
    pub used: i64,
    pub proven: i64,
    /// The last frame was taken.
    run: bool,
    /// What was different.
    pub broken: Option<String>,
}
impl Deliver {
    pub fn new(cache: Arc<Cache>) -> Deliver {
        Deliver { cache, used: 0, proven: 0, run: false, broken: None }
    }
    /// The kept picture of `plan`, unpacked by `cmd`. None: it is to be rendered.
    pub fn picture(&mut self, plan: &Plan, reader: &Reader, q: &Queue, cmd: &mut Cmd) -> Option<Tex> {
        let first = !std::mem::replace(&mut self.run, false);
        if self.broken.is_some() {
            return None;
        }
        reader.hold(plan);
        let id = plan.identity().ok()?;
        let p = self.cache.store().get(id.key, q)?;
        if first || self.used % PROOF == 0 {
            match same(reader, plan, &p) {
                Ok(true) => self.proven += 1,
                r => {
                    let why = r.err().map_or("it is not what rendering gives".into(), |e| format!("{e:#}"));
                    loge!("cache", "kept picture {} is not used: {why}", id.key);
                    self.cache.store().remove(id.key);
                    self.cache.ram.clear();
                    self.broken = Some(why);
                    return None;
                }
            }
        }
        let tex = p.unpack(cmd, q).ok()?;
        (self.run, self.used) = (true, self.used + 1);
        Some(tex)
    }
}
