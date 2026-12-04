//! Particle nodes of a graph: which emitters a picture is of, what their particles go through, and what nodes are set to at any moment of it.
use super::super::cloud::{Look, PICTURES, View};
use super::super::particles::{Does, Emitter, Region, Set, Stream, System};
use super::*;

/// A node somewhere in the graph, and what it is set to when that stands still.
struct Known<'a> {
    node: &'a CompNode,
    still: Option<ParamSet>,
}
struct Nodes<'b, 'a, 'p> {
    build: &'b Build<'a, 'p>,
    list: Vec<Known<'a>>,
    frame: [f64; 2],
    does: Vec<Option<Does>>,
    emits: Vec<Option<Emitter>>,
}
impl Nodes<'_, '_, '_> {
    fn with<R>(&self, i: usize, t: f64, f: impl FnOnce(&P) -> R) -> Option<R> {
        let k = &self.list[i];
        let s = k.node.schema()?;
        let at = Time::from_secs(t);
        let moved;
        let set = match &k.still {
            Some(p) => p,
            None => {
                moved = self.build.params(k.node, at).into_owned();
                &moved
            }
        };
        Some(f(&P::new(s, set, at)))
    }
    /// A place of the frame as px of a 1080-line frame from its middle.
    fn place(&self, c: [f32; 4], depth: f32) -> [f64; 3] {
        [(c[0] as f64 - 0.5) * self.frame[0], (c[1] as f64 - 0.5) * self.frame[1], depth as f64]
    }
}
fn share(p: &P, id: &str) -> f64 {
    p.f(id) as f64 / 100.0
}
impl Set for Nodes<'_, '_, '_> {
    fn emitter(&mut self, i: usize, t: f64) -> Emitter {
        if let Some(e) = &self.emits[i] {
            return e.clone();
        }
        let image = self.list[i].node.kind == "particle.image";
        let e = self.with(i, t, |p| {
            let (region, at, size) = if image {
                (Region::Rect, [0.0, 0.0, p.f("depth") as f64], [0.0; 3])
            } else {
                let r = [Region::Point, Region::Line, Region::Rect, Region::Ellipse, Region::Box, Region::Sphere][p.i("region").clamp(0, 5) as usize];
                let a = p.v("area");
                (r, self.place(p.v("center"), p.f("depth")), [a[0] as f64, a[1] as f64, a[2] as f64])
            };
            Emitter {
                region,
                at,
                size,
                rate: p.f("rate") as f64,
                burst: p.f("burst") as f64,
                from: (p.f("from") - p.f("before")) as f64,
                long: if p.f("long") > 0.0 { (p.f("long") + p.f("before")) as f64 } else { 0.0 },
                life: p.f("life") as f64,
                life_var: share(p, "life_var"),
                angle: p.f("angle") as f64,
                pitch: p.f("pitch") as f64,
                spread: p.f("spread") as f64,
                speed: p.f("speed") as f64,
                speed_var: share(p, "speed_var"),
                size_px: p.f("size") as f64,
                size_var: share(p, "size_var"),
                turn: p.f("turn") as f64,
                turn_var: share(p, "turn_var"),
                spin: p.f("spin") as f64,
                spin_var: share(p, "spin_var"),
                seed: p.i("seed").max(0) as u32,
                image,
                frame: self.frame,
            }
        });
        // (a kind that is not known emits nothing)
        let e = e.unwrap_or(Emitter { region: Region::Point, at: [0.0; 3], size: [0.0; 3], rate: 0.0, burst: 0.0, from: 0.0, long: 0.0, life: 1.0, life_var: 0.0, angle: 0.0, pitch: 0.0, spread: 0.0, speed: 0.0, speed_var: 0.0, size_px: 0.0, size_var: 0.0, turn: 0.0, turn_var: 0.0, spin: 0.0, spin_var: 0.0, seed: 0, image: false, frame: self.frame });
        if self.list[i].still.is_some() {
            self.emits[i] = Some(e.clone())
        }
        e
    }
    fn does(&mut self, i: usize, t: f64) -> Does {
        if let Some(d) = &self.does[i] {
            return d.clone();
        }
        let kind = self.list[i].node.kind.clone();
        let d = self.with(i, t, |p| match kind.as_str() {
            "particle.gravity" => {
                let (a, q, k) = ((p.f("angle") as f64).to_radians(), (p.f("pitch") as f64).to_radians(), p.f("strength") as f64);
                Does::Gravity([a.cos() * q.cos() * k, a.sin() * q.cos() * k, q.sin() * k])
            }
            "particle.attract" => Does::Attract { at: self.place(p.v("center"), p.f("depth")), strength: p.f("strength") as f64, falloff: p.f("falloff") as f64, radius: p.f("radius") as f64 },
            "particle.vortex" => Does::Vortex { at: self.place(p.v("center"), p.f("depth")), strength: p.f("strength") as f64, radius: p.f("radius") as f64 },
            "particle.turbulence" => Does::Turbulence { strength: p.f("strength") as f64, scale: p.f("scale") as f64, speed: p.f("speed") as f64, seed: p.i("seed").max(0) as u32 },
            "particle.drag" => Does::Drag(p.f("amount") as f64),
            "particle.bounce" => {
                let a = p.v("area");
                Does::Bounce { shape: p.i("shape"), at: self.place(p.v("center"), p.f("depth")), size: [a[0] as f64, a[1] as f64, a[2] as f64], outside: p.on("outside"), elastic: share(p, "elastic"), friction: share(p, "friction") }
            }
            "particle.flock" => Does::Flock { range: p.f("range") as f64, separation: p.f("separation") as f64, alignment: p.f("alignment") as f64, cohesion: p.f("cohesion") as f64, limit: p.f("limit") as f64 },
            "particle.spawn" => Does::Spawn {
                every: if p.i("when") == 1 { p.f("every") as f64 } else { 0.0 },
                count: p.i("count").max(0) as u32,
                speed: p.f("speed") as f64,
                spread: p.f("spread") as f64,
                life: p.f("life") as f64,
                size: share(p, "size"),
                inherit: share(p, "inherit"),
                seed: p.i("seed").max(0) as u32,
            },
            _ => Does::Nothing,
        });
        let d = d.unwrap_or(Does::Nothing);
        if self.list[i].still.is_some() {
            self.does[i] = Some(d.clone())
        }
        d
    }
}
impl<'a> Build<'a, '_> {
    /// Emitters that flow into a node, with what their particles go through; nodes by their place in `seen`.
    fn streams(&mut self, scope: usize, id: Id, after: &[usize], seen: &mut Vec<(usize, &'a CompNode)>, out: &mut Vec<Stream>, deep: usize) {
        // (as many as anybody draws; what goes round is refused elsewhere)
        let Some(n) = self.scopes[scope].graph.node(id).filter(|_| deep < 64 && out.len() < 32) else { return };
        if n.kind == "input" {
            if let Some((p, g)) = self.scopes[scope].parent {
                self.streams(p, g.input(n.stream as usize), after, seen, out, deep + 1)
            }
            return;
        }
        if n.kind == "group" {
            if let Some(s) = self.enter(scope, n) {
                let o = self.scopes[s].graph.output;
                self.streams(s, o, after, seen, out, deep + 1)
            }
            return;
        }
        let mut place = |n: &'a CompNode| match seen.iter().position(|x| x.0 == scope && std::ptr::eq(x.1, n)) {
            Some(i) => i,
            None => {
                seen.push((scope, n));
                seen.len() - 1
            }
        };
        match n.kind.as_str() {
            "particle.emitter" | "particle.image" if n.enabled => {
                let e = place(n);
                out.push(Stream { emitter: e, through: after.iter().rev().copied().collect() })
            }
            "particle.emitter" | "particle.image" => {}
            "particle.merge" => {
                for i in n.inputs.clone() {
                    self.streams(scope, i, after, seen, out, deep + 1)
                }
            }
            k if k.starts_with("particle.") && k != "particle.render" => {
                let mut v = after.to_vec();
                if n.enabled {
                    v.push(place(n))
                }
                self.streams(scope, n.input(0), &v, seen, out, deep + 1)
            }
            _ => {}
        }
    }
    /// `particle.render`.
    pub(super) fn particles(&mut self, k: &Key, n: &'a CompNode, p: &P, t: Time, mask: Option<Vid>) -> Vid {
        let below = self.image(k, n, 2);
        let (mut seen, mut streams) = (vec![], vec![]);
        self.streams(k.0, n.input(0), &[], &mut seen, &mut streams, 0);
        if streams.is_empty() {
            return below;
        }
        let flat = p.i("space") == 0;
        // what stands still is looked at once; what its own keyframes move is named by these; what others move has no name
        let (mut list, mut name, mut named) = (vec![], Vec::<u8>::new(), true);
        for (_, x) in &seen {
            let (now, own) = match self.params(x, t) {
                Cow::Borrowed(p) => (p.clone(), true),
                Cow::Owned(p) => (p, false),
            };
            let still = match own {
                true => !now.any_animated(),
                false => now == *self.params(x, Time::ZERO) && now == *self.params(x, Time(t.0 / 2)) && !now.any_animated(),
            };
            named &= own || still;
            name.extend(x.kind.as_bytes());
            name.extend(serde_json::to_vec(&now).unwrap_or_default());
            list.push(Known { node: x, still: still.then_some(now) })
        }
        for s in &streams {
            name.extend((s.emitter as u64).to_le_bytes());
            s.through.iter().for_each(|i| name.extend((*i as u64).to_le_bytes()));
            name.push(255)
        }
        let frame = [self.w / self.px, self.h / self.px];
        frame.iter().for_each(|v| name.extend(v.to_bits().to_le_bytes()));
        name.push(flat as u8);
        let key = named.then(|| hash64(&name, 0x636c_6f75));
        let secs = t.secs();
        let (state, looks, sources) = {
            let count = list.len();
            let mut nodes = Nodes { build: self, list, frame, does: vec![None; count], emits: vec![None; count] };
            let from = streams.iter().map(|s| nodes.emitter(s.emitter, secs).from).fold(f64::INFINITY, f64::min);
            let sys = System { streams: streams.clone(), from: if from.is_finite() { from } else { 0.0 }, most: super::super::particles::bound() };
            let state = sys.at(secs, key, &mut nodes, flat);
            let mut sources: Vec<Id> = vec![];
            let mut looks = vec![];
            for s in &streams {
                let node = nodes.list[s.emitter].node;
                let picture = if node.kind == "particle.image" {
                    let i = sources.iter().position(|x| *x == node.id).unwrap_or_else(|| {
                        sources.push(node.id);
                        sources.len() - 1
                    });
                    if i < PICTURES { i + 1 } else { 0 }
                } else {
                    0
                };
                let l = nodes.with(s.emitter, secs, |p| Look {
                    from: self.swatch(p.v("color")),
                    to: self.swatch(p.v("color_end")),
                    size_end: share(p, "size_end"),
                    fade_in: share(p, "fade_in"),
                    fade_out: share(p, "fade_out"),
                    picture,
                });
                looks.push(l.unwrap_or(Look { from: [0.0; 4], to: [0.0; 4], size_end: 1.0, fade_in: 0.0, fade_out: 0.0, picture: 0 }))
            }
            (state, looks, sources)
        };
        if state.full {
            self.warnings.push(format!("{}: more than {} particles at once; the rest is left out", n.title(), super::super::particles::MOST))
        }
        if state.tired {
            self.warnings.push(format!("{}: its particles are worked out no farther than {:.1} s, there they stand: fewer of them, or a shorter reach of the flock", n.title(), state.at as f64 * super::super::particles::STEP))
        }
        // pictures of image emitters, by their nodes
        let mut ins = vec![];
        let picture = (p.i("style") == 4 && n.input(1) != 0).then(|| self.image(k, n, 1));
        ins.extend(picture);
        for id in sources.iter().take(PICTURES) {
            let at = seen.iter().find(|x| x.1.id == *id).copied();
            let v = at.and_then(|(s, x)| self.memo.get(&(s, x.input(0), t)).copied());
            ins.push(v.unwrap_or_else(|| self.empty()))
        }
        let move_ = p.v("move");
        let view = View {
            frame,
            px: self.px,
            deep: !flat,
            fov: p.f("fov").clamp(1.0, 150.0) as f64,
            position: [move_[0] as f64, move_[1] as f64, p.f("closer") as f64],
            yaw: p.f("yaw") as f64,
            tilt: p.f("tilt") as f64,
            scale: share(p, "scale"),
            opacity: share(p, "opacity"),
            streak: p.f("streak") as f64,
            orient: p.on("orient"),
            // (the picture of a particle that is not there: a soft dot)
            style: match p.i("style") {
                4 if picture.is_none() => 0,
                s => s,
            },
            add: p.i("blend") == 1,
        };
        let c = view.cloud(&state.list, &looks, picture.is_some());
        let rod = c.area;
        let v = if c.list.is_empty() { self.empty() } else { self.ir.push(Op::Particles(Arc::new(c)), &ins, &[], false, rod) };
        if view.add {
            // light that hides nothing
            let r = self.merge(below, v, 6, 0, 1, [1.0, 1.0, 0.0, 1.0]);
            return self.limited(below, r, mask);
        }
        self.over(below, v, mask)
    }
}
