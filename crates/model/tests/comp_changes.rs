//! What a clip shows can be another thing although the clip is the same object: `timeline_changes` says so (compositions, media, nested timelines,
//! groups, links), checked against a brute force that follows every reference.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::expr::Who;
use pn_model::*;
use std::collections::BTreeSet;
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
struct World {
    p: Project,
    /// Main timeline, a timeline that is nested in it.
    s: Id,
    inner: Id,
    media: Vec<Id>,
    /// Clips of the main timeline on V1.
    clips: Vec<Id>,
    /// Compositions: of clips[0], effect of clips[1], loads the inner timeline (clips[2]).
    comps: Vec<Id>,
    compound: Id,
    group: Id,
}
fn world() -> World {
    let mut p = Project::default();
    let media: Vec<Id> = (0..3).map(|_| footage(&mut p, R, 500, 1)).collect();
    let s = new_sequence(&mut p, "main", R, 1920, 1080, 3, 1).unwrap();
    let inner = new_sequence(&mut p, "inner", R, 1920, 1080, 1, 1).unwrap();
    p.active_sequence = s;
    let put = |p: &mut Project, s: Id, m: Id| {
        let spec = SourceSpec { media: m, want_audio: false, src_in: Some(Time::ZERO), src_out: Some(Time::SECOND * 2), ..Default::default() };
        place(p, s, &spec, PlaceMode::Append, Time::ZERO, None, None, None).unwrap().video[0]
    };
    let mut clips: Vec<Id> = (0..5).map(|i| put(&mut p, s, media[i % 2])).collect();
    put(&mut p, inner, media[2]);
    let (_, a) = comp_of_clips(&mut p, s, &clips[..1], "A").unwrap();
    let b = new_comp(&mut p, "B");
    let fx = p.new_id();
    p.clip_mut(s, clips[1]).unwrap().fx.push(Effect { comp: b, ..Effect::new(fx, "comp") });
    let (_, c) = comp_of_clips(&mut p, s, &clips[2..3], "C").unwrap();
    let t = add_comp_node(&mut p, c, &NewNode { kind: "timeline".into(), sequence: inner, ..Default::default() }).unwrap();
    connect_comp_nodes(&mut p, c, t, 0, 0).unwrap();
    let spec = SourceSpec { kind: ClipKind::Compound, sequence: inner, want_audio: false, ..Default::default() };
    let compound = place(&mut p, s, &spec, PlaceMode::Append, Time::ZERO, None, None, None).unwrap().video[0];
    clips.push(compound);
    let group = p.new_id();
    p.groups.push(GradeGroup { id: group, name: "G".into(), ..Default::default() });
    p.clip_mut(s, clips[3]).unwrap().group = group;
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    World { p, s, inner, media, clips, comps: vec![a, b, c], compound, group }
}
fn link(p: &mut Project, s: Id, clip: Id, text: &str) {
    p.clip_mut(s, clip).unwrap().video.set_link(schemas::clip_video(), "opacity", text).unwrap()
}
/// What is said about a change, and that no clip of the timeline was touched by it.
fn after(w: &World, f: impl FnOnce(&mut Project)) -> Vec<Id> {
    let mut q = w.p.clone();
    f(&mut q);
    assert_eq!(validate::validate(&q), Vec::<String>::new());
    let c = q.timeline_changes(&w.p, w.s);
    assert!(c.clips.is_empty() && !c.all, "{:?}", c.clips);
    // and back (undo is a change like any other)
    let mut back = w.p.timeline_changes(&q, w.s).shown;
    let mut there = c.shown.clone();
    (back.sort_unstable(), there.sort_unstable());
    assert_eq!(back, there, "undo");
    c.shown
}
fn bump(p: &mut Project, comp: Id) {
    mutate_comp(p, comp, |_, g| {
        g.name.push('x');
        Ok(())
    })
    .unwrap()
}

