//! Pipelines of node programs. A program is specialised (compiled into the layer shader) on a background thread; until its pipeline is ready the
//! interpreter draws the same picture, so neither playback nor a still ever waits for a compiler. Exports ask for exactness and do wait: all
//! their frames are made by the same code.
use crate::compose::Renderer;
use crate::*;

/// A node program: structure hash (0 = none), operations and what their nodes have, registers stored at the end (compute stages), extended operations.
#[derive(Copy, Clone)]
pub(crate) struct Code<'a> {
    pub sig: u64,
    pub ops: &'a [[u32; 4]],
    pub shapes: &'a [u32],
    pub stores: &'a [u32],
    pub ext: bool,
}
impl Code<'_> {
    fn key(&self) -> u64 {
        let sig = hash64(bytemuck::cast_slice(self.shapes), self.sig);
        if self.ext { sig ^ 0x5eed_0000_0000 } else { sig }
    }
    fn source(&self) -> String {
        compose::layer_source(Some(&grade::jit_stage(self.ops, self.shapes, self.stores)), self.ext)
    }
}
type Job = Box<dyn FnOnce() + Send>;
#[derive(Default)]
struct State {
    /// None: did not compile (the interpreter stays).
    libs: HashMap<u64, Option<Lib>>,
    /// Programs with the function constants and formats whose pipelines exist.
    ready: HashSet<u64>,
    /// Newest last; it is compiled first because it is what is being looked at.
    queue: Vec<(u64, Job)>,
    running: Option<u64>,
    /// How layers with programs were drawn lately for those who wait, the last one first (`ahead`).
    ways: Vec<Way>,
}
/// What a pipeline of a layer is made with beside its program.
#[derive(Clone, PartialEq)]
pub(crate) struct Way {
    pub variant: u64,
    pub constants: Vec<(u32, Const)>,
    pub format: Fmt,
}
/// A timeline has pictures of a few cameras, each with and without what else it may be drawn with.
const WAYS: usize = 4;
#[derive(Default)]
pub(crate) struct Jit(Mutex<State>);
/// Waiting jobs; older ones are asked for again when they are needed again.
const QUEUE: usize = 12;

