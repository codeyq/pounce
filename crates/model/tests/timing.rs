//! Edit latency on a 5,000-clip timeline, through `Document` as the interface uses it. Budgets: 3 ms per edit, 0.2 ms per undo.
//! tools/perf/guard bench -- cargo test -p pn-model --release --test timing -- --ignored --nocapture --test-threads 1
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use std::time::Instant;

const PAIRS: usize = 1250;
/// Two layers of 1,250 linked A/V pairs; a third of the pictures are graded, keyed and carry an effect.
fn big() -> (Document, Id, Vec<(Id, Id)>) {
    let r = FrameRate::new(30000, 1001);
    let mut g = Rig::new(r);
    g.p.next_id = 1_000_000;
    let (s, m) = (g.s, footage(&mut g.p, r, 1_000_000, 1));
    let mut pairs = vec![];
    for layer in [("V1", "A1"), ("V2", "A2")] {
        let (v, a) = (g.tid(layer.0), g.tid(layer.1));
        let mut q = Project::clone(&g.p);
        let seq = q.seq_mut(s).unwrap();
        for i in 0..PAIRS {
            let (id, at) = (10_000 + (pairs.len() as u64) * 4, r.from_frame(i as i64 * 50));
            let mut c = Clip { id, link: id + 2, media: m, name: format!("A001_C{i:03}_1125AB.mov"), start: at, dur: r.from_frame(50), src_in: r.from_frame(1000 + i as i64 * 70), ..Default::default() };
            seq.track_mut(a).unwrap().clips.push(std::sync::Arc::new(Clip { id: id + 1, ..c.clone() }));
            if i % 3 == 0 {
                c.video.set_f(schemas::clip_video(), "opacity", 80.0).unwrap();
                c.video.add_key(schemas::clip_video(), "position", Keyframe::vec(at, [1.0, 2.0, 0.0, 0.0])).unwrap();
                c.fx.push(Effect::new(id + 3, "glow"));
                c.grade = Some(std::sync::Arc::new(Grade { nodes: vec![Node { id: 700_000 + id, ..Default::default() }], output: 700_000 + id, ..Default::default() }));
            }
            seq.track_mut(v).unwrap().clips.push(std::sync::Arc::new(c));
            pairs.push((id, id + 1));
        }
        g.p = q;
    }
    g.ok();
    (Document::new(g.p), s, pairs)
}
#[test]
#[ignore = "timing: run alone on an idle machine"]
fn five_thousand_clips() {
    let (d, s, pairs) = big();
    let r = FrameRate::new(30000, 1001);
    let f = |n: i64| r.from_frame(n);
    let m = d.snapshot().media.keys().copied().max().unwrap();
    let src = range(m, r, 0, 30);
    let all: Vec<Id> = pairs.iter().map(|p| p.0).collect();
    let mid = PAIRS as i64 / 2 * 50;
    type Op<'a> = (&'a str, f64, Box<dyn Fn(&mut Project, usize) -> Result<()> + 'a>);
    let ops: Vec<Op> = vec![
        ("split all tracks", 3.0, Box::new(|p, i| split(p, s, f(mid + 1 + i as i64 % 40), &[], true).map(drop))),
        ("split one pair", 3.0, Box::new(|p, i| split_clip(p, s, pairs[i].0, f(i as i64 * 50 + 20), true).map(drop))),
        ("move a pair (overwrite)", 3.0, Box::new(|p, i| move_clips(p, s, &[pairs[600 + i].0], f(7), 0, PlaceMode::Overwrite, false, true).map(drop))),
        ("move a pair (insert)", 3.0, Box::new(|p, i| move_clips(p, s, &[pairs[i].0], f(2000), 0, PlaceMode::Insert, false, true).map(drop))),
        ("trim a pair", 3.0, Box::new(|p, i| trim(p, s, pairs[600 + i].0, false, f(-5), false, true).map(drop))),
        ("ripple trim at the start", 3.0, Box::new(|p, i| trim(p, s, pairs[0].0, false, f(-1 - i as i64 % 20), true, true).map(drop))),
        ("ripple trim at the end", 3.0, Box::new(|p, i| trim(p, s, pairs[1200].0, false, f(1 + i as i64 % 20), true, true).map(drop))),
        ("ripple delete at the start", 3.0, Box::new(|p, i| remove_clips(p, s, &[pairs[i].0], true, true))),
        ("insert in the middle", 3.0, Box::new(|p, i| place(p, s, &src, PlaceMode::Insert, f(mid + i as i64), None, None, None).map(drop))),
        ("insert at the start", 3.0, Box::new(|p, i| place(p, s, &src, PlaceMode::Insert, f(i as i64), None, None, None).map(drop))),
        ("overwrite", 3.0, Box::new(|p, i| place(p, s, &src, PlaceMode::Overwrite, f(mid + i as i64), None, None, None).map(drop))),
        ("roll", 3.0, Box::new(|p, i| roll(p, s, pairs[500 + i].0, pairs[501 + i].0, f(3), true).map(drop))),
        ("slip", 3.0, Box::new(|p, i| slip(p, s, pairs[500 + i].0, f(3), true).map(drop))),
        ("speed with ripple", 3.0, Box::new(|p, i| set_speed(p, s, pairs[500 + i].0, 2.0, false, true, false, true))),
        ("opacity (slider drag)", 3.0, Box::new(|p, i| set_param(p, s, pairs[500 + i].0, |x| x.set_f(schemas::clip_video(), "opacity", i as f32)))),
        ("ripple delete every second pair", 30.0, Box::new(|p, _| remove_clips(p, s, &pairs.iter().step_by(2).map(|x| x.0).collect::<Vec<_>>(), true, true))),
        ("move everything", 30.0, Box::new(|p, _| move_clips(p, s, &all, f(1), 0, PlaceMode::Overwrite, false, true).map(drop))),
        ("validate", 30.0, Box::new(|p, _| { assert!(pn_model::validate::validate(p).is_empty()); p.name = "x".into(); Ok(()) })),
    ];
    let (mut undo, mut over) = (vec![], vec![]);
    let stat = |v: &mut Vec<f64>| { v.sort_by(f64::total_cmp); (v[v.len() / 2], v[v.len() * 95 / 100], v[v.len() - 1]) };
    println!("{:34} {:>9} {:>9} {:>9}", "5,000 clips, ms", "median", "p95", "max");
    for (name, budget, op) in &ops {
        let n = if *budget > 10.0 { 15 } else { 60 };
        let mut v = vec![];
        for i in 0..n {
            let t = Instant::now();
            d.edit(name, "", |p| op(p, i)).unwrap();
            v.push(t.elapsed().as_secs_f64() * 1e3);
            let t = Instant::now();
            assert!(d.undo());
            undo.push(t.elapsed().as_secs_f64() * 1e3);
        }
        let (a, b, c) = stat(&mut v);
        println!("{name:34} {a:9.3} {b:9.3} {c:9.3}");
        if a > *budget { over.push(format!("{name}: {a:.3} ms")) }
    }
    let (a, b, c) = stat(&mut undo);
    println!("{:34} {a:9.4} {b:9.4} {c:9.4}", "undo");
    if a > 0.2 { over.push(format!("undo: {a:.3} ms")) }
    assert!(over.is_empty(), "over budget: {over:?}");
}
/// Opening reads a file once: hardly more than its bare parse. Budget 30 ms for 5,000 clips (gate `model.load.5k`).
#[test]
#[ignore = "timing: run alone on an idle machine"]
fn opening() {
    use pn_model::serialize::*;
    let (d, _, pairs) = big();
    let text = project_bytes(&d.snapshot(), None).unwrap();
    let odd = text.replacen(&format!("\"id\": {},", pairs[700].0), &format!("\"id\": {}, \"shimmer\": [1, null],", pairs[700].0), 1);
    let best = |f: &dyn Fn()| {
        (0..15).map(|_| { let t = Instant::now(); f(); t.elapsed().as_secs_f64() * 1e3 }).fold(f64::MAX, f64::min)
    };
    let parse = best(&|| drop(serde_json::from_str::<Project>(&text).unwrap()));
    let open = best(&|| drop(project_from_str(&text, None).unwrap()));
    let close = best(&|| drop(project_from_str(&odd, None).unwrap()));
    println!("{} KB: parse {parse:.1} ms, open {open:.1} ms, with something unknown in it {close:.1} ms", text.len() >> 10);
    assert!(!project_from_str(&odd, None).unwrap().foreign.is_empty());
    assert!(open < 30.0 && open < parse * 1.6 + 2.0, "opening takes {open:.1} ms");
    assert!(close < 60.0 && close < parse * 8.0, "{close:.1} ms");
}
/// What changed among 5,000 clips: one edited clip, a ripple of everything, nothing.
#[test]
#[ignore = "timing: run alone on an idle machine"]
fn changes() {
    let (d, s, pairs) = big();
    let vs = schemas::clip_video();
    let old = d.snapshot();
    d.edit("a", "", |p| set_param(p, s, pairs[700].0, |x| x.set_f(vs, "opacity", 50.0))).unwrap();
    let one = d.snapshot();
    let r = FrameRate::new(30000, 1001);
    d.edit("b", "", |p| trim(p, s, pairs[0].0, false, r.from_frame(-5), true, true)).unwrap();
    let all = d.snapshot();
    let time = |a: &ProjectRef, b: &ProjectRef| {
        let mut v: Vec<f64> = (0..51).map(|_| { let t = Instant::now(); std::hint::black_box(a.sequences[&s].changes_since(&b.sequences[&s])); t.elapsed().as_secs_f64() * 1e6 }).collect();
        v.sort_by(f64::total_cmp);
        v[25]
    };
    let n = |a: &ProjectRef, b: &ProjectRef| a.sequences[&s].changes_since(&b.sequences[&s]).changed.len();
    println!("changes: one clip {:.1} us, {} rippled {:.0} us, none {:.2} us", time(&one, &old), n(&all, &one), time(&all, &one), time(&all, &all));
    assert_eq!(n(&one, &old), 1);
    assert!(time(&one, &old) < 100.0 && time(&all, &one) < 2000.0);
}