#[test]
fn an_edited_composition_is_another_picture_of_its_clips() {
    let w = world();
    let [a, b, c] = w.comps[..] else { panic!() };
    assert_eq!(after(&w, |_| ()), Vec::<Id>::new());
    assert_eq!(after(&w, |p| bump(p, a)), vec![w.clips[0]], "the composition of a clip");
    assert_eq!(after(&w, |p| bump(p, b)), vec![w.clips[1]], "that of an effect");
    // a parameter of a node, deep in a group of it
    let mut w2 = world();
    let n = w2.p.comp(a).unwrap().nodes[0].id;
    let g = group_comp_nodes(&mut w2.p, a, &[n], "in").unwrap();
    assert!(g != 0);
    let seen = after(&w2, |p| mutate_comp(p, a, |_, x| x.find_mut(n).unwrap().params.set_f(comp_kinds::kind("media").unwrap().schema, "start", 1.0)).unwrap());
    assert_eq!(seen, vec![w2.clips[0]]);
    // through a timeline that is loaded, and through a compound clip
    let inner_clip = w.p.seq(w.inner).unwrap().video[0].clips[0].id;
    let seen = after(&w, |p| p.clip_mut(w.inner, inner_clip).unwrap().video.set_f(schemas::clip_video(), "opacity", 10.0).unwrap());
    assert_eq!(seen, vec![w.clips[2], w.compound]);
    let (media, gone) = (w.media[2], c);
    assert_eq!(after(&w, |p| p.media_mut(media).unwrap().path = "/elsewhere.mov".into()), vec![w.clips[2], w.compound], "the media of it, relinked");
    assert!(after(&w, |p| bump(p, gone)).contains(&w.clips[2]));
    // what the loader of a composition shows
    let m0 = w.media[0];
    assert_eq!(after(&w, |p| p.media_mut(m0).unwrap().exposure = 0.5), vec![w.clips[0], w.clips[2], w.clips[4]]);
    // grades of groups
    let g = w.group;
    assert_eq!(after(&w, |p| p.groups.iter_mut().find(|x| x.id == g).unwrap().pre = Some(Arc::new(Grade::default()))), vec![w.clips[3]]);
    // nothing of it: another name, a marker of the project, a still
    assert_eq!(after(&w, |p| p.name = "other".into()), Vec::<Id>::new());
    // the look of everything
    let mut q = w.p.clone();
    q.color.working = "acescct".into();
    assert!(q.timeline_changes(&w.p, w.s).all);
    // other timelines have nothing to do with it
    assert_eq!(w.p.timeline_changes(&world().p, 999), TimelineChanges::default());
}
#[test]
fn links_carry_changes_on() {
    let mut w = world();
    let (s, c) = (w.s, w.clips.clone());
    let comp = w.comps[1];
    // 4 follows 3, 3 follows a node of composition A, which follows 1; 1 has B as an effect
    let node = w.p.comp(w.comps[0]).unwrap().nodes[0].id;
    link(&mut w.p, s, c[4], &format!("@clip:{}.opacity", c[3]));
    link(&mut w.p, s, c[3], &format!("@comp:{}/{node}.start * 2", w.comps[0]));
    assert_eq!(validate::validate(&w.p), Vec::<String>::new());
    let a = w.comps[0];
    assert_eq!(after(&w, |p| bump(p, a)), vec![c[0], c[3], c[4]], "along the chain");
    // a clip that changes itself: who is linked to it shows something else
    let mut q = w.p.clone();
    q.clip_mut(s, c[3]).unwrap().label = LabelColor::Pink;
    let t = q.timeline_changes(&w.p, s);
    assert_eq!((t.clips.changed.clone(), t.shown.clone()), (vec![c[3]], vec![c[4]]));
    // an effect that a composition of another clip reads
    let fx = w.p.seq(s).unwrap().clip(c[1]).unwrap().fx[0].id;
    let blur = w.p.new_id();
    w.p.clip_mut(s, c[1]).unwrap().fx.push(Effect::new(blur, "gaussian_blur"));
    mutate_comp(&mut w.p, w.comps[0], |_, g| g.nodes[0].params.set_link(comp_kinds::kind("media").unwrap().schema, "start", &format!("@fx:{blur}.radius"))).unwrap();
    assert_eq!(validate::validate(&w.p), Vec::<String>::new());
    let mut q = w.p.clone();
    q.clip_mut(s, c[1]).unwrap().fx.iter_mut().find(|f| f.id == blur).unwrap().enabled = false;
    let t = q.timeline_changes(&w.p, s);
    // the clip of the composition, the one that reads a number of it, and who reads that
    assert_eq!((t.clips.changed.clone(), t.shown.clone()), (vec![c[1]], vec![c[0], c[3], c[4]]));
    let mut q = w.p.clone();
    q.clip_mut(s, c[1]).unwrap().fx.retain(|f| f.id != blur);
    assert!(q.timeline_changes(&w.p, s).shown.contains(&c[0]), "the effect is gone");
    assert!(fx != 0 && comp != 0);
    // what a clip reaches, named
    let q = w.p.seq(s).unwrap();
    let reach = |i: usize| w.p.reach(s, q.clip(c[i]).unwrap());
    assert!(reach(0).contains(&Reach::Clip(c[1])), "the clip of an effect that its composition reads: {:?}", reach(0));
    assert!(reach(4).contains(&Reach::Clip(c[3])) && reach(4).contains(&Reach::Comp(a)) && reach(4).contains(&Reach::Clip(c[1])), "{:?}", reach(4));
    assert_eq!(reach(1), [Reach::Media(w.media[1]), Reach::Comp(w.comps[1])].into());
    let mut p = w.p.clone();
    link(&mut p, s, c[2], &format!("@fx:{blur}.radius"));
    assert!(p.reach(s, p.seq(s).unwrap().clip(c[2]).unwrap()).contains(&Reach::Clip(c[1])), "the clip of an effect it reads itself");
    // by a detour to itself: no clip reaches itself, and one of another timeline is that timeline
    let mut p = w.p.clone();
    p.clip_mut(s, c[3]).unwrap().video.set_link(schemas::clip_video(), "rotation", &format!("@clip:{}.rotation", c[4])).unwrap();
    let inner = p.seq(w.inner).unwrap().video[0].clips[0].id;
    let two = place(&mut p, w.inner, &SourceSpec { media: w.media[0], want_audio: false, ..Default::default() }, PlaceMode::Append, Time::ZERO, None, None, None).unwrap().video[0];
    link(&mut p, w.inner, two, &format!("@clip:{inner}.opacity"));
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let of = |i: Id| p.reach(s, p.seq(s).unwrap().clip(i).unwrap());
    assert!(of(c[3]).contains(&Reach::Clip(c[4])) && !of(c[3]).contains(&Reach::Clip(c[3])));
    assert_eq!(of(w.compound), [Reach::Timeline(w.inner), Reach::Media(w.media[0]), Reach::Media(w.media[2])].into());
}
#[test]
fn project_changes_name_every_object() {
    let w = world();
    let p = &w.p;
    assert!(p.changes_since(p).is_empty() && p.clone().changes_since(p).is_empty());
    let ch = |f: &dyn Fn(&mut Project)| {
        let mut q = p.clone();
        f(&mut q);
        q.changes_since(p)
    };
    let one = |o: &ObjectChanges| (o.changed.len(), o.added.len(), o.removed.len());
    assert_eq!(ch(&|q| bump(q, w.comps[0])), ProjectChanges { comps: ObjectChanges { changed: vec![w.comps[0]], ..Default::default() }, ..Default::default() });
    assert_eq!(
        one(&ch(&|q| {
            new_comp(q, "n");
        })
        .comps),
        (0, 1, 0)
    );
    assert_eq!(one(&ch(&|q| _ = q.comps.remove(&w.comps[2])).comps), (0, 0, 1));
    assert_eq!(one(&ch(&|q| q.media_mut(w.media[0]).unwrap().name = "x".into()).media), (1, 0, 0));
    assert_eq!(one(&ch(&|q| q.seq_mut(w.inner).unwrap().name = "x".into()).timelines), (1, 0, 0));
    assert_eq!(one(&ch(&|q| q.groups[0].name = "x".into()).groups), (1, 0, 0));
    assert_eq!(one(&ch(&|q| q.groups.clear()).groups), (0, 0, 1));
    assert_eq!(one(&ch(&|q| q.bins.push(Bin { id: 7777, ..Default::default() })).bins), (0, 1, 0));
    assert_eq!(one(&ch(&|q| q.stills.push(Still { id: 7778, ..Default::default() })).stills), (0, 1, 0));
    assert_eq!(one(&ch(&|q| q.queue.push(RenderJob { id: 7779, ..Default::default() })).jobs), (0, 1, 0));
    assert!(ch(&|q| q.color.working = "acescct".into()).look && ch(&|q| q.lut_dirs.push("x".into())).look);
    assert!(ch(&|q| q.name = "x".into()).other && ch(&|q| q.active_sequence = w.inner).other && ch(&|q| q.ui = serde_json::json!({"a": 1})).other);
    // the same content in another object is no change
    let mut q = p.clone();
    let c = Arc::new(Comp::clone(q.comp(w.comps[0]).unwrap()));
    q.comps.insert(w.comps[0], c);
    assert!(q.changes_since(p).is_empty());
}

