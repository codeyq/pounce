//! Every two of judge 48b's forty-four things on a timeline of tracks , as two files and as steps that are taken back.
#![allow(dead_code)]
#[path = "judge48b_days.rs"]
mod days;
use pn_base::*;
use pn_model::*;
use serde_json::json;

const RATE: FrameRate = FrameRate::new(25, 1);
fn fr(t: Time) -> i64 {
    RATE.to_frame_round(t)
}
/// How much of the film is black.
fn black(p: &Project, s: Id) -> i64 {
    let l = &p.seq(s).unwrap().video[0].clips;
    l.windows(2).map(|w| fr(w[1].start - w[0].end())).sum::<i64>() + l.first().map_or(0, |c| fr(c.start))
}
/// Sound that is not in time with its picture.
fn bent(p: &Project, s: Id) -> Option<String> {
    let q = p.seq(s).unwrap();
    let plain = |c: &Clip| c.speed == 1.0 && !c.reverse && !c.freeze && c.remap.is_empty();
    let late = |x: &ClipRef, v: &ClipRef| x.link != 0 && x.link == v.link && x.media == v.media && plain(x) && plain(v) && x.start - x.src_in != v.start - v.src_in;
    let first = q.video.iter().flat_map(|t| &t.clips).find_map(|v| q.audio.iter().flat_map(|t| &t.clips).find(|x| late(x, v)).map(|x| format!("the sound of '{}' at {}, its picture at {}", v.name, fr(x.start), fr(v.start))));
    validate::validate(p).first().cloned().or(first)
}
#[derive(Debug, Default)]
struct Count {
    joined: usize,
    asked: usize,
    back: usize,
    refused: usize,
}
/// **Every two of the forty-four things on tracks**: where it is the same which of two was done first, it comes out as one after the other, and the first taken back leaves what the second makes; what is otherwise is so because
/// both did the same (then it is done once), or nothing says it. A hundred and fifty of these were wrong, and one in six was asked.
#[test]
fn every_two_things_on_tracks() {
    let k = days::film(false);
    let p = (*k.app.project()).clone();
    let s = k.s;
    let does = |who: &str, d: usize, shot: usize| {
        let Some((tool, a)) = days::DEEDS[d].1(&k, shot) else { return false };
        let at = k.app.engine.doc.position().1;
        k.run(who, tool, a).is_ok() && k.app.engine.doc.position().1 != at
    };
    let after = |l: &[(&str, usize, usize)]| {
        k.app.engine.doc.reset(p.clone());
        l.iter().all(|x| does(x.0, x.1, x.2)).then(|| (*k.app.project()).clone())
    };
    let (mut n, mut otherwise, mut bad) = (Count::default(), [0, 0], vec![]);
    for a in 0..days::DEEDS.len() {
        for b in 0..days::DEEDS.len() {
            for j in [1, 2, 3, 4, 6] {
                let (x, y) = (("person", a, 3), ("agent:t", b, j));
                let (Some(pa), Some(pb), Some(ba), Some(ab)) = (after(&[x]), after(&[y]), after(&[y, x]), after(&[x, y])) else { continue };
                let what = format!("{} (c3) / {} (c{j})", days::DEEDS[a].0, days::DEEDS[b].0);
                let free = days::view(&ab, s) == days::view(&ba, s);
                match k.run("person", "history", json!({"op": "undo", "actor": "person"})) {
                    Err(_) => n.refused += usize::from(free),
                    Ok(_) => {
                        n.back += usize::from(free);
                        let now = (*k.app.project()).clone();
                        bad.extend(bent(&now, s).filter(|_| bent(&ab, s).is_none()).map(|w| format!("{what}, taken back: {w}")));
                        if black(&pb, s) == 0 && black(&ab, s) == 0 && black(&now, s) != 0 {
                            bad.push(format!("{what}, taken back: {} frames of black", black(&now, s)))
                        }
                        if free && days::view(&now, s) != days::view(&pb, s) {
                            otherwise[0] += 1;
                            println!("{what}, taken back, is otherwise")
                        }
                    }
                }
                let j = ways::join(&p, &pa, &pb, &|_| None).unwrap();
                if !j.open.is_empty() {
                    n.asked += usize::from(free);
                    continue;
                }
                n.joined += usize::from(free);
                bad.extend(bent(&j.p, s).filter(|_| bent(&ab, s).is_none()).map(|w| format!("{what}: {w}")));
                if [&pa, &pb, &ab].iter().all(|p| black(p, s) == 0) && black(&j.p, s) != 0 {
                    bad.push(format!("{what}: {} frames of black", black(&j.p, s)))
                }
                if free && days::view(&j.p, s) != days::view(&ab, s) {
                    otherwise[1] += 1;
                    println!("{what} is otherwise")
                }
            }
        }
    }
    println!("{n:?}, otherwise {otherwise:?}");
    assert!(bad.is_empty(), "{} of them:\n{}", bad.len(), bad.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
    assert!(n.joined > 8000 && n.back > 8000 && n.asked < 250 && n.refused < 250 && otherwise[0] < 30 && otherwise[1] < 45, "{n:?} {otherwise:?}");
}
