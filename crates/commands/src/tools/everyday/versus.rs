use super::*;
use std::collections::HashSet;

pub(super) fn tool() -> D {
    D { name: "timeline_compare", title: "Compare timelines", zh: "比较时间线", core: false, ro: true, destr: false, idem: true, ops: &[],
        desc: "What is different between two timelines of the project, such as two versions of a cut: clips that are only in one, that were moved to another time or track, that use another part of their source, and that look or sound different (grade, effects, parameters, speed). a: the older, b: the newer (default: the active one). Clips are found again by what they show, not by their ids. summary counts; rows name every clip with its place in both.",
        schema: || req(obj(json!({"a": st("Timeline id or name."), "b": st("Timeline id or name; default: the active one."), "tracks": strs("Only these tracks: V1, A1..."), "limit": int("Most rows (default 300).")})), &["a"]), run }
}
fn seq_of(app: &App, v: Option<&Value>) -> Result<SequenceRef> {
    app.seq(&Args::new(v.map_or(json!({}), |v| json!({"timeline": v})))?)
}
/// What a clip shows, without its place.
fn same_source(a: &Clip, b: &Clip) -> bool {
    (a.kind, a.media, a.sequence, a.stream, a.angle, &a.generator) == (b.kind, b.media, b.sequence, b.stream, b.angle, &b.generator)
}
fn overlap(a: &Clip, b: &Clip) -> Time {
    let ((x, y), (u, v)) = (a.source_range(), b.source_range());
    y.min(v) - x.max(u)
}
struct Item {
    kind: TrackKind,
    track: String,
    clip: ClipRef,
}
fn items(s: &Sequence, only: &HashSet<String>) -> Vec<Item> {
    s.tracks().filter(|t| only.is_empty() || only.contains(&s.track_label(t.id))).flat_map(|t| t.clips.iter().map(move |c| Item { kind: t.kind, track: s.track_label(t.id), clip: c.clone() })).collect()
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let (x, y) = (seq_of(app, a.get("a"))?, seq_of(app, a.get("b"))?);
    ensure!(x.id != y.id, "a and b are the same timeline");
    let only: HashSet<String> = a.strings("tracks").into_iter().map(|t| t.trim().to_uppercase()).collect();
    let there: Vec<String> = [&x, &y].iter().flat_map(|s| s.tracks().map(|t| s.track_label(t.id)).collect::<Vec<_>>()).collect();
    if let Some(t) = a.strings("tracks").iter().find(|t| !there.contains(&t.trim().to_uppercase())) {
        bail!("no track {t} in '{}' or '{}': the first has {}, the other {}", x.name, y.name, x.tracks().map(|t| x.track_label(t.id)).collect::<Vec<_>>().join(", "), y.tracks().map(|t| y.track_label(t.id)).collect::<Vec<_>>().join(", "))
    }
    let (ia, ib) = (items(&x, &only), items(&y, &only));
    let mut pair: Vec<Option<usize>> = vec![None; ia.len()];
    let mut taken = vec![false; ib.len()];
    // from the most certain to the least: same place and range, same range, a part of it nearest in time
    for pass in 0..4 {
        for (i, p) in ia.iter().enumerate() {
            if pair[i].is_some() {
                continue;
            }
            let hit = ib
                .iter()
                .enumerate()
                .filter(|(j, q)| {
                    let (c, d) = (&p.clip, &q.clip);
                    !taken[*j] && p.kind == q.kind && same_source(c, d) && match pass {
                        0 => (c.start, c.dur, c.src_in, &p.track) == (d.start, d.dur, d.src_in, &q.track),
                        1 => (c.dur, c.src_in) == (d.dur, d.src_in),
                        2 => c.has_source() && overlap(c, d).0 > 0 && p.track == q.track,
                        _ => if c.has_source() { overlap(c, d).0 > 0 } else { p.track == q.track && (c.start == d.start || c.name == d.name) },
                    }
                })
                .min_by_key(|(_, q)| ((q.clip.start - p.clip.start).abs(), q.track != p.track));
            if let Some((j, _)) = hit {
                (pair[i], taken[j]) = (Some(j), true)
            }
        }
    }
    let f = |s: &Sequence, t: Time| s.rate.to_frame_round(t);
    let place = |s: &Sequence, i: &Item| json!({"clip": cid(i.clip.id), "track": i.track, "from_f": f(s, i.clip.start), "to_f": f(s, i.clip.end()), "tc": tc(s, i.clip.start)});
    let mut n = std::collections::BTreeMap::new();
    let mut rows: Vec<(Time, Value)> = vec![];
    let mut count = |k: &'static str| *n.entry(k).or_insert(0usize) += 1;
    for (i, p) in ia.iter().enumerate() {
        match pair[i] {
            None => {
                count("removed");
                rows.push((p.clip.start, json!({"change": ["removed"], "name": p.clip.name, "a": place(&x, p)})))
            }
            Some(j) => {
                let q = &ib[j];
                let (c, d) = (&p.clip, &q.clip);
                let mut what = vec![];
                if p.track != q.track {
                    what.push("track")
                }
                if c.start != d.start && x.rate == y.rate || x.rate != y.rate && (c.start - d.start).abs() > y.rate.frame_dur() {
                    what.push("moved")
                }
                if c.has_source() && c.source_range() != d.source_range() || c.dur != d.dur && x.rate == y.rate {
                    what.push("trimmed")
                }
                // the rest in words, without what is identity and place
                let plain = |c: &Clip| {
                    let mut k = Clip { id: 0, link: 0, start: Time::ZERO, dur: Time::SECOND, src_in: Time::ZERO, key_origin: Time::ZERO, ..c.clone() };
                    k.fx.iter_mut().chain(&mut k.afx).for_each(|e| e.id = 0);
                    k.markers.iter_mut().for_each(|m| m.id = 0);
                    for g in k.grade.iter_mut().chain(&mut k.versions) {
                        let g = Arc::make_mut(g);
                        let ids: Vec<Id> = g.nodes.iter().map(|n| n.id).collect();
                        let to = |i: Id| ids.iter().position(|x| *x == i).map_or(0, |i| i as Id + 1);
                        g.output = to(g.output);
                        for n in &mut g.nodes {
                            (n.id, n.key_in) = (to(n.id), to(n.key_in));
                            n.inputs.iter_mut().for_each(|i| *i = to(*i));
                            n.windows.iter_mut().for_each(|w| w.id = 0);
                        }
                    }
                    k
                };
                let words = crate::words::clip(&plain(c), &plain(d), y.rate);
                if !words.is_empty() {
                    what.push("look")
                }
                if what.is_empty() {
                    count("same");
                    continue;
                }
                what.iter().for_each(|w| count(w));
                let mut o = json!({"change": what, "name": d.name, "a": place(&x, p), "b": place(&y, q)});
                if what.contains(&"trimmed") && c.has_source() {
                    let r = |c: &Clip| { let (a, b) = c.source_range(); json!([(a.secs() * 1e6).round() / 1e6, (b.secs() * 1e6).round() / 1e6]) };
                    o["source_s"] = json!({"a": r(c), "b": r(d)})
                }
                if !words.is_empty() {
                    o["words"] = json!(words)
                }
                rows.push((d.start, o))
            }
        }
    }
    for (j, q) in ib.iter().enumerate().filter(|(j, _)| !taken[*j]) {
        let _ = j;
        count("added");
        rows.push((q.clip.start, json!({"change": ["added"], "name": q.clip.name, "b": place(&y, q)})))
    }
    rows.sort_by_key(|r| r.0);
    let limit = a.i64("limit").unwrap_or(300) as usize;
    let total = rows.len();
    let t = |s: &Sequence| json!({"timeline": format!("timeline:{}", s.id), "name": s.name, "frames": s.frame_count()});
    let mut o = json!({"a": t(&x), "b": t(&y), "summary": n, "rows": rows.into_iter().take(limit).map(|r| r.1).collect::<Vec<_>>()});
    if total > limit {
        o["truncated"] = json!(format!("{limit} of {total} rows; raise limit"))
    }
    Ok(o.into())
}