// ------------------------------------------------------------------ brute force
fn json<T: serde::Serialize>(k: &str, x: Option<&T>) -> String {
    format!("{k}{}", x.map_or("gone".into(), |x| serde_json::to_string(x).unwrap()))
}
fn whos(p: &Project, c: &Clip) -> Vec<Who> {
    let mut sets = vec![c.video.clone(), c.gen_params.clone()];
    sets.extend(c.fx.iter().map(|f| f.params.clone()));
    sets.extend(c.grade.iter().flat_map(|g| g.nodes.iter().map(|n| n.params.clone())));
    for g in used(c).iter().filter_map(|i| p.comp(*i)) {
        sets.extend(g.all_nodes().iter().map(|n| n.params.clone()))
    }
    sets.iter().flat_map(|s| s.links()).flat_map(|l| l.1.refs().iter().map(|r| r.who)).collect()
}
fn used(c: &Clip) -> Vec<Id> {
    let own = if c.kind == ClipKind::Comp { vec![c.comp] } else { vec![] };
    own.into_iter().chain(c.fx.iter().map(|f| f.comp)).filter(|i| *i != 0).collect()
}
/// Everything that what a clip shows can depend on, beside itself.
fn meaning(p: &Project, seq: Id, clip: &Clip) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut seen = BTreeSet::new();
    enum At {
        Clip(Id, ClipRef),
        Comp(Id),
        Seq(Id),
    }
    let mut todo = vec![At::Clip(seq, Arc::new(clip.clone()))];
    while let Some(x) = todo.pop() {
        match x {
            At::Clip(s, c) => {
                if !seen.insert(("clip", s, c.id)) {
                    continue;
                }
                if c.kind == ClipKind::Media {
                    out.insert(json("m", p.media.get(&c.media).map(|m| &**m)));
                }
                if c.group != 0 {
                    out.insert(json("g", p.groups.iter().find(|g| g.id == c.group)));
                }
                if c.is_nested() {
                    todo.push(At::Seq(c.sequence))
                }
                todo.extend(used(&c).into_iter().map(At::Comp));
                for w in whos(p, &c) {
                    let q = p.seq(s).unwrap();
                    let id = match w {
                        Who::Clip(x) | Who::Title(x) | Who::Generator(x) | Who::Node(x, _) => x,
                        Who::Fx(f) => q.video.iter().flat_map(|t| &t.clips).find(|c| c.fx.iter().any(|e| e.id == f)).map_or(0, |c| c.id),
                        Who::Comp(g, _) => {
                            todo.push(At::Comp(g));
                            continue;
                        }
                        _ => continue,
                    };
                    // in a nested timeline the timeline says it
                    if s == seq && id != clip.id {
                        out.insert(json("c", q.clip(id).map(|c| &**c)));
                        if let Some(c) = q.clip(id) {
                            todo.push(At::Clip(s, c.clone()))
                        }
                    }
                }
            }
            At::Comp(g) => {
                if !seen.insert(("comp", g, 0)) {
                    continue;
                }
                out.insert(json("k", p.comp(g).map(|c| &**c)));
                for n in p.comp(g).iter().flat_map(|c| c.all_nodes()) {
                    if n.media != 0 {
                        out.insert(json("m", p.media.get(&n.media).map(|m| &**m)));
                    }
                    if n.sequence != 0 {
                        todo.push(At::Seq(n.sequence))
                    }
                    // whose numbers it reads, as the clip of this timeline that uses it or reads it sees them
                    for r in n.params.links().flat_map(|l| l.1.refs()) {
                        let q = p.seq(seq).unwrap();
                        let id = match r.who {
                            Who::Comp(g, _) => {
                                todo.push(At::Comp(g));
                                continue;
                            }
                            Who::Clip(x) | Who::Title(x) | Who::Generator(x) | Who::Node(x, _) => x,
                            Who::Fx(f) => q.video.iter().flat_map(|t| &t.clips).find(|c| c.fx.iter().any(|e| e.id == f)).map_or(0, |c| c.id),
                            _ => continue,
                        };
                        if id != clip.id && id != 0 {
                            out.insert(json("c", q.clip(id).map(|c| &**c)));
                            todo.extend(q.clip(id).map(|c| At::Clip(seq, c.clone())))
                        }
                    }
                }
            }
            At::Seq(q) => {
                if !seen.insert(("seq", q, 0)) {
                    continue;
                }
                out.insert(json("s", p.seq(q).map(|s| &**s)));
                todo.extend(p.seq(q).iter().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).map(|c| At::Clip(q, c.clone())))
            }
        }
    }
    out
}
fn reached(p: &Project, seq: Id, clip: &Clip) -> BTreeSet<String> {
    let of = |r: &Reach| match *r {
        Reach::Media(i) => json("m", p.media.get(&i).map(|m| &**m)),
        Reach::Comp(i) => json("k", p.comp(i).map(|c| &**c)),
        Reach::Timeline(i) => json("s", p.seq(i).map(|s| &**s)),
        Reach::Group(i) => json("g", p.groups.iter().find(|g| g.id == i)),
        Reach::Clip(i) => json("c", p.seq(seq).unwrap().clip(i).map(|c| &**c)),
        Reach::Score(i) => json("n", p.scores.iter().find(|s| s.id == i)),
    };
    p.reach(seq, clip).iter().map(of).collect()
}
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % n.max(1)
    }
}
fn step(w: &World, p: &mut Project, r: &mut Rng) {
    let clip = w.clips[r.below(w.clips.len())];
    let comp = w.comps[r.below(w.comps.len())];
    let s = w.s;
    let before = p.clone();
    let v = r.below(100) as f32;
    match r.below(14) {
        0 => _ = p.clip_mut(s, clip).map(|c| c.video.set_f(schemas::clip_video(), "rotation", v)),
        1 => bump(p, comp),
        2 => p.media_mut(w.media[r.below(3)]).unwrap().exposure = v / 50.0,
        3 => p.groups[0].name.push('y'),
        4 => {
            let c = p.seq(w.inner).unwrap().video[0].clips[0].id;
            p.clip_mut(w.inner, c).unwrap().name.push('z')
        }
        5 => {
            let to = w.clips[r.below(w.clips.len())];
            _ = p.clip_mut(s, clip).map(|c| c.video.set_link(schemas::clip_video(), "opacity", &format!("@clip:{to}.rotation")));
        }
        6 => {
            let n = p.comp(comp).unwrap().nodes.first().map_or(0, |n| n.id);
            _ = p.clip_mut(s, clip).map(|c| c.video.set_link(schemas::clip_video(), "anchor", &format!("@comp:{comp}/{n}.start")));
        }
        7 => {
            let id = p.new_id();
            _ = p.clip_mut(s, clip).map(|c| c.fx.push(Effect { comp, ..Effect::new(id, "comp") }));
        }
        8 => {
            let m = w.media[r.below(3)];
            _ = add_comp_node(p, comp, &NewNode { kind: "media".into(), media: m, ..Default::default() })
        }
        9 => _ = p.clip_mut(s, clip).map(|c| c.fx.clear()),
        12 => {
            let to = w.clips[r.below(w.clips.len())];
            let fx = p.seq(s).unwrap().clip(to).and_then(|c| c.fx.first()).map(|f| f.id);
            let text = match fx.filter(|_| r.below(2) == 0) {
                // an effect without parameters of this name is a link that says nothing yet
                Some(_) => format!("@clip:{to}.rotation * 2"),
                None => format!("@clip:{to}.rotation"),
            };
            _ = mutate_comp(p, comp, |_, g| {
                let k = comp_kinds::kind("media").unwrap().schema;
                g.nodes.iter_mut().find(|n| n.kind == "media").map_or(Ok(()), |x| x.params.set_link(k, "start", &text))
            })
        }
        10 => {
            let other = w.comps[r.below(w.comps.len())];
            let n = p.comp(other).unwrap().nodes.first().map_or(0, |n| n.id);
            _ = mutate_comp(p, comp, |_, g| {
                let k = comp_kinds::kind("media").unwrap().schema;
                g.nodes.iter_mut().find(|n| n.kind == "media").map_or(Ok(()), |x| x.params.set_link(k, "speed", &format!("@comp:{other}/{n}.start")))
            })
        }
        _ => _ = p.clip_mut(s, clip).map(|c| c.video.unlink("opacity")),
    }
    if !validate::validate(p).is_empty() {
        *p = before
    }
}
#[test]
fn random_edits_against_brute_force() {
    let (mut told, mut kept) = (0, 0);
    for seed in 1..=6u64 {
        let w = world();
        let mut r = Rng(seed * 0x9e37_79b9);
        let mut states = vec![w.p.clone()];
        for _ in 0..220 {
            let mut p = states.last().unwrap().clone();
            step(&w, &mut p, &mut r);
            states.push(p);
            // the last one, and any earlier one
            for i in [states.len() - 2, r.below(states.len())] {
                let (new, old) = if r.below(2) == 0 { (states.last().unwrap(), &states[i]) } else { (&states[i], states.last().unwrap()) };
                let t = new.timeline_changes(old, w.s);
                assert!(!t.all);
                let own: BTreeSet<Id> = t.clips.changed.iter().chain(&t.clips.added).chain(&t.clips.removed).copied().collect();
                for c in new.seq(w.s).unwrap().tracks().flat_map(|t| &t.clips).filter(|c| !own.contains(&c.id)) {
                    let o = old.seq(w.s).unwrap().clip(c.id).unwrap();
                    let other = meaning(new, w.s, c) != meaning(old, w.s, o);
                    // the same by what it reaches
                    let of = |p: &Project, c: &Clip| reached(p, w.s, c);
                    assert_eq!(of(new, c) != of(old, o), other, "seed {seed}: reach of clip {}", c.id);
                    assert!(new.reaches_far(c) || of(new, c).iter().all(|x| x.starts_with(['m', 'g'])));
                    assert_eq!(t.shown.contains(&c.id), other, "seed {seed}, step {}: clip {}", states.len(), c.id);
                    (told, kept) = (told + other as usize, kept + !other as usize)
                }
            }
        }
    }
    eprintln!("{told} clips that show something else, {kept} that do not");
    assert!(told > 1500 && kept > 1500, "{told} {kept}");
}
