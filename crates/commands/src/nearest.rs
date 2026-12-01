//! Insert at the nearest cut: the place where nothing has to be split.
use pn_base::*;
use pn_model::*;

/// The cut nearest to `at` at which an insertion splits nothing on the given tracks: their clip edges, the start and the end of the timeline.
/// Of two that are equally near the earlier one. Pictures begin with a frame: sound that ends between two has its cut at the frame beside it
/// that splits nothing.
pub fn cut(seq: &Sequence, at: Time, tracks: &[Id]) -> Time {
    let own: Vec<&TrackRef> = seq.tracks().filter(|t| tracks.contains(&t.id)).collect();
    let frame = seq.rate.frame_dur();
    // the clips of a track lie one behind the other: the last one that begins before a time is the only one that can lie over it
    let inside = |t: Time| own.iter().any(|tr| tr.clips[..tr.clips.partition_point(|c| c.start < t)].last().is_some_and(|c| c.end() > t));
    let before = |t: Time| own.iter().filter_map(|tr| tr.clips[..tr.clips.partition_point(|c| c.start < t)].last().map(|c| if c.end() < t { c.end() } else { c.start })).max();
    let after = |t: Time| own.iter().filter_map(|tr| tr.clips.get(tr.clips.partition_point(|c| c.end() <= t)).map(|c| if c.start > t { c.start } else { c.end() })).min();
    let frames = |t: Time| {
        let a = seq.rate.snap_down(t);
        (a, if a == t { a } else { a + frame })
    };
    let (mut l, mut t) = (Time::ZERO, at + frame);
    while let Some(e) = before(t) {
        let (a, b) = frames(e);
        if let Some(x) = [b, a].into_iter().find(|x| *x <= at && !inside(*x)) {
            l = x;
            break;
        }
        t = e;
    }
    let (mut r, mut t) = (None, at - frame);
    while let Some(e) = after(t) {
        let (a, b) = frames(e);
        r = [a, b].into_iter().find(|x| *x >= at && !inside(*x));
        if r.is_some() {
            break;
        }
        t = e;
    }
    r.filter(|r| *r - at < at - l).unwrap_or(l)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;
    #[test]
    fn nothing_is_split_and_the_nearest_is_chosen() {
        let app = App::new(Engine::new());
        let c = |t: &str, a: Value| app.call(&Ctx::none(), t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json;
        c("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 64]}));
        for d in [50, 30, 80, 40] {
            c("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": format!("{d}f")}, "mode": "append", "track": "V1"}));
        }
        // a title that spans two cuts on another track
        c("place", json!({"source": {"kind": "title", "preset": "basic", "text": "x", "duration": "100f"}, "mode": "overwrite", "at": "20f", "track": "V2"}));
        let cuts = [0i64, 50, 80, 160, 200];
        for at in [0i64, 10, 24, 25, 26, 49, 64, 65, 66, 100, 119, 120, 121, 180, 199, 400] {
            let s = app.project().active().unwrap().clone();
            let v1 = s.video[0].id;
            let got = s.rate.to_frame_round(cut(&s, s.rate.from_frame(at), &[v1]));
            let best = cuts.iter().map(|c| (c - at).abs()).min().unwrap();
            assert_eq!((got - at).abs(), best, "at {at}: {got}");
            let before: usize = s.tracks().map(|t| t.clips.len()).sum();
            let o = c("place", json!({"source": {"kind": "generator", "generator": "grid", "duration": "10f"}, "mode": "nearest_insert", "at": format!("{at}f"), "track": "V1"}));
            assert_eq!(o["target_cut"]["f"].as_i64(), Some(got), "{o}");
            let after = app.project().active().unwrap().clone();
            assert_eq!(after.tracks().map(|t| t.clips.len()).sum::<usize>(), before + 1, "at {at}: one clip more, none was split");
            assert!(app.engine.doc.undo());
        }
        // a dry run says where it would go
        let o = c("place", json!({"source": {"kind": "generator", "generator": "grid", "duration": "10f"}, "mode": "nearest_insert", "at": "70f", "track": "V1", "dry_run": true}));
        assert_eq!(o["target_cut"]["f"], 80);
    }
}
