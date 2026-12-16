//! Semantic diff of two project states, compact enough for a model to read.
use crate::words;
use pn_base::Id;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;
const MAX: usize = 24;

pub fn project(a: &Project, b: &Project) -> Value {
    let mut o = serde_json::Map::new();
    let ids = |x: &Project, y: &Project| -> Vec<String> {
        y.media.iter().filter(|(k, _)| !x.media.contains_key(k)).map(|(k, m)| format!("media:{k} {}", m.name)).take(MAX).collect()
    };
    let (add, del) = if a.media.keys().eq(b.media.keys()) { Default::default() } else { (ids(a, b), ids(b, a)) };
    if !add.is_empty() {
        o.insert("media_added".into(), json!(add));
    }
    if !del.is_empty() {
        o.insert("media_removed".into(), json!(del));
    }
    let ch: Vec<String> = b
        .media
        .iter()
        .filter(|(k, m)| a.media.get(k).is_some_and(|x| !Arc::ptr_eq(x, m) && **x != ***m))
        .map(|(k, m)| format!("media:{k} {}", words::short(words::media(&a.media[k], m))))
        .take(MAX)
        .collect();
    if !ch.is_empty() {
        o.insert("media_changed".into(), json!(ch));
    }
    for id in b.sequences.others(&a.sequences) {
        // (one that came is told at a glance)
        if !a.sequences.contains_key(id) {
            let Some(g) = b.sequences.glance(id) else { continue };
            o.insert(format!("timeline:{id}"), json!({"created": g.name, "frames": g.frame_count()}));
            continue;
        }
        // (a film that was opened again is made of other objects throughout: one that is not read is known by what it is, and where that is something else it
        // is read apart for the words)
        let read = a.sequences.is_read(id) && b.sequences.is_read(id);
        if !read && a.sequences.said(id) == b.sequences.said(id) {
            continue;
        }
        let d = a.sequences.apart(id, |x| b.sequences.apart(id, |s| sequence(x, s))).flatten();
        if let Some(d) = d.filter(|d| !d.as_object().is_none_or(|m| m.is_empty())) {
            o.insert(format!("timeline:{id}"), d);
        }
    }
    // (the name of one that went, at a glance: it is not read for it)
    for id in a.sequences.all_keys().filter(|k| !b.sequences.contains_key(k)) {
        o.insert(format!("timeline:{id}"), json!({"deleted": a.sequences.glance(id).map(|g| g.name).unwrap_or_default()}));
    }
    for (id, w) in crate::diff_comp::comps(a, b) {
        o.insert(format!("comp:{id}"), w);
    }
    if a.color != b.color {
        o.insert("color".into(), json!(b.color));
    }
    if a.camera_rules != b.camera_rules {
        o.insert("camera_rules".into(), json!(b.camera_rules.len()));
    }
    let w = words::project(a, b);
    if !w.is_empty() {
        o.insert("project".into(), json!(w.into_iter().take(MAX).collect::<Vec<_>>()));
    }
    if a.active_sequence != b.active_sequence {
        o.insert("active_timeline".into(), json!(format!("timeline:{}", b.active_sequence)));
    }
    Value::Object(o)
}
type Clips<'a> = BTreeMap<Id, (Id, &'a ClipRef)>;
/// The clips of both states that may differ. A clip that both hold on the same track says nothing in a diff: only tracks that are not shared
/// are looked at, and of those only the clips that are not.
fn unshared<'a>(a: &'a Sequence, b: &'a Sequence) -> (Clips<'a>, Clips<'a>) {
    let (mut ca, mut cb) = (vec![], vec![]);
    for t in b.tracks() {
        let was = a.track(t.id);
        if was.is_some_and(|w| Arc::ptr_eq(w, t)) {
            continue;
        }
        // both lists are in time order: a merge finds the shared clips without a table
        let mut rest = was.map_or([].as_slice(), |w| &w.clips);
        for c in &t.clips {
            if let Some(n) = rest.iter().take(8).position(|x| Arc::ptr_eq(x, c)) {
                ca.extend(rest[..n].iter().map(|x| (x.id, (t.id, x))));
                rest = &rest[n + 1..];
                continue;
            }
            if let Some((x, tail)) = rest.split_first().filter(|(x, _)| x.id == c.id) {
                ca.push((x.id, (t.id, x)));
                rest = tail;
            }
            cb.push((c.id, (t.id, c)));
        }
        ca.extend(rest.iter().map(|x| (x.id, (t.id, x))));
    }
    for t in a.tracks().filter(|t| b.track(t.id).is_none()) {
        ca.extend(t.clips.iter().map(|x| (x.id, (t.id, x))));
    }
    // built at once: much faster than one by one
    (ca.into_iter().collect(), cb.into_iter().collect())
}
pub fn sequence(a: &Sequence, b: &Sequence) -> Value {
    let (ca, cb) = unshared(a, b);
    let mut o = serde_json::Map::new();
    let f = |t| b.rate.to_frame_round(t);
    let range = |c: &Clip| crate::args::span(b, c);
    // what was there counts in the frames it had then
    let was = |c: &Clip| crate::args::span(a, c);
    let list = |v: Vec<String>| -> Value {
        let n = v.len();
        let mut v: Vec<String> = v.into_iter().take(MAX).collect();
        if n > MAX {
            v.push(format!("… {} more", n - MAX))
        }
        json!(v)
    };
    let added: Vec<String> = cb
        .iter()
        .filter(|(k, _)| !ca.contains_key(k))
        .map(|(k, (t, c))| format!("clip:{k} {} {} {}", b.track_label(*t), range(c), c.name))
        .collect();
    let removed: Vec<String> =
        ca.iter().filter(|(k, _)| !cb.contains_key(k)).map(|(k, (t, c))| format!("clip:{k} {} {}", a.track_label(*t), was(c))).collect();
    let mut changed = vec![];
    let mut shifted: BTreeMap<(String, i64), usize> = BTreeMap::new();
    for (k, (t, c)) in &cb {
        let Some((t0, c0)) = ca.get(k) else { continue };
        if Arc::ptr_eq(*c, *c0) && t == t0 {
            continue;
        }
        let mut w = vec![];
        if t != t0 {
            w.push(format!("{}→{}", a.track_label(*t0), b.track_label(*t)))
        }
        if c.dur == c0.dur && c.start != c0.start && c.src_in == c0.src_in && t == t0 {
            let mut x = Clip::clone(c);
            x.start = c0.start;
            // (by less than a frame: where it was and where it is)
            if x == ***c0 && pn_model::edit::between_frames(a, c0.start) == pn_model::edit::between_frames(b, c.start) {
                *shifted.entry((b.track_label(*t), f(c.start) - f(c0.start))).or_default() += 1;
                continue;
            }
        }
        if c.start != c0.start || c.dur != c0.dur {
            w.push(format!("{}→{}", was(c0), range(c)))
        }
        // only what is listed is put into words
        if changed.len() < MAX {
            w.extend(words::clip(c0, c, b.rate))
        } else if !Clip::eq(c, c0) {
            w.push(String::new())
        }
        if !w.is_empty() {
            changed.push(format!("clip:{k} {}", words::short(w)))
        }
    }
    if !added.is_empty() {
        o.insert("added".into(), list(added));
    }
    if !removed.is_empty() {
        o.insert("removed".into(), list(removed));
    }
    if !changed.is_empty() {
        o.insert("changed".into(), list(changed));
    }
    if !shifted.is_empty() {
        o.insert("shifted".into(), json!(shifted.iter().map(|((t, d), n)| format!("{t}: {n} clip(s) by {d:+}f")).collect::<Vec<_>>()));
    }
    let m = words::marker_words(a, b);
    if !m.is_empty() {
        o.insert("markers".into(), list(m));
    }
    let tl = |s: &Sequence| (s.video.len(), s.audio.len(), s.subs.len());
    if tl(a) != tl(b) {
        let t = tl(b);
        o.insert("tracks".into(), json!(format!("V{} A{} S{}", t.0, t.1, t.2)));
    }
    if a.frame_count() != b.frame_count() {
        o.insert("frames".into(), json!(format!("{}→{}", a.frame_count(), b.frame_count())));
    }
    let mut tracks = vec![];
    for t in b.tracks() {
        let Some(x) = a.track(t.id).filter(|x| !Arc::ptr_eq(x, t)) else { continue };
        let w = words::track_in(a, b, x, t);
        if !w.is_empty() {
            tracks.push(format!("{} {}", b.track_label(t.id), words::short(w)))
        }
    }
    // the same tracks in another order
    let order = |s: &Sequence| s.tracks().map(|t| t.id).collect::<Vec<_>>();
    if tl(a) == tl(b) && order(a) != order(b) {
        tracks.push("order of the tracks".into())
    }
    if !tracks.is_empty() {
        o.insert("track_changes".into(), list(tracks));
    }
    let w = words::timeline(a, b);
    if !w.is_empty() {
        o.insert("timeline".into(), list(w));
    }
    if a.name != b.name {
        o.insert("name".into(), json!(b.name));
    }
    Value::Object(o)
}

