//! Deterministic random editing. After every operation: the project is sound, a failure changed nothing, undo and redo restore exactly,
//! locked tracks did not move, surviving clips show the same source at the same content position, and no clip leaves its media.
//! POUNCE_FUZZ_OPS = operations per rate (default 34 000 in release: 204 000 in all; 400 in debug), POUNCE_FUZZ_SEED = other worlds;
//! a failure names the POUNCE_FUZZ_REPLAY value that repeats it. The worlds of `sound_between_frames_*` also have sound that lies between two
//! frames, as imports and multicams have it.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::validate::{validate, validate_edit};
use pn_model::*;
use std::sync::Arc;

struct Rng(u64);
/// A speed without an exact ratio: cutting moves source positions by a flick (1.4 ns), which may lie on a frame boundary.
fn vague(speed: f64) -> bool { pn_base::small_ratio(speed).is_none() }

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize { (self.next() >> 33) as usize % n.max(1) }
    fn range(&mut self, a: i64, b: i64) -> i64 { a + (self.next() >> 33) as i64 % (b - a).max(1) }
    fn chance(&mut self, percent: usize) -> bool { self.below(100) < percent }
    fn pick<T: Copy>(&mut self, v: &[T]) -> T { v[self.below(v.len())] }
}
const SPEEDS: [f64; 14] = [0.5, 2.0, 1.0, 3.0, 1.0 / 3.0, 0.25, 1.5, 0.1, 10.0, 0.33, 1.001, 1000.0 / 1001.0, 0.7, 1.0];

