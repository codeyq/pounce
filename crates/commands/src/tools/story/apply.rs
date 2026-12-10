//! A plan becomes a timeline: ordinary clips, with the reasons in their notes.
use super::*;
use pn_model::edit::{PlaceMode, SourceSpec};
use pn_story::plan::{Cut, Plan};

#[derive(Clone, Debug, Default)]
pub struct Look {
    pub name: String,
    /// Volume of the sound that was recorded with the pictures, dB; None = not used.
    pub nat: Option<f64>,
    /// How long one shot goes over into the next, seconds; 0 = it is cut.
    pub dissolve: f64,
}
/// Why a shot stands there, for the note of its clip.
pub fn note(c: &Cut) -> String {
    let mut s: Vec<String> = c.why.iter().map(|r| format!("{}: {}", r.what, r.text)).collect();
    if let Some(o) = c.others.first() {
        s.push(format!("next best: media:{} {} from {:.2} s", o.media, o.name, o.at));
    }
    s.join("\n")
}
/// What was said again stands beside what was chosen, as another take of the same place (take op=next): it comes in its own length when that is wanted.
fn takes(p: &mut Project, sid: Id, clip: Id, others: &[pn_story::plan::Other], sound: bool) -> Result<()> {
    for o in others.iter().filter(|o| o.secs > 0.0) {
        let Some(m) = p.media.get(&o.media).cloned() else { continue };
        let r = p.seq(sid).map(|s| s.rate).context("timeline")?;
        let at = m.info.video.first().filter(|v| v.rate.num > 0).map_or(r, |v| v.rate).snap(Time::from_secs(o.at.max(0.0)));
        let end = Time((at + Time::from_secs(o.secs)).0.min(m.info.duration.0));
        if end <= at {
            continue;
        }
        let of_sound = p.seq(sid).is_some_and(|s| s.audio.iter().any(|t| t.clips.iter().any(|c| c.id == clip)));
        let s = SourceSpec { media: o.media, src_in: Some(at), src_out: Some(end), want_video: !of_sound, want_audio: sound || of_sound, ..Default::default() };
        let k = ed::add_take(p, sid, clip, &s, sound || of_sound).with_context(|| format!("another take from {} at {:.2} s", m.name, o.at))?;
        ed::rate_take(p, sid, clip, k, None, Some(&o.text))?;
    }
    Ok(())
}
/// The part of a photo that fills the frame when it comes and when it goes: the middle of that part, in widths and heights of the frame from its middle, and how much it is
/// enlarged. `pic`, `frame`: their shapes; `eye`: where one looks first; `secs`: how long it stands; `n`: which one of the film it is.
fn over(pic: f64, frame: f64, eye: [f32; 2], face: f32, secs: f64, n: usize) -> [([f64; 2], f64); 2] {
    // the photo is as large as the frame, or larger
    let size = if pic > frame { [pic / frame, 1.0] } else { [1.0, frame / pic] };
    let room = |z: f64| size.map(|s| ((s - 1.0 / z) * 0.5).max(0.0));
    let look = [0, 1].map(|k| (eye[k] as f64 - 0.5) * size[k]);
    let near = |to: [f64; 2], z: f64| { let r = room(z); [0, 1].map(|k| to[k].clamp(-r[k], r[k])) };
    // what is much longer than the frame is gone along, towards what one looks at
    let k = (size[1] > size[0]) as usize;
    if size[k] > 1.35 {
        let (z, end) = (1.02, near(look, 1.02));
        let way = (0.07 * secs).min(room(z)[k] * 1.2).min(0.45);
        let mut from = end;
        from[k] += if end[k] > 0.0 { -way } else { way };
        return [(near(from, z), z), (end, z)];
    }
    let z = 1.0 + (0.022 * secs).clamp(0.05, 0.14);
    let wide = (near(look, 1.0), 1.0);
    let close = (near([0, 1].map(|k| wide.0[k] + (look[k] - wide.0[k]) * 0.6), z), z);
    // (to a face rather than away from it)
    if n % 2 == 0 || face > 0.12 && n % 4 != 3 { [wide, close] } else { [close, wide] }
}
/// Photos of the film fill the frame and move slowly. `of`: clips and their media.
pub fn moves(p: &mut Project, sid: Id, of: &[(Id, Id)]) -> Result<()> {
    let sc = schemas::clip_video();
    let (rate, w, h) = p.seq(sid).map(|s| (s.rate, s.width.max(1) as f64, s.height.max(1) as f64)).context("timeline")?;
    for (n, (id, media)) in of.iter().enumerate() {
        let facts = known(p, *media);
        let (eye, face) = facts.as_ref().and_then(|f| f.shots.first()?.samples.first().map(|s| (s.eye, s.face))).unwrap_or(([0.5, 0.5], 0.0));
        let Some(m) = p.media.get(media) else { continue };
        let v = m.info.video.first().context("no picture")?;
        let pic = facts.as_ref().map_or(v.width.max(1) as f64 / v.height.max(1) as f64, |f| f.aspect);
        let c = p.clip_mut(sid, *id)?;
        let (t0, t1) = (c.key_origin, c.key_origin + (c.dur - rate.frame_dur()).max(Time::ZERO));
        // one that was cropped or straightened is as large as that asks for, and comes nearer
        let own = ["crop", "rotation", "pitch", "yaw", "anchor", "flip_h", "flip_v", "zoom"].iter().any(|k| !c.video.is_default(k));
        let base = c.video.v2(sc, schemas::cv::ZOOM, t0);
        let (zx, zy) = (base.x as f64, base.y as f64);
        let ends = if own {
            [([0.0; 2], 1.0), ([0.0; 2], 1.06)]
        } else {
            c.video.set_json(sc, "fit", &json!("fill"), None)?;
            over(pic, w / h, eye, face, c.dur.secs(), n)
        };
        let at = |x: &([f64; 2], f64)| ([(-x.0[0] * w * x.1) as f32, (-x.0[1] * h * x.1) as f32, 0.0, 0.0], [(zx * x.1) as f32, (zy * x.1) as f32, 0.0, 0.0]);
        let (a, b) = (at(&ends[0]), at(&ends[1]));
        if t1 > t0 {
            if !own {
                c.video.set_keys(sc, "position", vec![Keyframe::vec(t0, a.0), Keyframe::vec(t1, b.0)])?;
            }
            c.video.set_keys(sc, "zoom", vec![Keyframe::vec(t0, a.1), Keyframe::vec(t1, b.1)])?;
        }
    }
    Ok(())
}
/// Makes the timeline; returns its id and the picture clips by cut.
pub fn timeline(p: &mut Project, plan: &Plan, o: &Look) -> Result<(Id, Vec<Id>)> {
    let bad = plan.problems();
    ensure!(bad.is_empty(), "the plan cannot be applied: {}", bad.iter().take(5).cloned().collect::<Vec<_>>().join("; "));
    ensure!(!plan.cuts.is_empty() || !plan.beds.is_empty(), "the plan is empty");
    let r = plan.rate;
    let top = plan.cuts.iter().map(|c| c.track).max().unwrap_or(1) as usize;
    let videos = top + (!plan.titles.is_empty()) as usize;
    let sid = ed::new_sequence(p, &o.name, r, plan.size[0], plan.size[1], videos, 2)?;
    let tracks: Vec<Id> = p.seq(sid).map(|s| s.video.iter().chain(&s.audio).map(|t| t.id).collect()).unwrap_or_default();
    let (a1, a2) = (tracks[videos], tracks[videos + 1]);
    let t = |f: i64| r.from_frame(f);
    let mut clips = vec![];
    for (i, c) in plan.cuts.iter().enumerate() {
        let m = p.media.get(&c.media).cloned().with_context(|| format!("cuts[{i}]: no media:{}", c.media))?;
        let v = m.info.video.first().with_context(|| format!("cuts[{i}]: {} has no picture", m.name))?;
        let at = if v.rate.num > 0 { v.rate.snap(Time::from_secs(c.at)) } else { Time::from_secs(c.at) };
        // rounding to the grid of the timeline must not run past the end of the source
        let long = if v.duration.0 > 0 { v.duration } else { m.info.duration };
        let room = (long - t(c.frames)).max(Time::ZERO);
        let at = at.min(if v.rate.num > 0 { v.rate.snap_down(room) } else { room });
        // (what is longer than its source ends with it)
        let frames = c.frames.min(r.to_frame(long - at)).max(1);
        let sound = o.nat.is_some() && c.sound && m.info.has_audio();
        let s = SourceSpec { media: c.media, src_in: Some(at), want_video: true, want_audio: sound, ..Default::default() };
        let got = ed::place(p, sid, &s, PlaceMode::Overwrite, t(c.start), Some(tracks[c.track as usize - 1]), Some(a1), Some(t(frames))).with_context(|| format!("cuts[{i}] {} from {:.2} s", m.name, c.at))?;
        let id = *got.video.first().with_context(|| format!("cuts[{i}]: nothing was placed"))?;
        let (va, sa) = (v.width.max(1) as f64 / v.height.max(1) as f64, plan.size[0] as f64 / plan.size[1].max(1) as f64);
        let k = p.clip_mut(sid, id)?;
        k.note = note(c);
        // other shapes fill the frame: no bars in a montage
        if (va / sa).ln().abs() > 0.05 {
            k.video.set_json(schemas::clip_video(), "fit", &json!("fill"), None)?;
        }
        for x in got.audio {
            let k = p.clip_mut(sid, x)?;
            k.audio.set_json(schemas::clip_audio(), "volume", &json!(o.nat.unwrap_or(0.0)), None)?;
        }
        takes(p, sid, id, &c.others, sound)?;
        clips.push(id);
    }
    let voice = plan.beds.iter().any(|b| b.role == "voice") || plan.cuts.iter().any(|c| c.sound);
    for (i, b) in plan.beds.iter().enumerate() {
        let m = p.media.get(&b.media).cloned().with_context(|| format!("beds[{i}]: no media:{}", b.media))?;
        let long = m.info.audio.first().map_or(m.info.duration, |x| x.duration);
        let frames = if long.0 > 0 { b.frames.min(r.to_frame(long - Time::from_secs(b.at))).max(1) } else { b.frames };
        let track = if b.role == "voice" { a1 } else { a2 };
        let s = SourceSpec { media: b.media, src_in: Some(Time::from_secs(b.at)), want_video: false, want_audio: true, ..Default::default() };
        let got = ed::place(p, sid, &s, PlaceMode::Overwrite, t(b.start), None, Some(track), Some(t(frames))).with_context(|| format!("beds[{i}] {}", m.name))?;
        for x in got.audio {
            p.clip_mut(sid, x)?.fade_out = t(b.fade_out.clamp(0, frames));
            takes(p, sid, x, &b.others, true)?;
        }
        if b.role == "music" && voice {
            // music under speech
            let tr = p.track_mut(sid, a2)?;
            for (k, v) in [("duck_on", json!(true)), ("duck_amount", json!(12))] {
                tr.audio.set_json(schemas::track_audio(), k, &v, None)?;
            }
            pn_model::duck::set_source(&mut tr.audio, Some(a1));
        }
    }
    for w in &plan.titles {
        let preset = if schemas::TITLE_PRESETS.iter().any(|t| t.id == w.preset) { w.preset.clone() } else { "basic".into() };
        let s = SourceSpec { kind: ClipKind::Title, generator: preset, ..Default::default() };
        let got = ed::place(p, sid, &s, PlaceMode::Overwrite, t(w.start), Some(tracks[videos - 1]), None, Some(t(w.frames)))?;
        for x in got.video {
            p.clip_mut(sid, x)?.gen_params.set_text("text", &w.text);
        }
    }
    for n in &plan.markers {
        ed::add_marker(p, sid, Marker { t: t(n.start), name: n.name.clone(), note: n.text.clone(), color: LabelColor::Teal, ..Default::default() })?;
    }
    p.active_sequence = sid;
    Ok((sid, clips))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Whatever the shapes, where one looks and how long it stands: the photo covers the frame from the first frame to the last, and moves, but not fast.
    #[test]
    fn a_photo_covers_the_frame() {
        for pic in [0.4, 0.5625, 0.6667, 0.75, 1.0, 1.333, 1.5, 1.778, 2.35, 4.0] {
            for frame in [0.5625, 1.0, 1.778, 2.39] {
                for (n, eye) in [[0.5, 0.5], [0.0, 0.0], [1.0, 0.3], [0.2, 1.0]].into_iter().enumerate() {
                    for secs in [0.5, 2.0, 7.0, 20.0] {
                        let e = over(pic, frame, eye, 0.0, secs, n);
                        let size = if pic > frame { [pic / frame, 1.0] } else { [1.0, frame / pic] };
                        for f in 0..=10 {
                            // (both go straight)
                            let t = f as f64 / 10.0;
                            let z = e[0].1 + (e[1].1 - e[0].1) * t;
                            for k in 0..2 {
                                let pos = -e[0].0[k] * e[0].1 * (1.0 - t) - e[1].0[k] * e[1].1 * t;
                                assert!(pos.abs() <= (size[k] * z - 1.0) * 0.5 + 1e-9, "{pic} in {frame}, {eye:?}, {secs} s: {e:?}")
                            }
                        }
                        let way = (0..2).map(|k| (e[1].0[k] - e[0].0[k]).powi(2)).sum::<f64>().sqrt();
                        assert!(way > 0.0 || e[0].1 != e[1].1, "it stands still: {e:?}");
                        assert!(way <= 0.46 && (secs > 6.0 || way <= 0.08 * secs + 0.05), "{way} in {secs} s");
                    }
                }
            }
        }
    }
}