#[cfg(test)]
#[path = "diff_reference.rs"]
mod reference;
#[cfg(test)]
mod tests {
    use super::*;
    use pn_base::*;
    use pn_model::edit::*;
    struct Rng(u64);
    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % n.max(1)
        }
    }
    const R: FrameRate = FrameRate::new(25, 1);
    fn footage(p: &mut Project, frames: i64) -> Id {
        let v = VideoStream { width: 1920, height: 1080, rate: R, frames, duration: R.from_frame(frames), ..Default::default() };
        let a = AudioStream { sample_rate: 48000, channels: 2, duration: R.from_frame(frames), ..Default::default() };
        let info = MediaInfo { video: vec![v], audio: vec![a], duration: R.from_frame(frames), ..Default::default() };
        p.add_media(MediaItem { name: format!("m{frames}"), path: format!("/m/{frames}.mov"), info, ..Default::default() })
    }
    fn world(clips: usize) -> Project {
        let mut p = Project::default();
        let m = footage(&mut p, 4000);
        for name in ["main", "second"] {
            let s = new_sequence(&mut p, name, R, 1920, 1080, 3, 3).unwrap();
            let tracks: Vec<Id> = p.sequences[&s].tracks().map(|t| t.id).collect();
            for (k, t) in tracks.into_iter().enumerate() {
                for i in 0..clips {
                    let id = p.new_id();
                    let c = Clip { id, media: m, name: format!("c{id}"), start: R.from_frame((i * 60 + k) as i64), dur: R.from_frame(50), src_in: R.from_frame(500), ..Default::default() };
                    p.track_mut(s, t).unwrap().clips.push(Arc::new(c));
                }
            }
        }
        assert_eq!(pn_model::validate::validate(&p), Vec::<String>::new());
        p
    }
    /// One random edit; whether it succeeded does not matter.
    fn change(p: &mut Project, g: &mut Rng) {
        let seqs: Vec<Id> = p.sequences.keys().copied().collect();
        let s = seqs[g.below(seqs.len())];
        let q = p.sequences[&s].clone();
        let tracks: Vec<TrackRef> = q.tracks().cloned().collect();
        let t = tracks[g.below(tracks.len())].clone();
        let all: Vec<Id> = q.tracks().flat_map(|t| t.clips.iter().map(|c| c.id)).collect();
        let c = if all.is_empty() { 0 } else { all[g.below(all.len())] };
        let time = R.from_frame(g.below(1300) as i64);
        let d = R.from_frame(g.below(21) as i64 - 10);
        let on = g.below(2) == 0;
        let clip = |p: &mut Project, f: &dyn Fn(&mut Clip)| {
            if let Ok(c) = p.clip_mut(s, c) {
                f(c)
            }
        };
        match g.below(30) {
            0 => drop(split(p, s, time, &[], true)),
            1 => drop(trim(p, s, c, on, d, true, true)),
            2 => drop(trim(p, s, c, on, d, false, true)),
            3 => drop(remove_clips(p, s, &[c], on, true)),
            4 => drop(move_clips(p, s, &[c], d, g.below(3) as i32 - 1, PlaceMode::Overwrite, on, true)),
            5 => drop(slip(p, s, c, d, true)),
            6 => drop(insert_gap(p, s, time, R.from_frame(7))),
            7 => drop(close_gap(p, s, t.id, time)),
            8 => drop(add_track(p, s, t.kind, None, "")),
            9 => drop(remove_track(p, s, t.id)),
            10 => drop(move_track(p, s, t.id, g.below(3))),
            11 => drop(set_enabled(p, s, &[c], on)),
            12 => drop(add_marker(p, s, Marker { t: time, ..Default::default() })),
            13 => drop(duplicate_sequence(p, s, "copy")),
            14 => drop((seqs.len() > 2).then(|| p.sequences.remove(&s))),
            15 => drop(footage(p, 100 + g.below(900) as i64)),
            16 => p.media.values_mut().for_each(|m| Arc::make_mut(m).name.push('x')),
            17 => p.seq_mut(s).unwrap().name.push('y'),
            18 => clip(p, &|c| c.name.push('n')),
            19 => clip(p, &|c| drop(c.video.set_f(schemas::clip_video(), "opacity", 50.0))),
            20 => clip(p, &|c| c.fade_in = R.from_frame(3)),
            21 => drop(extract(p, s, time, time + R.from_frame(30), &[])),
            22 => drop(lift(p, s, time, time + R.from_frame(400), &[])),
            23 => drop(close_all_gaps(p, s, t.id)),
            // a track written anew with equal clips
            24 => p.track_mut(s, t.id).unwrap().clips.iter_mut().for_each(|c| *c = Arc::new(Clip::clone(c))),
            25 => drop(link(p, s, &[c, all.first().copied().unwrap_or(0)])),
            26 => p.active_sequence = s,
            27 => p.track_mut(s, t.id).unwrap().muted = on,
            28 => drop(slide(p, s, c, d, true)),
            _ => drop(set_transition(p, s, c, true, Some(Transition { dur: R.from_frame(4), ..Default::default() }))),
        }
    }
    #[test]
    fn says_the_same_as_the_plain_diff() {
        let mut told = 0;
        for seed in 1..=24u64 {
            let mut g = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
            let mut states = vec![Arc::new(world(1 + g.below(40)))];
            for _ in 0..60 {
                let mut p = Project::clone(states.last().unwrap());
                change(&mut p, &mut g);
                states.push(Arc::new(p));
            }
            let last = states.len() - 1;
            for i in 0..=last {
                // the next state, undo, several edits at once, unrelated states
                for j in [(i + 1).min(last), i.saturating_sub(1), (i + 7).min(last), g.below(last + 1), i] {
                    let (x, y) = (&states[i], &states[j]);
                    let (new, old) = (project(x, y).to_string(), reference::project(x, y).to_string());
                    assert_eq!(new, old, "seed {seed}, {i} -> {j}");
                    told += (new != "{}") as usize;
                }
            }
            // the same clips in other objects, as after loading a file
            let text = pn_model::serialize::project_bytes(&states[last], None).unwrap();
            let loaded = pn_model::serialize::project_from_str(&text, None).unwrap();
            for x in &states {
                assert_eq!(project(x, &loaded).to_string(), reference::project(x, &loaded).to_string());
            }
        }
        assert!(told > 3000, "the edits changed something: {told}");
    }
    /// cargo test --release -p pn-commands --lib diff::tests::timing -- --ignored --nocapture
    #[test]
    #[ignore = "timing: run alone, in release"]
    fn timing() {
        for n in [417, 4167] {
            let a = world(n);
            let s = *a.sequences.keys().next().unwrap();
            let t = a.sequences[&s].video[0].id;
            let (mut one, mut all) = (a.clone(), a.clone());
            Arc::make_mut(&mut one.track_mut(s, t).unwrap().clips[n / 2]).name.push('x');
            all.seq_mut(s).unwrap().tracks_mut().for_each(|t| Arc::make_mut(t).clips.iter_mut().for_each(|c| Arc::make_mut(c).start += R.from_frame(1)));
            let best = |f: &dyn Fn() -> Value| (0..15).map(|_| { let t = std::time::Instant::now(); std::hint::black_box(f()); t.elapsed() }).min().unwrap();
            for (what, b) in [("one clip", &one), ("every clip", &all)] {
                println!("{} clips, {what} changed: {:?} before, {:?} now", n * 12, best(&|| reference::project(&a, b)), best(&|| project(&a, b)));
            }
        }
    }
}
