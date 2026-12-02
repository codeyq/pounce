//! Sound may lie between frames (an import, a multicam of two devices): what it does to ripples, links and nests never puts a picture between
//! two frames.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;

const BIT: Time = Time(5_000_000);
/// Picture and linked sound [0, 48), [48, 96) and [120, 168) on V1 and A1.
fn rig() -> (Rig, [(Id, Id); 3]) {
    let mut g = Rig::new(R24);
    let v = [g.put(0, 100, 148), g.put(48, 300, 348), g.put(120, 500, 548)];
    (g, v)
}
fn later(g: &mut Rig, c: Id, by: Time) {
    let s = g.s;
    g.p.clip_mut(s, c).unwrap().start += by;
    g.ok();
}
fn longer(g: &mut Rig, c: Id, by: Time) {
    let s = g.s;
    g.p.clip_mut(s, c).unwrap().dur += by;
    g.ok();
}
fn start(g: &Rig, c: Id) -> Time {
    g.c(c).start
}
#[test]
fn sound_between_frames_is_removed_with_ripple() {
    let (mut g, v) = rig();
    let s = g.s;
    remove_clips(&mut g.p, s, &[v[1].0], false, false).unwrap();
    longer(&mut g, v[1].1, -BIT);
    remove_clips(&mut g.p, s, &[v[1].1], true, false).unwrap();
    g.ok();
    // 47 whole frames became free
    assert_eq!((start(&g, v[2].0), start(&g, v[2].1)), (g.f(73), g.f(73)), "{}", g.show());
}
#[test]
fn gaps_beside_sound_between_frames_close_by_whole_frames() {
    for all in [false, true] {
        let (mut g, v) = rig();
        let (s, a1) = (g.s, g.tid("A1"));
        later(&mut g, v[1].1, BIT);
        if all {
            close_all_gaps(&mut g.p, s, a1).unwrap();
        } else {
            let t = g.f(110);
            close_gap(&mut g.p, s, a1, t).unwrap();
        }
        g.ok();
        // 23 whole frames lie between the two sounds
        assert_eq!((start(&g, v[2].0), start(&g, v[2].1)), (g.f(97), g.f(97)), "{}", g.show());
    }
}
#[test]
fn sound_between_frames_is_moved_by_inserting() {
    let (mut g, v) = rig();
    let s = g.s;
    later(&mut g, v[2].1, -BIT);
    // the sound begins first: time opens at the frame it begins in
    let back = -g.f(96);
    move_clips(&mut g.p, s, &[v[2].0, v[2].1], back, 0, PlaceMode::Insert, false, true).unwrap();
    g.ok();
    assert_eq!(start(&g, v[2].0) - start(&g, v[2].1), BIT, "{}", g.show());
}
#[test]
fn sound_between_frames_is_replaced_with_ripple() {
    for frames in [100, 20] {
        let (mut g, v) = rig();
        let (s, a1, t) = (g.s, g.tid("A1"), g.f(60));
        remove_clips(&mut g.p, s, &[v[1].0], false, false).unwrap();
        longer(&mut g, v[1].1, -BIT);
        let src = SourceSpec { want_video: false, ..range(g.m, R24, 600, 600 + frames) };
        place(&mut g.p, s, &src, PlaceMode::RippleOverwrite, t, None, Some(a1), None).unwrap();
        g.ok();
        assert_eq!(start(&g, v[2].0), start(&g, v[2].1), "{}", g.show());
    }
}
#[test]
fn sound_of_odd_length_is_not_replaced_by_more_than_there_is() {
    let (mut g, v) = rig();
    let (s, a1, t) = (g.s, g.tid("A1"), g.f(60));
    remove_clips(&mut g.p, s, &[v[1].0], false, false).unwrap();
    longer(&mut g, v[1].1, BIT);
    // the last 48 frames of the file
    let src = SourceSpec { want_video: false, ..range(g.m, R24, 952, 1000) };
    place(&mut g.p, s, &src, PlaceMode::Replace, t, None, Some(a1), None).unwrap();
    g.ok();
    assert_eq!((start(&g, v[1].1), g.c(v[1].1).dur), (g.f(48), g.f(48)), "{}", g.show());
}
#[test]
fn sound_between_frames_is_extended_with_its_picture() {
    let (mut g, v) = rig();
    let s = g.s;
    later(&mut g, v[2].1, BIT);
    let t = g.f(180);
    extend_edits(&mut g.p, s, &[(v[2].1, false)], t, ExtendBy::Roll, true).unwrap();
    g.ok();
    assert_eq!(g.c(v[2].0).end(), g.f(180));
}
#[test]
fn a_ramp_on_sound_of_odd_length_keeps_its_picture_on_the_grid() {
    let (mut g, v) = rig();
    let s = g.s;
    // its length is no whole number of frames: something was put over its tail
    longer(&mut g, v[1].1, -BIT);
    let pts = [(0, 300), (20, 340)].map(|(t, x)| RemapPoint { t: R24.from_frame(t), src: R24.from_frame(x), interp: Default::default(), ..Default::default() });
    let key = g.c(v[1].1).key_origin;
    let pts = pts.map(|p| RemapPoint { t: p.t + key, ..p }).to_vec();
    set_remap(&mut g.p, s, v[1].1, pts, true).unwrap();
    g.ok();
}
#[test]
fn sound_between_frames_comes_out_of_a_compound_clip_where_it_was() {
    let (mut g, v) = rig();
    let s = g.s;
    // the sound is the beginning of its file
    let (a, b) = g.put(48, 0, 48);
    let (inner, clip) = make_compound(&mut g.p, s, &[a, b], "c").unwrap();
    let x = g.p.sequences[&inner].audio[0].clips[0].id;
    {
        let c = g.p.clip_mut(inner, x).unwrap();
        c.start += BIT;
        c.dur -= BIT;
    }
    g.ok();
    decompose(&mut g.p, s, clip).unwrap();
    g.ok();
    let a = g.track("A1").clips.iter().find(|c| c.start > g.f(47) && c.start < g.f(96)).unwrap();
    assert_eq!((a.start, a.dur, a.src_in), (g.f(48) + BIT, g.f(48) - BIT, Time::ZERO), "{}", g.show());
    assert_eq!(start(&g, v[2].0), g.f(120));
}
#[test]
fn sounds_that_meet_between_frames_leave_one_time() {
    let (mut g, v) = rig();
    let s = g.s;
    remove_clips(&mut g.p, s, &[v[1].0], false, false).unwrap();
    longer(&mut g, v[1].1, -BIT);
    // [48, 96 - BIT) and [96 - BIT, 106 - BIT) on A1; over them a picture on V2 that begins inside and one behind
    let b = g.put_a(96, 700, 710, "A1");
    later(&mut g, b, -BIT);
    let (inside, behind) = (g.put_v(98, 900, 902, "V2"), g.put_v(150, 900, 902, "V2"));
    remove_clips(&mut g.p, s, &[v[1].1, b], true, false).unwrap();
    g.ok();
    // [48, 106) less the part of a frame: 57 frames, no frame is left over at the joint; what begins inside of them stays
    assert_eq!((start(&g, v[2].0), start(&g, v[2].1)), (g.f(63), g.f(63)), "{}", g.show());
    assert_eq!((start(&g, inside), start(&g, behind)), (g.f(98), g.f(150)), "{}", g.show());
}
#[test]
fn a_bit_of_sound_is_pasted_with_the_media_it_has() {
    let (mut g, _) = rig();
    let s = g.s;
    // less than a frame at the end of the file
    let t = g.f(200);
    let x = {
        let (au, src) = (g.tid("A2"), SourceSpec { want_video: false, ..range(g.m, R24, 999, 1000) });
        place(&mut g.p, s, &src, PlaceMode::Overwrite, t, None, Some(au), None).unwrap().audio[0]
    };
    {
        let c = g.p.clip_mut(s, x).unwrap();
        let by = c.dur - BIT;
        c.start += by;
        c.src_in += by;
        c.dur = BIT;
    }
    g.ok();
    let load = copy_clips(&g.p, s, &[x]).unwrap();
    let t = g.f(300);
    let n = paste_clips(&mut g.p, s, &load, t, PlaceMode::Overwrite, 0).unwrap()[0];
    g.ok();
    assert_eq!((start(&g, n), g.c(n).dur, g.c(n).source_range().1), (g.f(300), BIT, g.f(1000)), "{}", g.show());
}
