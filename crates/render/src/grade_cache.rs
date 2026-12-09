//! Compiled grades, kept while nothing they depend on changes: a grade that stands still is compiled once, not for every layer of every
//! frame. Keyed by identity: what is kept holds its grade, so an edit (copy on write) is always another object.
use crate::grade::{self, Compiled, Env};
use crate::luts::LutStore;
use parking_lot::Mutex;
use pn_base::*;
use pn_gpu::Tex;
use pn_model::Grade;
use std::sync::Arc;

struct Kept {
    grade: Arc<Grade>,
    env: Env,
    /// Time of an animated grade; None: the same at all times.
    t: Option<Time>,
    /// The LUT files it read, and what they were: a file that changes makes another texture.
    luts: Vec<(String, Option<Tex>)>,
    out: Arc<Compiled>,
    used: u64,
}
#[derive(Default)]
pub struct GradeCache {
    m: Mutex<(u64, Vec<Kept>)>,
}
const MAX: usize = 64;

impl GradeCache {
    pub fn global() -> &'static GradeCache {
        static C: std::sync::OnceLock<GradeCache> = std::sync::OnceLock::new();
        C.get_or_init(Default::default)
    }
    /// What `grade::compile_env` makes of it.
    pub fn compile(&self, g: &Arc<Grade>, t: Time, env: &Env, store: &LutStore) -> Compiled {
        let luts = luts(g, store);
        {
            let mut m = self.m.lock();
            m.0 += 1;
            let now = m.0;
            let hit = m.1.iter_mut().find(|k| Arc::ptr_eq(&k.grade, g) && same(&k.env, env) && k.t.is_none_or(|x| x == t) && same_luts(&k.luts, &luts));
            if let Some(k) = hit {
                k.used = now;
                let out = k.out.clone();
                drop(m);
                return (*out).clone();
            }
        }
        let out = Arc::new(grade::compile_env(g, t, env, store));
        let mut m = self.m.lock();
        if m.1.len() >= MAX {
            if let Some(i) = (0..m.1.len()).min_by_key(|i| m.1[*i].used) {
                m.1.swap_remove(i);
            }
        }
        let used = m.0;
        m.1.push(Kept { grade: g.clone(), env: *env, t: moving(g).then_some(t), luts, out: out.clone(), used });
        drop(m);
        (*out).clone()
    }
    /// Forgets everything (memory pressure, project close).
    pub fn purge(&self) {
        self.m.lock().1.clear()
    }
}
/// Some value changes with time.
fn moving(g: &Grade) -> bool {
    g.nodes.iter().any(|n| n.params.any_animated() || n.windows.iter().any(|w| w.params.any_animated()))
}
fn same(a: &Env, b: &Env) -> bool {
    a.space == b.space && a.aspect.to_bits() == b.aspect.to_bits() && a.shown == b.shown && a.key == b.key && a.keep == b.keep && a.white == b.white && a.full == b.full && a.above == b.above && a.picture == b.picture
}
fn luts(g: &Grade, store: &LutStore) -> Vec<(String, Option<Tex>)> {
    g.nodes.iter().filter(|n| !n.lut.is_empty()).map(|n| (n.lut.clone(), store.texture(&n.lut).ok())).collect()
}
fn same_luts(a: &[(String, Option<Tex>)], b: &[(String, Option<Tex>)]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| match (&x.1, &y.1) {
            (Some(x), Some(y)) => x.ptr_eq(y),
            (None, None) => true,
            _ => false,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_color::find_space;
    use pn_model::*;

    fn grade(n: usize) -> Grade {
        let s = schemas::node();
        let mut g = Grade::default();
        for k in 0..n {
            let mut x = Node { id: k as Id + 1, inputs: vec![k as Id], ..Default::default() };
            x.params.set_f(s, "exposure", 0.1 * k as f32 + 0.2).unwrap();
            x.params.set_f(s, "saturation", 1.2).unwrap();
            x.curves.hue_sat = vec![[0.1, 0.6], [0.5, 0.45], [0.8, 0.55]];
            x.windows.push(Window { id: 100 + k as Id, ..Default::default() });
            g.nodes.push(x);
        }
        g.output = n as Id;
        g
    }
    fn env() -> Env {
        Env { space: find_space("rec709").unwrap().space, aspect: 16.0 / 9.0, shown: crate::Rendering::default(), key: None, keep: None, white: crate::grade::SCENE_WHITE, full: crate::grade::SCENE_WHITE, above: false, picture: None }
    }
    fn equal(a: &Compiled, b: &Compiled) -> bool {
        bytemuck::cast_slice::<_, u8>(&a.nodes) == bytemuck::cast_slice::<_, u8>(&b.nodes)
            && bytemuck::cast_slice::<_, u8>(&a.wins) == bytemuck::cast_slice::<_, u8>(&b.wins)
            && (&a.pts, &a.curves, &a.ops, a.sig) == (&b.pts, &b.curves, &b.ops, b.sig)
            && a.luts.len() == b.luts.len()
            && a.luts.iter().zip(&b.luts).all(|(x, y)| x.ptr_eq(y))
            && (a.alpha, a.graph.is_some(), &a.warnings) == (b.alpha, b.graph.is_some(), &b.warnings)
    }
    /// After every change the cache answers what a fresh compilation answers.
    #[test]
    fn answers_like_a_fresh_compilation() {
        let (c, store) = (GradeCache::default(), LutStore::global());
        let s = schemas::node();
        let check = |g: &Arc<Grade>, t: Time, e: &Env, what: &str| {
            for _ in 0..2 {
                assert!(equal(&c.compile(g, t, e, store), &grade::compile_env(g, t, e, store)), "{what}");
            }
        };
        let e = env();
        let mut g = Arc::new(grade(4));
        check(&g, Time::ZERO, &e, "first");
        check(&g, Time::SECOND, &e, "another time of a still grade");
        assert_eq!(c.m.lock().1.len(), 1, "a still grade is kept once");
        // an edit, with nobody else holding the grade: it must not change what is kept in place
        Arc::make_mut(&mut g).nodes[1].params.set_f(s, "saturation", 0.3).unwrap();
        check(&g, Time::ZERO, &e, "edited parameter");
        Arc::make_mut(&mut g).nodes[2].curves.y = vec![[0.0, 0.1], [1.0, 0.9]];
        check(&g, Time::ZERO, &e, "edited curve");
        Arc::make_mut(&mut g).nodes[0].enabled = false;
        check(&g, Time::ZERO, &e, "disabled node");
        for (what, e) in [
            ("space", Env { space: find_space("slog3-sgamut3cine").unwrap().space, ..e }),
            ("aspect", Env { aspect: 1.0, ..e }),
            ("peak", Env { shown: crate::Rendering { peak: 400.0, ..e.shown }, ..e }),
            ("contrast", Env { shown: crate::Rendering { contrast: 1.2, ..e.shown }, ..e }),
            ("key", Env { key: Some(3), ..e }),
            ("above white", Env { above: true, ..e }),
            ("full", Env { full: 3.0, ..e }),
            ("picture", Env { picture: Some([1., 0., 0.1, 0., 1., 0., 0., 0., 1.]), ..e }),
            ("rendering", Env { shown: crate::Rendering { drt: pn_color::Drt::Filmic, ..e.shown }, ..e }),
        ] {
            check(&g, Time::ZERO, &e, what);
        }
        Arc::make_mut(&mut g).nodes[3].lut = "builtin:teal_orange".into();
        check(&g, Time::ZERO, &e, "LUT");
        Arc::make_mut(&mut g).nodes[3].lut = "/nowhere/no.cube".into();
        check(&g, Time::ZERO, &e, "missing LUT");
        // animated: every time is another result, in parameters and in windows
        let w = schemas::window();
        let mut a = grade(2);
        a.nodes[0].params.add_key(s, "exposure", Keyframe::new(Time::ZERO, 0.0)).unwrap();
        a.nodes[0].params.add_key(s, "exposure", Keyframe::new(Time::SECOND, 2.0)).unwrap();
        let a = Arc::new(a);
        for k in 0..5 {
            check(&a, Time::SECOND * k / 4, &e, "animated parameter");
        }
        let mut b = grade(2);
        b.nodes[1].windows[0].params.add_key(w, "rotation", Keyframe::new(Time::ZERO, 0.0)).unwrap();
        b.nodes[1].windows[0].params.add_key(w, "rotation", Keyframe::new(Time::SECOND, 90.0)).unwrap();
        let b = Arc::new(b);
        for k in 0..5 {
            check(&b, Time::SECOND * k / 4, &e, "animated window");
        }
        for k in 0..200 {
            check(&Arc::new(grade(1 + k % 3)), Time::ZERO, &e, "many grades");
        }
        assert!(c.m.lock().1.len() <= MAX);
    }
    #[test]
    fn a_lut_file_that_changes_is_read_again() {
        let dir = std::env::temp_dir().join(format!("pounce-grade-cache-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.cube");
        let write = |k: f32| std::fs::write(&file, format!("LUT_3D_SIZE 2\n{}", (0..8).map(|i| format!("{} {} {}\n", (i & 1) as f32 * k, (i >> 1 & 1) as f32 * k, (i >> 2) as f32 * k)).collect::<String>())).unwrap();
        write(1.0);
        let mut g = grade(1);
        g.nodes[0].lut = file.to_string_lossy().into_owned();
        let (g, e, c) = (Arc::new(g), env(), GradeCache::default());
        let first = c.compile(&g, Time::ZERO, &e, LutStore::global());
        std::thread::sleep(std::time::Duration::from_millis(1100));
        write(0.5);
        let second = c.compile(&g, Time::ZERO, &e, LutStore::global());
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!first.luts[0].ptr_eq(&second.luts[0]), "the new file is another texture");
    }
}