impl Jit {
    fn library(&self, key: u64, source: impl FnOnce() -> String) -> Option<Lib> {
        if let Some(l) = self.0.lock().libs.get(&key) {
            return l.clone();
        }
        let l = gpu()
            .compile("layer.jit", &source())
            .map_err(|e| loge!("render", "node program does not compile, it stays interpreted: {e:#}"))
            .ok();
        self.0.lock().libs.entry(key).or_insert(l).clone()
    }
    fn build<P>(&self, key: u64, id: u64, source: impl FnOnce() -> String, make: &impl Fn(&Lib) -> Result<P>) -> Option<P> {
        let lib = self.library(key, source)?;
        match make(&lib) {
            Ok(p) => {
                self.0.lock().ready.insert(id);
                Some(p)
            }
            Err(e) => {
                loge!("render", "node program has no pipeline, it stays interpreted: {e:#}");
                self.0.lock().libs.insert(key, None);
                None
            }
        }
    }
    /// A panic while compiling costs its program the specialisation, not all others the worker.
    fn guarded(&self, key: u64, work: impl FnOnce()) {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).is_err() {
            loge!("render", "node program failed while compiling, it stays interpreted");
            self.0.lock().libs.insert(key, None);
        }
    }
    fn enqueue(self: &Arc<Self>, id: u64, job: Job) {
        let mut s = self.0.lock();
        s.queue.push((id, job));
        if s.queue.len() > QUEUE {
            drop(s.queue.remove(0));
        }
        if s.running.is_some() {
            return;
        }
        s.running = Some(id);
        drop(s);
        let me = self.clone();
        sys::spawn("pounce.jit", sys::Qos::UserInitiated, move || {
            while let Some(job) = me.next() {
                job()
            }
        });
    }
    fn next(&self) -> Option<Job> {
        let mut s = self.0.lock();
        let next = s.queue.pop();
        s.running = next.as_ref().map(|j| j.0);
        next.map(|j| j.1)
    }
}
impl Renderer {
    /// Layers of some program are drawn this way: those of others will be.
    pub(crate) fn way(&self, w: Way) {
        let mut s = self.jit.0.lock();
        if s.ways.first() != Some(&w) {
            s.ways.retain(|x| *x != w);
            s.ways.insert(0, w);
            s.ways.truncate(WAYS)
        }
    }
    /// Makes of a program what is not there yet: its library, and the pipelines of the ways in which others were drawn. Returns how many.
    fn made_ahead(&self, code: Code) -> usize {
        let key = code.key();
        let (known, ways) = {
            let s = self.jit.0.lock();
            let id = |w: &Way| hash64(&w.variant.to_le_bytes(), key);
            (s.libs.contains_key(&key), s.ways.iter().filter(|w| !s.ready.contains(&id(w))).cloned().collect::<Vec<_>>())
        };
        let mut n = !known as usize;
        let Some(lib) = self.jit.library(key, || code.source()) else { return n };
        for w in ways {
            // (of a library that is good, a pipeline that cannot be made is no reason to give it up: it may never be asked for)
            if layer::pipeline(&lib, &w.constants, w.format).is_ok() {
                self.jit.0.lock().ready.insert(hash64(&w.variant.to_le_bytes(), key));
                n += 1
            }
        }
        n
    }
    /// What the pictures of `plan` need of the compiler and is not there yet is made, and nothing is drawn: the programs of its grades. For a render that draws
    /// something else meanwhile and would wait for each of them at its cut. Returns how many things were made.
    pub fn ahead(&self, plan: &Plan) -> usize {
        let timeline = compose::of_timeline(plan);
        let layers = plan.items.iter().flat_map(|i| match i {
            Item::Layer(l) => [Some(l), None],
            Item::Transition { a, b, .. } => [a.as_ref(), b.as_ref()],
        });
        let mut n = 0;
        for l in layers.flatten().chain(&timeline) {
            if let Content::Nested(p) = &l.content {
                n += self.ahead(p)
            }
            let c = self.compile(plan, l, &mut RenderInfo::default());
            // (one that looks at its surroundings is drawn in stages, with what it finds there)
            if c.graph.is_none() && c.sig != 0 {
                let shapes = c.shapes(&c.ops);
                n += self.made_ahead(Code { sig: c.sig, ops: &c.ops, shapes: &shapes, stores: &[], ext: c.ext() })
            }
        }
        n
    }
    /// The pipeline of a program made by `make` from a shader library. `variant` identifies everything else `make` depends on.
    pub(crate) fn pipeline_of<P>(
        &self,
        code: Code,
        variant: u64,
        exact: bool,
        info: &mut RenderInfo,
        make: impl Fn(&Lib) -> Result<P> + Send + 'static,
    ) -> Result<P> {
        if code.sig != 0 {
            let (key, id) = (code.key(), hash64(&variant.to_le_bytes(), code.key()));
            let (lib, ready, waiting) = {
                let s = self.jit.0.lock();
                (s.libs.get(&key).cloned(), s.ready.contains(&id), s.running == Some(id) || s.queue.iter().any(|j| j.0 == id))
            };
            match lib {
                Some(Some(l)) if ready => {
                    info.jit = true;
                    return make(&l);
                }
                Some(None) => {}
                _ if exact => {
                    if let Some(p) = self.jit.build(key, id, || code.source(), &make) {
                        info.jit = true;
                        return Ok(p);
                    }
                }
                _ if waiting => {}
                _ => {
                    let (jit, source) = (self.jit.clone(), code.source());
                    let interpreter = self.interpreter(code.ext)?;
                    let p = make(&interpreter)?;
                    info.interpreted += 1;
                    self.jit.enqueue(id, Box::new(move || jit.guarded(key, || drop(jit.build(key, id, || source, &make)))));
                    return Ok(p);
                }
            }
            info.interpreted += 1;
        }
        make(&self.interpreter(code.ext)?)
    }
    fn interpreter(&self, ext: bool) -> Result<Lib> {
        if ext { self.ext_lib() } else { Ok(self.lib().clone()) }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A program whose compilation panics is given up; the worker goes on with the next.
    #[test]
    fn panics_do_not_stop_the_worker() {
        let jit = Arc::new(Jit::default());
        let (tx, rx) = std::sync::mpsc::channel();
        let (j, t) = (jit.clone(), tx.clone());
        jit.enqueue(1, Box::new(move || j.guarded(1, || panic!("test"))));
        assert!((0..200).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(5));
            let s = jit.0.lock();
            s.running.is_none() && matches!(s.libs.get(&1), Some(None))
        }));
        jit.enqueue(2, Box::new(move || t.send(()).unwrap()));
        rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    }
}