struct World { doc: Document, s: Id, r: FrameRate, g: Rng, media: Vec<Id>, inner: Id, cam: Id, tame: bool, between: bool, seed: u64, ripple: Option<Own>, named: Vec<Id>, done: std::collections::BTreeMap<&'static str, (usize, usize)> }
/// How much of the content mapping an operation must leave alone.
#[derive(PartialEq)]
enum Content { Kept, Retimed }

/// What a ripple edit was asked to change: clips (with their partners), tracks, and the clips it returned.
#[derive(Default)]
struct Own { clips: Vec<Id>, tracks: Vec<Id>, placed: Vec<Id> }

impl World {
    /// `tame`: linked operations only, nothing locked, so that linked picture and sound must stay in sync.
    fn new(r: FrameRate, seed: u64, tame: bool, between: bool) -> World {
        let mut p = Project::default();
        let odd = FrameRate::new(29733, 1000);
        let mut media: Vec<Id> = [(r, 2000, 1), (r, 300, 2), (FrameRate::new(24, 1), 900, 1), (FrameRate::new(30000, 1001), 700, 0), (FrameRate::new(60, 1), 1500, 1), (odd, 800, 1), (r, 1, 1), (r, 7, 0)].into_iter().map(|(r, n, a)| footage(&mut p, r, n, a)).collect();
        media.extend([song(&mut p, 41.7), still(&mut p)]);
        let inner = new_sequence(&mut p, "inner", r, 1920, 1080, 1, 1).unwrap();
        place(&mut p, inner, &common::media(media[0]), PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
        let cam = make_multicam(&mut p, &media[0..3], &[Time::ZERO, Time(123_456_789), Time::SECOND], "cam", r).unwrap();
        let s = new_sequence(&mut p, "main", r, 1920, 1080, 3, 3).unwrap();
        p.active_sequence = s;
        World { doc: Document::new(p), s, r, g: Rng(seed | 1), media, inner, cam, tame, between, seed, ripple: None, named: vec![], done: Default::default() }
    }
    fn time(&mut self, p: &Project) -> Time {
        let s = &p.sequences[&self.s];
        let end = s.rate.to_frame(s.duration()) + 60;
        let t = match self.g.below(5) {
            0 => return edit_points(s).get(self.g.below(40)).copied().unwrap_or_default(),
            _ => self.r.from_frame(self.g.range(0, end)),
        };
        if self.g.chance(10) { t + Time(self.g.range(-3_000_000, 3_000_000)) } else { t }
    }
    /// Mostly a time inside the clip or at its edges.
    fn inside(&mut self, p: &Project, c: Id) -> Time {
        match p.sequences[&self.s].clip(c) {
            Some(c) if self.g.chance(90) => c.start + self.r.from_frame(self.g.range(0, self.r.to_frame(c.dur) + 1)),
            _ => self.time(p),
        }
    }
    /// A clip of some kind, if there is one.
    fn clip_that(&mut self, p: &Project, f: impl Fn(&Track, usize, &Clip) -> bool) -> Id {
        let v: Vec<Id> = p.sequences[&self.s].tracks().flat_map(|t| t.clips.iter().enumerate().filter(|(i, c)| f(t, *i, c)).map(|(_, c)| c.id).collect::<Vec<_>>()).collect();
        let c = if v.is_empty() || self.g.chance(10) { self.clip(p) } else { self.g.pick(&v) };
        self.named.push(c);
        c
    }
    fn delta(&mut self) -> Time {
        let n = match self.g.below(60) { 0 => self.g.range(-1_000_000, 1_000_000), 1..=12 => self.g.range(-200, 200), _ => self.g.range(-12, 13) };
        self.r.from_frame(n) + if self.g.chance(5) { Time(self.g.range(-9_000, 9_000)) } else { Time::ZERO }
    }
    fn clip(&mut self, p: &Project) -> Id {
        let v: Vec<Id> = p.sequences[&self.s].tracks().flat_map(|t| &t.clips).map(|c| c.id).collect();
        let c = if v.is_empty() || self.g.chance(1) { 987_654_321 } else { self.g.pick(&v) };
        self.named.push(c);
        c
    }
    fn clips(&mut self, p: &Project) -> Vec<Id> {
        let n = 1 + self.g.below(4) * self.g.below(2);
        let v: Vec<Id> = (0..n).map(|_| self.clip(p)).collect();
        if self.tame { expand_linked(&p.sequences[&self.s], &v) } else { v }
    }
    fn track(&mut self, p: &Project) -> Id { let v: Vec<Id> = p.sequences[&self.s].tracks().map(|t| t.id).collect(); self.g.pick(&v) }
    fn tracks(&mut self, p: &Project) -> Vec<Id> { (0..self.g.below(3)).map(|_| self.track(p)).collect() }
    fn gap(&mut self, p: &Project) -> Option<Gap> {
        let v = gaps_of(&p.sequences[&self.s], &[]);
        (!v.is_empty()).then(|| self.g.pick(&v))
    }
    fn linked(&mut self) -> bool { self.tame || self.g.chance(70) }
    fn source(&mut self, p: &Project) -> SourceSpec {
        let kind = match self.g.below(20) { 0 => ClipKind::Title, 1 => ClipKind::Generator, 2 => ClipKind::Adjustment, 3 | 4 => ClipKind::Compound, 5 => ClipKind::Multicam, _ => ClipKind::Media };
        let id = self.g.pick(&self.media.clone());
        let dur = p.media[&id].info.duration;
        let at = |g: &mut Rng| Time(g.range(-dur.0 / 20, dur.0 + dur.0 / 20 + 2));
        let (a, b) = (at(&mut self.g), at(&mut self.g));
        let some = |g: &mut Rng, t: Time| g.chance(60).then_some(t);
        let (src_in, src_out) = if kind == ClipKind::Media { (some(&mut self.g, a.min(b)), some(&mut self.g, a.max(b))) } else { (None, None) };
        let speed = if self.g.chance(15) { self.g.pick(&SPEEDS) * if self.g.chance(30) { -1.0 } else { 1.0 } } else { 1.0 };
        let video = self.tame || self.g.chance(90);
        SourceSpec { kind, media: id, sequence: if kind == ClipKind::Multicam { self.cam } else { self.inner }, generator: if kind == ClipKind::Generator { "noise".into() } else { String::new() }, src_in, src_out, want_video: video, want_audio: self.tame || self.g.chance(85), speed, ..Default::default() }
    }
    fn mode(&mut self) -> PlaceMode {
        use PlaceMode::*;
        // replacing only the sound of a pair puts it out of sync on purpose
        self.g.pick(&[Insert, Overwrite, Overwrite, Append, PlaceOnTop, if self.tame { Insert } else { Replace }, FitToFill, RippleOverwrite])
    }

    /// One random operation on p.
    fn op(&mut self, p: &mut Project) -> (&'static str, Content, Result<()>) {
        use Content::*;
        let s = self.s;
        let crowded = p.sequences[&s].tracks().map(|t| t.clips.len()).sum::<usize>() > 70;
        let dice = if crowded && self.g.chance(40) { 4 } else { self.g.below(if self.between { 78 } else { 76 }) };
        match dice {
            0..=3 => {
                let (src, mode, t) = (self.source(p), self.mode(), self.time(p));
                let fill = (mode == PlaceMode::FitToFill || self.g.chance(15)).then(|| self.r.from_frame(self.g.range(1, 150)));
                let (v, a) = if self.g.chance(30) { (Some(self.track(p)), Some(self.track(p))) } else { (None, None) };
                let (v, a) = if self.tame { (None, None) } else { (v, a) };
                // what a ripple overwrite may replace: clips under t on the tracks it addresses
                let q = &p.sequences[&s];
                let under = |x: Option<Id>, l: &[TrackRef]| x.and_then(|id| q.track(id)).or(l.iter().find(|t| t.target && !t.locked)).and_then(|x| x.at(self.r.snap(t))).map(|x| x.1.id);
                let victims: Vec<Id> = under(v, &q.video).into_iter().chain(under(a, &q.audio)).collect();
                let r = place(p, s, &src, mode, t, v, a, fill);
                if let (Ok(x), PlaceMode::Insert | PlaceMode::RippleOverwrite) = (&r, mode) {
                    self.ripple = Some(Own { placed: [x.video.clone(), x.audio.clone()].concat(), clips: if mode == PlaceMode::RippleOverwrite { victims } else { vec![] }, ..Default::default() });
                }
                ("place", if mode == PlaceMode::Replace { Retimed } else { Kept }, r.map(drop))
            }
            4 | 5 => {
                let (c, ripple, linked) = (self.clips(p), self.g.chance(50), self.linked());
                self.ripple = ripple.then(|| Own { clips: c.clone(), ..Default::default() });
                ("remove", Kept, remove_clips(p, s, &c, ripple, linked))
            }
            6..=10 => {
                let (c, dt, d, linked) = (self.clips(p), self.delta(), if self.g.chance(30) { self.g.range(-2, 3) as i32 } else { 0 }, self.linked());
                let (mode, copy) = (if self.g.chance(40) { PlaceMode::Insert } else { PlaceMode::Overwrite }, self.g.chance(15));
                let dbg0 = show(p, s);
                let names: Vec<String> = c.iter().map(|c| format!("{c} on {}", p.sequences[&s].find(*c).map_or(String::new(), |x| p.sequences[&s].track_label(x.0.id)))).collect();
                let r = move_clips(p, s, &c, dt, d, mode, copy, linked);
                if std::env::var("POUNCE_FUZZ_DEBUG").is_ok() { println!("MOVE {names:?} dt {} d {d} {mode:?} copy {copy} linked {linked} -> {:?}\n  {dbg0}\n  {}", self.r.to_frame(dt), r.as_ref().map_err(|e| e.to_string()), show(p, s)) }
                if let (Ok(x), PlaceMode::Insert) = (&r, mode) {
                    self.ripple = Some(Own { clips: if copy { vec![] } else { c.clone() }, placed: x.clone(), ..Default::default() });
                }
                ("move", Kept, r.map(drop))
            }
            11 | 12 => { let (t, tr, l) = (self.time(p), self.tracks(p), self.linked()); ("split", Kept, split(p, s, t, &tr, l).map(drop)) }
            13 | 14 => { let c = self.clip(p); let (t, l) = (self.inside(p, c), self.linked()); ("split_clip", Kept, split_clip(p, s, c, t, l).map(drop)) }
            15 | 16 => { let c = self.clip_that(p, |t, i, c| t.adjacent_next(i).is_some_and(|n| (n.media, n.kind, n.sequence, n.speed) == (c.media, c.kind, c.sequence, c.speed))); ("join", Kept, join_through(p, s, c)) }
            17..=23 => {
                let (c, head, d, ripple, l) = (self.clip(p), self.g.chance(50), self.delta(), self.g.chance(50), self.linked());
                self.ripple = ripple.then(|| Own { clips: vec![c], ..Default::default() });
                ("trim", Kept, trim(p, s, c, head, d, ripple, l).map(drop))
            }
            24 | 25 => {
                let c = self.clip(p);
                let next = p.sequences[&s].find(c).and_then(|(t, i, _)| t.adjacent_next(i)).map_or(0, |n| n.id);
                let (a, b) = self.g.pick(&[(c, next), (c, 0), (0, c), (c, next)]);
                let (d, l) = (self.delta(), self.linked());
                ("roll", Kept, roll(p, s, a, b, d, l).map(drop))
            }
            26 | 27 => { let (c, d, l) = (self.clip(p), self.delta(), self.linked()); ("slip", Kept, slip(p, s, c, d, l).map(drop)) }
            28 | 29 => { let (c, d, l) = (self.clip(p), self.delta(), self.linked()); ("slide", Kept, slide(p, s, c, d, l).map(drop)) }
            30 => { let c = self.clips(p); let (t, h, r) = (self.inside(p, c[0]), self.g.chance(50), self.g.chance(50)); { self.ripple = r.then(|| Own { clips: c.clone(), ..Default::default() }); ("trim_to", Kept, trim_to(p, s, &c, t, h, r)) } }
            31 => { let c = self.clip(p); let (t, h) = (self.inside(p, c), self.g.chance(50)); ("extend", Kept, extend_edits(p, s, &[(c, h)], t, [ExtendBy::Roll, ExtendBy::Resize][self.g.chance(30) as usize], self.g.chance(80)).map(drop)) }
            32 => { let (a, b, tr) = (self.time(p), self.time(p), self.tracks(p)); ("lift", Kept, lift(p, s, a.min(b), a.max(b).min(a.min(b) + Time::SECOND * 4), &tr)) }
            33 => { let (a, b, tr) = (self.time(p), self.time(p), self.tracks(p)); let tr = if self.tame { vec![] } else { tr }; self.ripple = (!tr.is_empty()).then(|| Own { tracks: tr.clone(), ..Default::default() }); ("extract", Kept, extract(p, s, a.min(b), a.max(b).min(a.min(b) + Time::SECOND * 4), &tr)) }
            34 => { let tr = self.track(p); let t = p.sequences[&s].track(tr).and_then(|t| t.clips.get(self.g.below(t.clips.len().max(1)))).map_or(Time::ZERO, |c| c.start - Time(1)); { self.ripple = Some(Own { tracks: vec![tr], ..Default::default() }); ("close_gap", Kept, close_gap(p, s, tr, t)) } }
            35 => { let tr = self.track(p); self.ripple = Some(Own { tracks: vec![tr], ..Default::default() }); ("close_all_gaps", Kept, close_all_gaps(p, s, tr).map(drop)) }
            36 => { let (t, d) = (self.time(p), self.r.from_frame(self.g.range(-1, 40))); self.ripple = Some(Own::default()); ("insert_gap", Kept, insert_gap(p, s, t, d)) }
            37..=40 => {
                let (c, v) = (self.clip(p), if self.g.chance(80) { self.g.pick(&SPEEDS) } else { self.g.range(1, 5_000_000) as f64 / 1_234_567.0 });
                let (rev, ripple, keep, l) = (self.g.chance(30), self.g.chance(60), self.g.chance(30), self.linked());
                self.ripple = ripple.then(|| Own { clips: vec![c], ..Default::default() });
                ("set_speed", Retimed, set_speed(p, s, c, v, rev, ripple, keep, l))
            }
            41 if !self.tame => { let c = self.clip(p); let t = self.inside(p, c); ("set_freeze", Retimed, set_freeze(p, s, c, t)) }
            42 => { let c = self.clip_that(p, |t, _, c| t.kind == TrackKind::Video && c.has_source()); let (t, d) = (self.inside(p, c), self.r.from_frame(self.g.range(0, 30))); { self.ripple = Some(Own { clips: vec![c], ..Default::default() }); ("insert_freeze", Kept, insert_freeze(p, s, c, t, d).map(drop)) } }
            43 if !self.tame => {
                let c = self.clip(p);
                let at = p.sequences[&s].clip(c).map_or(Time::ZERO, |c| c.key_origin);
                let n = self.g.pick(&[0, 2, 2, 3, 5]);
                let pts = (0..n).map(|i| RemapPoint { t: at + self.r.from_frame(i * 10 + self.g.range(0, 11)), src: self.r.from_frame(self.g.range(0, 250)), interp: self.g.pick(&[Interp::Linear, Interp::Bezier, Interp::Hold]) }).collect();
                let fit = self.g.chance(60);
                self.ripple = fit.then(|| Own { clips: vec![c], ..Default::default() });
                ("set_remap", Retimed, set_remap(p, s, c, pts, fit))
            }
            44 | 45 => {
                let (c, head, dur) = (self.clip(p), self.g.chance(70), self.r.from_frame(self.g.range(1, 60)));
                let sound = p.sequences[&s].find(c).is_some_and(|(t, ..)| t.kind == TrackKind::Audio);
                let kind = if sound != self.g.chance(5) { "audio_fade" } else { self.g.pick(&["cross_dissolve", "wipe", "push"]) };
                let align = self.g.pick(&[0.0, 0.5, 1.0, 0.3]);
                let t = self.g.chance(85).then(|| Transition { kind: kind.into(), dur, align, ..Default::default() });
                ("transition", Kept, set_transition(p, s, c, head, t).map(drop))
            }
            46 if !self.tame => { let c = self.clips(p); ("link", Kept, link(p, s, &c)) }
            47 => { let c = self.clips(p); ("unlink", Kept, unlink(p, s, &c)) }
            48 => { let (c, on) = (self.clips(p), self.g.chance(60)); ("enable", Kept, set_enabled(p, s, &c, on)) }
            49 => { let c = self.clips(p); ("compound", Kept, make_compound(p, s, &c, "").map(drop)) }
            50 => { let c = self.clip(p); ("decompose", Kept, decompose(p, s, c)) }
            51 => { let c = self.clip_that(p, |_, _, c| c.kind == ClipKind::Multicam); let (t, a, cut) = (self.inside(p, c), self.g.below(4) as u32, self.g.chance(60)); ("angle", Kept, switch_angle(p, s, c, t, a, cut)) }
            52 | 53 => {
                let (c, t, mode, d) = (self.clips(p), self.time(p), self.mode(), self.g.range(-1, 2) as i32);
                let r = copy_clips(p, s, &c).and_then(|x| paste_clips(p, s, &x, t, mode, d));
                if let (Ok(x), PlaceMode::Insert) = (&r, mode) {
                    self.ripple = Some(Own { placed: x.clone(), ..Default::default() });
                }
                ("paste", Kept, r.map(drop))
            }
            54 if !self.tame => {
                let (a, b) = (self.clips(p), self.clips(p));
                let what = PasteAttrs { grade: true, transform: true, fx: true, audio: true, afx: true, speed: self.g.chance(50), pipeline: self.g.chance(50), title_style: true };
                ("attributes", Retimed, copy_clips(p, s, &a).and_then(|x| paste_attributes(p, s, &x, &b, &what)))
            }
            55 => {
                let (t, d) = (self.time(p), self.r.from_frame(self.g.range(0, 50)));
                let old = p.sequences[&s].markers.first().map_or(0, |m| m.id);
                ("marker", Kept, match self.g.below(3) {
                    0 => add_marker(p, s, Marker { t, dur: d, ..Default::default() }).map(drop),
                    1 => update_marker(p, s, Marker { id: old, t, ..Default::default() }),
                    _ => remove_marker(p, s, old),
                })
            }
            56 => { let (t, d) = (self.time(p), self.r.from_frame(self.g.range(0, 50))); ("subtitle", Kept, add_subtitle(p, s, None, t, d, "text").map(drop)) }
            57 | 58 => {
                let (c, parallel, layer) = (self.clip(p), self.g.chance(40), self.g.chance(20));
                let nodes: Vec<Id> = p.sequences[&s].clip(c).and_then(|c| c.grade.clone()).map(|g| g.nodes.iter().map(|n| n.id).chain([0]).collect()).unwrap_or(vec![0]);
                let (a, b) = (self.g.pick(&nodes), self.g.pick(&nodes));
                let r = match self.g.below(4) {
                    0 if nodes.len() > 6 => remove_node(p, s, c, a),
                    0 | 1 => connect_node(p, s, c, a, b, self.g.below(3), self.g.chance(20)),
                    2 => p.sequences[&s].clip(c).and_then(|c| c.grade.clone()).map_or(Ok(()), |g| set_grade(p, s, &[c], &g, None)),
                    _ => add_node(p, s, c, self.g.pick(&[NodeType::Corrector, NodeType::Fx, NodeType::Combiner]), a, parallel, layer).map(drop),
                };
                ("grade", Kept, r)
            }
            59 => {
                let (tr, i) = (self.track(p), self.g.below(5));
                let kind = self.g.pick(&[TrackKind::Video, TrackKind::Audio]);
                let many = p.sequences[&s].tracks().count();
                ("tracks", Kept, match self.g.below(4) {
                    0 if many < 9 => add_track(p, s, kind, Some(i), "").map(drop),
                    1 if many > 8 => remove_track(p, s, tr),
                    _ => move_track(p, s, tr, i),
                })
            }
            60 if !self.tame => {
                let tr = self.track(p);
                let what = self.g.below(4);
                let t = p.track_mut(s, tr).unwrap();
                match what { 0 => t.locked = !t.locked && self.g.chance(40), 1 => t.locked = false, 2 => t.sync_lock = self.g.chance(70), _ => t.target = self.g.chance(80) }
                ("flags", Kept, Ok(()))
            }
            61 => {
                let (c, a, b) = (self.clip(p), self.r.from_frame(self.g.range(0, 20)), self.r.from_frame(self.g.range(0, 20)));
                let unlocked = p.sequences[&s].find(c).is_some_and(|(t, ..)| !t.locked);
                if unlocked {
                    let c = p.clip_mut(s, c).unwrap();
                    c.fade_in = a.min(c.dur);
                    c.fade_out = b.min(c.dur - c.fade_in);
                }
                ("fades", Kept, Ok(()))
            }
            62 => {
                let (c, t, v) = (self.clip(p), self.delta(), self.g.below(100) as f32);
                ("key", Kept, set_param(p, s, c, |x| x.add_key(schemas::clip_video(), "opacity", Keyframe::new(t, v).with(Interp::Bezier))))
            }
            64 | 65 => {
                let Some(g) = self.gap(p) else { return ("trim_gap", Kept, Ok(())) };
                let (head, d, ripple, l) = (self.g.chance(50), self.delta(), self.g.chance(70), self.linked());
                self.ripple = ripple.then(|| Own { tracks: vec![g.track], ..Default::default() });
                if !ripple {
                    let t = p.sequences[&s].track(g.track).unwrap();
                    let beside = t.clips.iter().find(|c| if head { c.end() == g.from } else { c.start == g.to }).map(|c| c.id);
                    self.named.extend(beside);
                }
                ("trim_gap", Kept, trim_gap(p, s, g.track, g.from, head, d, ripple, l).map(drop))
            }
            66 => {
                let Some(g) = self.gap(p) else { return ("set_gap", Kept, Ok(())) };
                let d = self.r.from_frame(self.g.range(-1, 60));
                self.ripple = Some(Own { tracks: vec![g.track], ..Default::default() });
                ("set_gap", Kept, set_gap(p, s, g.track, g.from, d).map(drop))
            }
            67 => {
                let v: Vec<Gap> = (0..1 + self.g.below(4)).filter_map(|_| self.gap(p)).collect();
                self.ripple = Some(Own { tracks: v.iter().map(|g| g.track).collect(), ..Default::default() });
                ("close_gaps", Kept, close_gaps(p, s, &v.iter().map(|g| (g.track, g.from)).collect::<Vec<_>>()).map(drop))
            }
            68 => {
                let (t, d) = (self.time(p), self.r.from_frame(self.g.range(0, 40)));
                let tr = if self.tame { vec![] } else { self.tracks(p) };
                self.ripple = Some(Own { tracks: tr.clone(), ..Default::default() });
                ("paste_gap", Kept, paste_gap(p, s, t, d, &tr))
            }
            69 if !self.tame => {
                let (c, src) = (self.clip(p), self.source(p));
                let at = self.inside(p, c);
                let align = match self.g.below(4) {
                    0 => ReplaceAlign::Head,
                    1 => ReplaceAlign::Tail,
                    2 => ReplaceAlign::Fit,
                    _ => ReplaceAlign::Sync { at, source: self.r.from_frame(self.g.range(0, 400)) },
                };
                let keep = ReplaceKeep { grade: self.g.chance(50), fx: self.g.chance(50), transform: self.g.chance(50), audio: self.g.chance(50), speed: self.g.chance(40) };
                ("replace", Retimed, replace_clip(p, s, c, &src, align, keep).map(drop))
            }
            70 | 71 => {
                let (c, ripple, l, clamp) = (self.clips(p), self.g.chance(70), self.linked(), self.g.chance(40));
                let len = if self.g.chance(60) { Length::To(self.r.from_frame(self.g.range(0, 120))) } else { Length::By(self.delta()) };
                let how = if self.tame || self.g.chance(60) { LengthBy::Trim } else { LengthBy::Speed };
                self.ripple = ripple.then(|| Own { clips: c.clone(), ..Default::default() });
                ("lengths", if how == LengthBy::Trim { Kept } else { Retimed }, set_lengths(p, s, &c, len, how, ripple, l, clamp).map(drop))
            }
            72 if !self.tame => {
                let c = self.clip_that(p, |t, _, _| t.kind == TrackKind::Audio);
                let (by, how) = (Time(self.g.range(-40_000_000, 40_000_000)), if self.g.chance(60) { SoundBy::Move } else { SoundBy::Slip });
                ("nudge_sound", Kept, nudge_sound(p, s, &[c], by, how).map(drop))
            }
            73 | 74 => {
                // another timeline is made of it: this one stays as it was
                let was = p.sequences[&s].clone();
                let h = self.r.from_frame(self.g.range(0, 40));
                let r = if self.g.chance(50) {
                    with_handles(p, s, &[], h, self.r.from_frame(self.g.range(0, 10)), "")
                } else {
                    let items: Vec<SourceSpec> = (0..1 + self.g.below(4)).map(|_| SourceSpec { media: self.g.pick(&self.media.clone()), ..Default::default() }).collect();
                    let gap = if self.g.chance(50) { self.r.from_frame(7) } else { Time::ZERO };
                    let transition = (gap.0 == 0).then(|| Transition { dur: self.r.from_frame(12), ..Default::default() });
                    build_sequence(p, &items, &Build { gap, transition, trim_ends: h, ..Default::default() })
                };
                let r = r.map(|b| {
                    assert!(validate(p).is_empty(), "{:?}", validate(p));
                    p.sequences.remove(&b.seq);
                });
                assert!(Arc::ptr_eq(&was, &p.sequences[&s]));
                ("build", Kept, r)
            }
            76 | 77 => {
                let c = self.clip_that(p, |t, _, _| t.kind == TrackKind::Audio);
                let by = Time(self.g.range(-40_000_000, 40_000_000));
                let room = p.sequences[&s].find(c).filter(|(t, ..)| t.kind == TrackKind::Audio && !t.locked).and_then(|(t, i, c)| {
                    let (before, after) = (i.checked_sub(1).map(|k| &t.clips[k]), t.clips.get(i + 1));
                    let loose = c.head.is_none() && c.tail.is_none() && before.is_none_or(|x| x.tail.is_none()) && after.is_none_or(|x| x.head.is_none());
                    let (lo, hi) = (before.map_or(Time::ZERO, |x| x.end()) - c.start, after.map_or(Time::MAX, |x| x.start - c.end()));
                    loose.then(|| by.clamp(lo, hi))
                });
                if let Some(d) = room.filter(|d| d.0 != 0) {
                    p.clip_mut(s, c).unwrap().start += d;
                }
                ("between", Kept, Ok(()))
            }
            _ => {
                // a copy of the whole timeline is independent: drop it again
                let r = duplicate_sequence(p, s, "").map(|d| { assert!(validate(p).is_empty()); p.sequences.remove(&d); });
                ("duplicate", Kept, r)
            }
        }
    }
    fn step(&mut self, n: usize) {
        let before = self.doc.snapshot();
        let mut after = Project::clone(&before);
        self.ripple = None;
        self.named.clear();
        let tracks = match if self.tame { 0 } else { self.g.below(10) } {
            7 => RippleTracks::All,
            8 => RippleTracks::Only(vec![]),
            9 => RippleTracks::Only(vec![self.track(&before)]),
            _ => RippleTracks::Locked,
        };
        let ((name, content, r), report) = rippling(RippleOptions { tracks }, || Ok(self.op(&mut after))).unwrap();
        let own = r.is_ok().then(|| self.ripple.take()).flatten();
        let tally = self.done.entry(name).or_default();
        tally.0 += 1;
        tally.1 += (r.is_ok() && after != *before) as usize;
        let at = || format!("{} fps, POUNCE_FUZZ_REPLAY={},{}, op {n}: {name} -> {:?}", self.r, self.seed, self.tame, r.as_ref().map_err(|e| e.to_string()));
        if let Some(id) = std::env::var("POUNCE_FUZZ_WATCH").ok().and_then(|s| s.parse::<Id>().ok()) {
            let w = |p: &Project| p.sequences[&self.s].clip(id).map(|c| format!("{} dur {} src {} speed {} rev {} frz {} key {} media {}", p.sequences[&self.s].rate.to_frame(c.start), p.sequences[&self.s].rate.to_frame(c.dur), c.src_in.0, c.speed, c.reverse, c.freeze, c.key_origin.0, c.media));
            if w(&before) != w(&after) { println!("{n} {name}: {:?}", w(&after)) }
        }
        if r.is_err() {
            assert!(after == *before, "{}: a failure changed the project", at());
            return;
        }
        let errors = validate(&after);
        assert_eq!(validate_edit(&before, &after), errors, "validate_edit");
        assert!(errors.is_empty(), "{}: {errors:?}\nbefore {}\nafter  {}", at(), show(&before, self.s), show(&after, self.s));
        let own = own.map(|o| self.check_ripple(&before, &after, &o, name, &report, &at));
        self.check(&before, &after, content, name, &report, &own, &at);
        self.check_shared(&before, &after, name, &at);
        self.doc.edit(name, "", |p| { *p = after.clone(); Ok(()) }).unwrap();
        if after != *before {
            assert!(self.doc.undo() && *self.doc.snapshot() == *before, "{}: undo", at());
            assert!(self.doc.redo() && *self.doc.snapshot() == after, "{}: redo", at());
        }
        if n.is_multiple_of(400) {
            // opening clears links whose partners are gone (locked tracks kept them)
            let mut want = after.clone();
            pn_model::validate::repair(&mut want);
            let one = pn_model::serialize::project_bytes(&after, None).unwrap();
            let mut back = pn_model::serialize::project_from_str(&one, None).unwrap();
            back.media.values_mut().for_each(|m| Arc::make_mut(m).offline = false);
            // a lone link is said when it is cleared (tracks are unlocked here by hand; the command clears them itself)
            let said = std::mem::take(&mut Arc::make_mut(&mut back.foreign).notes);
            let lone = ["its linked clip is not there", "more like these (linked clips", "linked to are not in the file"];
            assert!(said.iter().all(|n| lone.iter().any(|x| n.contains(x))), "{}: {said:?}", at());
            assert!(back.foreign.is_empty(), "{}: something foreign", at());
            back.foreign = want.foreign.clone();
            if back != want {
                let (x, y) = (format!("{back:#?}"), format!("{want:#?}"));
                let k = x.lines().zip(y.lines()).position(|(a, b)| a != b).unwrap_or(0);
                let near = |s: &str| s.lines().skip(k.saturating_sub(25)).take(32).collect::<Vec<_>>().join("\n");
                panic!("{}: not lossless\nread  {}\nwrote {}\n{:?}", at(), near(&x), near(&y), back.foreign);
            }
            assert!(pn_model::serialize::project_bytes(&back, None).unwrap() == pn_model::serialize::project_bytes(&want, None).unwrap(), "{}: same bytes", at());
        }
    }
    /// Clips an edit did not touch are the same objects, and the change set says exactly what happened (both ways: undo).
    fn check_shared(&self, before: &Project, after: &Project, name: &str, at: &dyn Fn() -> String) {
        let (a, b) = (&before.sequences[&self.s], &after.sequences[&self.s]);
        let all = |s: &Sequence| s.tracks().flat_map(|t| t.clips.iter().map(|c| (c.id, (t.id, c.clone())))).collect::<std::collections::BTreeMap<_, _>>();
        let (x, y) = (all(a), all(b));
        let same: Vec<Id> = y.iter().filter(|(id, (_, c))| x.get(id).is_some_and(|(_, o)| **o == **c)).map(|x| *x.0).collect();
        // an edit may name a clip and leave it as it was; nobody else's object is replaced
        let named = expand_linked(a, &self.named);
        let copied: Vec<Id> = same.iter().copied().filter(|id| !Arc::ptr_eq(&x[id].1, &y[id].1) && !named.contains(id)).collect();
        assert!(copied.is_empty(), "{}: {name} made new objects of {} unchanged clips of {}: {:?}", at(), copied.len(), y.len(), &copied[..copied.len().min(5)]);
        for (old, new, p, q) in [(a, b, &x, &y), (b, a, &y, &x)] {
            let mut d = new.changes_since(old);
            d.changed.sort_unstable();
            d.added.sort_unstable();
            let only = |p: &std::collections::BTreeMap<Id, (Id, ClipRef)>, q: &std::collections::BTreeMap<Id, (Id, ClipRef)>| q.keys().filter(|k| !p.contains_key(k)).copied().collect::<Vec<_>>();
            let want: Vec<Id> = q.iter().filter(|(id, (t, c))| p.get(id).is_some_and(|(u, o)| u != t || **o != **c)).map(|x| *x.0).collect();
            assert_eq!((&d.changed, &d.added, &d.removed), (&want, &only(p, q), &only(q, p)), "{}", at());
        }
    }
    /// G-97: tracks that are not the edit's own keep every clip whole, and what moves there moves together. Returns the own tracks.
    fn check_ripple(&self, before: &Project, after: &Project, o: &Own, name: &str, report: &RippleReport, at: &dyn Fn() -> String) -> Vec<Id> {
        let (a, b) = (&before.sequences[&self.s], &after.sequences[&self.s]);
        let placed: Vec<&TrackRef> = b.tracks().filter(|t| t.clips.iter().any(|c| o.placed.contains(&c.id))).collect();
        let clips = expand_linked(a, &o.clips);
        let mut own: Vec<Id> = a.tracks().filter(|t| t.clips.iter().any(|c| clips.contains(&c.id))).map(|t| t.id).collect();
        own.extend(placed.iter().map(|t| t.id).chain(o.tracks.iter().copied()));
        // (a) and those of the linked partners of what an insert fell into, which are cut at the same place
        if matches!(name, "place" | "paste" | "paste_gap" | "move") {
            let cut: Vec<(Time, Id)> = a.tracks().filter(|t| own.contains(&t.id)).flat_map(|t| &t.clips).filter(|c| c.link != 0).filter_map(|c| {
                let n = b.clip(c.id).filter(|n| n.start == c.start && n.end() < c.end())?;
                let rest = |x: &ClipRef| a.clip(x.id).is_none() && (x.kind, x.media, x.stream) == (c.kind, c.media, c.stream) && x.dur == c.end() - n.end() && x.start > n.end();
                b.tracks().any(|t| t.clips.iter().any(rest)).then_some((n.end(), c.link))
            }).collect();
            let more = a.tracks().filter(|t| !own.contains(&t.id) && cut.iter().any(|(x, l)| t.at(*x).is_some_and(|(_, c)| c.start < *x && c.link == *l))).map(|t| t.id);
            let more: Vec<Id> = more.collect();
            own.extend(more);
        }
        for t in a.tracks().filter(|t| !own.contains(&t.id)) {
            let now = b.track(t.id).unwrap();
            let label = a.track_label(t.id);
            assert_eq!(now.clips.len(), t.clips.len(), "{}: {label} is not the edit's own: {own:?}\nbefore {}\nafter  {}", at(), show(before, self.s), show(after, self.s));
            let mut moved = vec![];
            for c in &t.clips {
                let n = now.clips.iter().find(|n| n.id == c.id).unwrap_or_else(|| panic!("{}: {} vanished from {label}", at(), c.id));
                // fades and transitions are fitted to their neighbours
                let same = |x: &Clip| Clip { start: Time::ZERO, link: 0, head: None, tail: None, fade_in: Time::ZERO, fade_out: Time::ZERO, ..x.clone() };
                assert!(same(c) == same(n), "{}: {} on {label} was changed", at(), c.id);
                if n.start != c.start { moved.push(n.start - c.start) }
            }
            // several ripples in one edit: a track may have had room for some of them
            let several = matches!(name, "lengths" | "close_gaps");
            assert!(several || !report.stayed.contains(&t.id) || moved.is_empty() || t.clips.iter().any(|c| c.link != 0), "{}: {label} is said to have stayed", at());
            if !matches!(name, "move" | "remove" | "trim_to" | "close_all_gaps" | "close_gaps" | "lengths" | "place") {
                assert!(moved.windows(2).all(|w| w[0] == w[1]), "{}: {label} moved by {moved:?}", at());
            }
            // clips of one track were taken out: the time that closes is theirs, what touches is one; only what begins behind it moves
            if name == "remove" && own.len() == 1 && t.clips.iter().all(|c| c.link == 0) {
                // with partners on the same track
                let gone: Vec<&ClipRef> = a.track(own[0]).unwrap().clips.iter().filter(|c| b.clip(c.id).is_none()).collect();
                assert!(gone.iter().all(|c| clips.contains(&c.id)), "{}: more was removed than asked", at());
                let mut closed: Vec<(Time, Time)> = vec![];
                for c in gone {
                    match closed.last_mut() {
                        Some(l) if l.1 == c.start => l.1 = c.end(),
                        _ => closed.push((c.start, c.end())),
                    }
                }
                // whole frames, where sound that lies between them was taken out
                let closed: Vec<(Time, Time)> = closed.iter().map(|x| (-self.r.snap_down(-x.0), self.r.snap_down(x.1))).filter(|x| x.0 < x.1).collect();
                let stays = moved.is_empty();
                for c in &t.clips {
                    let by = closed.iter().filter(|x| x.1 <= c.start).fold(Time::ZERO, |d, x| d + x.0 - x.1);
                    let n = now.clips.iter().find(|n| n.id == c.id).unwrap();
                    assert!(stays || n.start - c.start == by, "{}: {} on {label} moved by {:?}, {by:?} closed before it", at(), c.id, n.start - c.start);
                }
            }
            let said = report.moved.iter().find(|m| m.track == t.id).map_or(0, |m| m.clips);
            assert!(several || moved.is_empty() == (said == 0) || name == "move", "{}: {label} moved {moved:?}, reported {report:?}", at());
        }
        own
    }
    fn check(&self, before: &Project, after: &Project, content: Content, name: &str, report: &RippleReport, own: &Option<Vec<Id>>, at: &dyn Fn() -> String) {
        let (a, b) = (&before.sequences[&self.s], &after.sequences[&self.s]);
        for t in a.tracks().filter(|t| t.locked) {
            let now = b.track(t.id).unwrap_or_else(|| panic!("{}: locked track vanished", at()));
            assert!(!now.locked || now.clips == t.clips, "{}: locked track {} changed", at(), a.track_label(t.id));
        }
        for t in b.tracks() {
            for c in &t.clips {
                let Some(m) = after.media.get(&c.media).filter(|_| c.kind == ClipKind::Media && !c.freeze) else { continue };
                let (lo, hi) = c.source_range();
                let end = if t.kind == TrackKind::Video { m.info.video[0].duration } else { m.info.duration };
                assert!(lo.0 >= 0 && (m.info.is_still() || hi <= end + Time(64)), "{}: clip {} uses {lo:?}..{hi:?} of {end:?}\nbefore {}\nafter  {}", at(), c.id, show(before, self.s), show(after, self.s));
            }
        }
        if matches!(name, "split" | "split_clip" | "join" | "insert_gap" | "set_gap" | "paste_gap" | "nudge_sound" | "slip" | "link" | "unlink" | "enable" | "marker" | "transition" | "grade" | "fades" | "key") {
            let total = |s: &Sequence| s.tracks().flat_map(|t| &t.clips).fold(Time::ZERO, |x, c| x + c.dur);
            assert_eq!(total(a), total(b), "{}: content was lost", at());
        }
        if matches!(name, "split" | "split_clip" | "join") {
            // cutting and joining never change a picture
            for (x, y) in a.tracks().zip(b.tracks()) {
                for k in 0..24 {
                    let t = self.r.from_frame(self.r.to_frame(x.end()) * k / 24 + k % 5);
                    let seen = |p: &Project, t: Time, tr: &Track| tr.at(t).map(|(_, c)| {
                        let rate = p.media.get(&c.media).filter(|m| !m.info.is_still()).and_then(|m| m.info.video.first()).map(|v| v.rate).filter(|r| r.num > 0).or(p.sequences.get(&c.sequence).map(|s| s.rate));
                        // clips that were never one may be joined when nothing depends on their local time
                        let what = (c.kind, c.media, c.sequence, c.angle, rate, (name != "join").then(|| c.local_time(t)));
                        (what, c.source_time(t), vague(c.speed))
                    });
                    let (l, r) = (seen(before, t, x), seen(after, t, y));
                    assert_eq!(l.map(|x| x.0), r.map(|x| x.0), "{}", at());
                    if let (Some((what, p, vague)), Some((_, q, _))) = (l, r) {
                        let frame = |t: Time| what.4.map(|r| r.to_frame(t));
                        // sound between frames is not asked which picture it lies in
                        let near = (p - q).abs() <= if x.kind == TrackKind::Audio { Time(64) } else { Time(4) };
                        assert!(frame(p) == frame(q) || (vague || x.kind == TrackKind::Audio) && near, "{}: {p:?} {q:?}", at());
                    }
                }
            }
        }
        let old: std::collections::HashMap<Id, &ClipRef> = a.tracks().flat_map(|t| &t.clips).map(|c| (c.id, c)).collect();
        for c in b.tracks().flat_map(|t| &t.clips) {
            let Some(o) = old.get(&c.id) else { continue };
            if Arc::ptr_eq(o, c) || !c.has_source() || after.media.get(&c.media).is_some_and(|m| m.info.is_still()) { continue }
            let how = |c: &Clip| (c.media, c.sequence, c.speed.to_bits(), c.reverse, c.freeze, c.remap.clone());
            if how(o) != how(c) {
                assert!(content == Content::Retimed, "{}: clip {} was retimed", at(), c.id);
                continue;
            }
            // slipping a frozen clip picks another frame
            if content == Content::Retimed || name == "slip" && c.freeze { continue }
            let rate = after.media.get(&c.media).and_then(|m| m.info.video.first()).map(|v| v.rate).filter(|r| r.num > 0);
            let fd = self.r.frame_dur();
            let (x, y) = (c.key_origin.max(o.key_origin), (c.key_origin + c.dur).min(o.key_origin + o.dur));
            let frames = (y - x).0 / fd.0;
            for k in [0, 1, 2, frames / 3, frames / 2, frames - 2, frames - 1].into_iter().filter(|k| (0..frames).contains(k)) {
                let local = x + fd * k;
                let (p, q) = (o.source_time(local - o.key_origin + o.start), c.source_time(local - c.key_origin + c.start));
                // frames that do not start on a whole flick are ambiguous by a flick
                let vague = (vague(c.speed) || rate.is_some_and(|r| FLICKS as i128 * r.den as i128 % r.num as i128 != 0)) && (p - q).abs() <= Time(4);
                // sound between frames is not asked which picture it lies in
                let sound = (p - q).abs() <= Time(64) && b.find(c.id).is_some_and(|x| x.0.kind == TrackKind::Audio);
                let same = vague || sound || match rate { Some(r) => r.to_frame(p) == r.to_frame(q), None => (p - q).abs() <= Time(64) };
                assert!(same, "{}: clip {} x{} reverse {} shows other content at local {local:?}: {p:?} {q:?}\nbefore {}\nafter  {}", at(), c.id, c.speed, c.reverse, show(before, self.s), show(after, self.s));
            }
        }
        if self.tame { self.check_sync(before, after, report, own, at) }
    }
    /// Linked picture and sound that were in sync where they overlap still are.
    fn check_sync(&self, before: &Project, p: &Project, report: &RippleReport, own: &Option<Vec<Id>>, at: &dyn Fn() -> String) {
        let (old, s, fd) = (&before.sequences[&self.s], &p.sequences[&self.s], self.r.frame_dur());
        // largest distance in source time over the common range; None = nothing to compare
        let off = |v: &Clip, a: &Clip| -> Option<Time> {
            let (x, y) = (v.start.max(a.start), v.end().min(a.end()));
            let same = (a.media, a.sequence, a.kind, a.link, a.speed, a.reverse) == (v.media, v.sequence, v.kind, v.link, v.speed, v.reverse) && v.link != 0;
            let plain = |c: &Clip| c.has_source() && !c.freeze && c.remap.is_empty();
            let still = p.media.get(&v.media).is_some_and(|m| m.info.is_still());
            if x >= y || !same || still || !plain(v) || !plain(a) { return None }
            [x, x + fd * ((y - x).0 / fd.0 / 2), y - fd].into_iter().map(|t| (v.source_time(t) - a.source_time(t)).abs()).max()
        };
        let drifted = || before.sequences.values().any(|old| old.video.iter().flat_map(|t| &t.clips).any(|v| old.audio.iter().flat_map(|t| &t.clips).any(|a| off(v, a).is_some_and(|d| d > Time(4096)))));
        for v in s.video.iter().flat_map(|t| &t.clips) {
            for a in s.audio.iter().flat_map(|t| &t.clips).filter(|a| a.link == v.link) {
                let Some(d) = off(v, a) else { continue };
                let on = [v.id, a.id].map(|c| s.find(c).unwrap().0.id);
                // a track that could not follow was named; an insert divides its target tracks only
                if on.iter().any(|t| report.stayed.contains(t)) { continue }
                let divided = old.clip(v.id).is_none() || old.clip(a.id).is_none();
                if divided && own.as_ref().is_some_and(|own| on.iter().any(|t| !own.contains(t))) { continue }
                let Some((v0, a0)) = old.clip(v.id).zip(old.clip(a.id)) else {
                    // new parts are in sync too, when everything was before
                    assert!(d <= Time(4096) || drifted(), "{}: new parts out of sync: {} and {}\nbefore {}\nafter  {}", at(), w0(v, s), w0(a, s), show(before, self.s), show(p, self.s));
                    continue;
                };
                if off(v0, a0).is_none_or(|d| d > Time(4096)) { continue }
                assert!(d <= Time(4096), "{}: out of sync by {} frames: {} and {}\nwere {} and {}\n{}", at(), d.0 as f64 / fd.0 as f64, w0(v, s), w0(a, s), w0(v0, s), w0(a0, s), show(p, self.s));
            }
        }
    }
}
fn w0(c: &Clip, s: &Sequence) -> String { format!("{} {}-{} src {} x{} rev {} link {}", c.id, s.rate.to_frame(c.start), s.rate.to_frame(c.end()), c.src_in.0, c.speed, c.reverse, c.link) }
fn run(rate: usize, tame: bool) { worlds(rate, tame, false) }
fn worlds(rate: usize, tame: bool, between: bool) {
    let ops: usize = std::env::var("POUNCE_FUZZ_OPS").ok().and_then(|s| s.parse().ok()).unwrap_or(if cfg!(debug_assertions) { 400 } else { 34_000 });
    let r = RATES[rate];
    if let Ok(x) = std::env::var("POUNCE_FUZZ_REPLAY") {
        let (seed, tame) = x.split_once(',').unwrap();
        let mut w = World::new(r, seed.parse().unwrap(), tame == "true", between);
        return (0..1500).for_each(|n| w.step(n));
    }
    // many short lives instead of one long one: worlds start empty again and again
    let life = 1500;
    let mut done = std::collections::BTreeMap::<&str, (usize, usize)>::new();
    for k in 0..ops.div_ceil(life) {
        let seed = std::env::var("POUNCE_FUZZ_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(0usize);
        let mut w = World::new(r, 0x9e37_79b9_7f4a_7c15u64.wrapping_mul((seed * 1_000_000 + rate * 10_000 + k + 1) as u64), !between && tame ^ (k % 2 == 1), between);
        for n in 0..life.min(ops - k * life) { w.step(n) }
        for (name, (a, b)) in w.done { let d = done.entry(name).or_default(); (d.0, d.1) = (d.0 + a, d.1 + b) }
    }
    // the test tests something: every operation really changed projects, many times
    let (all, changed) = done.values().fold((0, 0), |x, y| (x.0 + y.0, x.1 + y.1));
    println!("{r} fps: {changed} of {all} operations changed the project; {done:?}");
    if ops >= 20_000 {
        assert!(changed * 100 > all * 35 && done.values().all(|d| d.1 >= 5), "too few operations took effect: {done:?}");
    }
}
#[test]
fn random_editing_23_976() { run(0, false) }
#[test]
fn random_editing_24() { run(1, true) }
#[test]
fn random_editing_25() { run(2, false) }
#[test]
fn random_editing_29_97() { run(3, true) }
#[test]
fn random_editing_59_94() { run(4, false) }
#[test]
fn random_editing_60() { run(5, true) }
#[test]
fn sound_between_frames_23_976() { worlds(0, false, true) }
#[test]
fn sound_between_frames_24() { worlds(1, false, true) }
#[test]
fn sound_between_frames_25() { worlds(2, false, true) }
#[test]
fn sound_between_frames_29_97() { worlds(3, false, true) }
#[test]
fn sound_between_frames_59_94() { worlds(4, false, true) }
#[test]
fn sound_between_frames_60() { worlds(5, false, true) }
/// (core-undo) A random sequence of edits is one history: taken back step by step it is the beginning, done again it is the end, and every state between
/// them is the one that was there.
#[test]
fn a_random_sequence_is_walked_to_both_ends() {
    for (k, r) in [FrameRate::new(25, 1), FrameRate::new(30000, 1001), FrameRate::new(24, 1)].into_iter().enumerate() {
        let mut w = World::new(r, 0x5a_c03e + 77 * k as u64, false, false);
        let bytes = |p: &Project| pn_model::serialize::project_bytes(p, None).unwrap();
        let mut states = vec![w.doc.snapshot()];
        let mut n = 0;
        while states.len() < 420 && n < 3000 {
            w.step(n);
            n += 1;
            if !std::sync::Arc::ptr_eq(&w.doc.snapshot(), states.last().unwrap()) && *w.doc.snapshot() != **states.last().unwrap() {
                states.push(w.doc.snapshot());
            }
        }
        assert!(states.len() > 300, "{r}: {} edits", states.len());
        let (first, last) = (states[0].clone(), states.last().unwrap().clone());
        assert!(*first != *last);
        // (an edit that changed nothing is a step too)
        let mut at = states.len() - 1;
        let mut steps = 0;
        while w.doc.undo() {
            steps += 1;
            let now = w.doc.snapshot();
            if *now != *states[at] {
                at -= 1;
                assert!(*now == *states[at], "{r}: step {steps} back");
            }
        }
        assert!(at == 0 && bytes(&w.doc.snapshot()) == bytes(&first), "{r}: undo-all");
        let mut again = 0;
        while w.doc.redo() {
            again += 1;
            let now = w.doc.snapshot();
            if *now != *states[at] {
                at += 1;
                assert!(*now == *states[at], "{r}: step {again} forward");
            }
        }
        assert!(again == steps && bytes(&w.doc.snapshot()) == bytes(&last), "{r}: redo-all");
    }
}

