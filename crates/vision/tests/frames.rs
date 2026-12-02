//! Frame access: what arrives on the CPU is exactly what the source shows, in any order.
mod common;
use common::Reel;
use pn_color::space;
use pn_vision::frames::*;
use pn_vision::image::{Gray, Pyramid};
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

fn pattern(i: i64, x: usize, y: usize) -> u8 {
    ((x * 7 + y * 13 + i as usize * 5) ^ (x * y / 37)) as u8
}

#[test]
fn luma_is_exact_and_the_gpu_pyramid_equals_the_cpu_reference() {
    let src = Reel::luma8(320, 180, 10, pattern).shared();
    let mut seen = vec![];
    read(&src, Order::all(src.as_ref()), &Want::luma(1920, 4), &Ctl::NONE, |f| {
        let p = f.luma.unwrap();
        let want = Gray::new(
            320,
            180,
            (0..320 * 180).map(|k| (pattern(f.index, k % 320, k / 320) as f64 / 255.0 * 65535.0).round() as u16).collect(),
        );
        // unscaled: code values survive to within the rounding of the sampler
        let worst = p.levels[0].px.iter().zip(&want.px).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(worst <= 1, "frame {}: {worst}", f.index);
        // the pyramid is integer arithmetic: bit-identical to the reference
        assert_eq!(*p, Pyramid::build(p.levels[0].clone(), 4));
        seen.push(f.index);
        Ok(true)
    })
    .unwrap();
    assert_eq!(seen, (0..10).collect::<Vec<_>>());
}
#[test]
fn backwards_stepped_and_refused_requests_arrive_in_order() {
    let src = Reel::luma8(64, 48, 100, pattern).refusing(3).shared();
    for (order, want) in [
        (Order::new(90, 11), (11..=90).rev().collect::<Vec<i64>>()),
        (Order::new(5, 95).every(9), (0..).map(|k| 5 + 9 * k).take_while(|v| *v <= 95).collect()),
    ] {
        let mut seen = vec![];
        read(&src, order, &Want::luma(64, 1), &Ctl::NONE, |f| {
            seen.push(f.index);
            Ok(true)
        })
        .unwrap();
        assert_eq!(seen, want);
    }
    assert!(read(&src, Order::new(0, 100), &Want::luma(64, 1), &Ctl::NONE, |_| Ok(true)).is_err());
}
#[test]
fn cancels_stops_early_and_reports_progress() {
    let reel = Arc::new(Reel::luma8(64, 48, 500, pattern));
    let src: Arc<dyn pn_media::VideoSource> = reel.clone();
    let n = Cell::new(0);
    let steps = RefCell::new(vec![]);
    let ctl = Ctl { progress: &|p| steps.borrow_mut().push(p), cancelled: &|| n.get() >= 20 };
    let e = read(&src, Order::all(src.as_ref()), &Want::luma(64, 1), &ctl, |_| {
        n.set(n.get() + 1);
        Ok(true)
    })
    .unwrap_err();
    assert!(format!("{e}").contains("cancelled"));
    assert!(n.get() == 20 && reel.served.load(Relaxed) < 120, "{} {}", n.get(), reel.served.load(Relaxed));
    assert!(steps.borrow().windows(2).all(|w| w[0] < w[1]));
    let mut k = 0;
    read(&src, Order::all(src.as_ref()), &Want::luma(64, 1), &Ctl::NONE, |_| {
        k += 1;
        Ok(k < 7)
    })
    .unwrap();
    assert_eq!(k, 7);
    // an error in the consumer ends the job with that error
    assert!(
        format!("{:#}", read(&src, Order::all(src.as_ref()), &Want::luma(64, 1), &Ctl::NONE, |_| anyhow::bail!("stop here")).unwrap_err())
            .contains("stop here")
    );
}
#[test]
fn pictures_are_upright_whatever_the_rotation() {
    // a red mark in the stored top-left corner
    let mark = |_: i64, x: usize, y: usize| if x < 40 && y < 20 { [255, 0, 0] } else { [0, 0, 255] };
    for (deg, size, at) in [(0, (160, 90), (5, 5)), (90, (90, 160), (84, 5)), (180, (160, 90), (154, 84)), (270, (90, 160), (5, 154))] {
        let src = Reel::bgra(160, 90, 2, mark).rotated(deg).shared();
        let f = grab(&src, 0, &Want::picture(160, View::Code)).unwrap().picture.unwrap();
        assert_eq!((f.w, f.h), size, "{deg}");
        let o = ((at.1 * f.w + at.0) * 4) as usize;
        assert_eq!(f.bgra[o..o + 4], [0, 0, 255, 255], "{deg}");
        assert_eq!(display_size(src.as_ref()), size);
    }
}
#[test]
fn reduction_keeps_the_mean_and_the_geometry() {
    // a horizontal ramp stays the same ramp at every ratio
    for max in [1280, 960, 641, 427, 320] {
        let src = Reel::luma8(1280, 720, 1, |_, x, _| (x / 5) as u8).shared();
        let p = grab(&src, 0, &Want::luma(max, 1)).unwrap().luma.unwrap();
        let g = &p.levels[0];
        let k = 1280.0 / g.w as f64;
        for x in (4..g.w - 4).step_by(17) {
            let want = ((x as f64 + 0.5) * k / 5.0 - 0.5) / 255.0;
            assert!((g.at(x as i64, 9) as f64 - want).abs() < 0.6 / 255.0, "{max} {x}");
        }
    }
}
#[test]
fn display_view_renders_log_footage() {
    // a mid-grey S-Log3 code value (420/1023) becomes a mid-grey sRGB value, a raw view leaves it alone
    let src = Reel::bgra(64, 64, 1, |_, _, _| [105, 105, 105]).shared();
    let code = grab(&src, 0, &Want::picture(64, View::Code)).unwrap().picture.unwrap();
    assert_eq!(code.bgra[0..3], [105, 105, 105]);
    let shown = grab(&src, 0, &Want::pixels(64, View::Display(space("slog3")))).unwrap().pixels.unwrap();
    let v = shown.px[0];
    assert!((v[0] - v[2]).abs() < 0.004 && (0.28..0.45).contains(&v[1]), "{v:?}");
    // display-referred material is only re-encoded
    let shown = grab(&src, 0, &Want::pixels(64, View::Display(space("srgb")))).unwrap().pixels.unwrap();
    assert!((shown.px[0][1] - 105.0 / 255.0).abs() < 0.004, "{:?}", shown.px[0]);
}

/// Texture that moves `pan` pixels per frame.
fn moving(pan: i64) -> impl Fn(i64, usize, usize) -> u8 + Send + Sync {
    move |i, x, y| {
        let x = x as i64 + i * pan;
        let v = |s: i64| ((x.div_euclid(s) * 7919 + (y as i64 / s) * 104_729) ^ (x.div_euclid(s) * (y as i64 / s))).rem_euclid(97);
        (40 + v(16) + v(7) / 2 + v(31) / 2) as u8
    }
}
#[test]
fn what_stands_in_for_damaged_frames_is_not_measured() {
    let gone = [7i64, 8, 20];
    let src = Reel::luma8(480, 270, 40, moving(3)).damaged(&gone).shared();
    // left out, or named
    let (mut seen, mut all) = (vec![], vec![]);
    read(&src, Order::all(src.as_ref()), &Want::luma(64, 1), &Ctl::NONE, |f| {
        seen.push(f.index);
        Ok(true)
    })
    .unwrap();
    assert_eq!(seen, (0..40).filter(|i| !gone.contains(i)).collect::<Vec<_>>());
    read_all(&src, Order::all(src.as_ref()), &Want::luma(64, 1), &Ctl::NONE, |f| {
        all.push((f.index, f.concealed));
        Ok(true)
    })
    .unwrap();
    assert_eq!(all, (0..40).map(|i| (i, gone.contains(&i))).collect::<Vec<_>>());
    // the camera moves on evenly across them
    let p = pn_vision::camera::analyze(&src, 0, 39, &Default::default(), &Ctl::NONE).unwrap();
    assert!(p.len() == 40 && p.shots() == vec![(0, 40)], "{:?}", p.shots());
    for m in &p.motion[1..] {
        let d = pn_vision::geom::apply(&m.m, [0.0; 2]);
        assert!((d[0] * 270.0 + 3.0).abs() < 0.1 && (d[1] * 270.0).abs() < 0.1, "{d:?}");
    }
    // a damaged head
    let late = Reel::luma8(480, 270, 12, moving(3)).damaged(&[0, 1]).shared();
    let p = pn_vision::camera::analyze(&late, 0, 11, &Default::default(), &Ctl::NONE).unwrap();
    assert!((p.first, p.len()) == (0, 12) && p.shots() == vec![(0, 12)]);
    // and a tracked region too
    let r = pn_vision::geom::Region::Ellipse { center: [0.7, 0.5], size: [0.2, 0.3], rotation: 0.0 };
    let t = pn_vision::cloud::track_region(&src, &r, 2, 0, 30, &Default::default(), &Ctl::NONE, |_, _| true).unwrap();
    assert_eq!(t.samples.len(), 31);
    for s in &t.samples {
        let d = pn_vision::geom::apply(&pn_vision::geom::Mat3(s.matrix), [0.7, 0.5]);
        assert!(((d[0] - 0.7) * 480.0 + (s.frame - 2) as f64 * 3.0).abs() < 0.3, "frame {}: {d:?}", s.frame);
        assert_eq!(s.status == pn_vision::track::Status::Lost, gone.contains(&s.frame), "frame {}", s.frame);
    }
    assert!(
        format!("{:#}", pn_vision::cloud::track_region(&src, &r, 7, 0, 30, &Default::default(), &Ctl::NONE, |_, _| true).unwrap_err())
            .contains("damaged")
    );
}
/// What a person turned, and whose pixels a person made wider, is looked at as it is shown: the size and the turn of the item, whatever the file says, and its pixels.
#[test]
fn a_source_lies_as_a_person_turned_it() {
    for own in [0, 90, 180, 270] {
        for turn in [0, 90, 180, 270] {
            for par in [0, 20_000] {
                let src = Reel::luma8(64, 48, 4, pattern).rotated(own).shared();
                let mut m = pn_model::MediaItem::default();
                m.info.video.push(src.info().clone());
                m.set_turn(turn);
                m.decode.par = par;
                m.set_aspect(1.0);
                let dressed = of_media(src.clone(), &m);
                let of = |v: &pn_model::VideoStream| (v.width, v.height, v.rotation, v.par);
                assert_eq!(of(dressed.info()), of(&m.info.video[0]), "{own} {turn} {par}");
                assert_eq!(display_size(dressed.as_ref()), (m.info.video[0].width, m.info.video[0].height));
                if par == 0 {
                    // the same pictures as of a file that says the whole turn itself
                    let file = Reel::luma8(64, 48, 4, pattern).rotated((own + turn) % 360).shared();
                    let seen = |s: &Arc<dyn pn_media::VideoSource>| grab(s, 2, &Want::luma(64, 1)).unwrap().luma.unwrap().levels[0].clone();
                    let (a, b) = (seen(&dressed), seen(&file));
                    assert!((a.w, a.h) == (b.w, b.h) && a.px == b.px, "{own} {turn}");
                }
            }
        }
    }
}
#[test]
fn a_source_with_another_range_is_read_ahead_as_well() {
    // `want` goes to the source itself, not through one blocking `get` after the other
    let src = Reel::luma8(64, 48, 60, pattern).shared();
    let m = pn_model::MediaItem { range_override: Some(true), ..Default::default() };
    let dressed = of_media(src.clone(), &m);
    let mut n = 0;
    read(&dressed, Order::all(src.as_ref()), &Want::luma(64, 1), &Ctl::NONE, |f| {
        n += f.luma.is_some() as i32;
        Ok(true)
    })
    .unwrap();
    assert_eq!(n, 60);
    let list: Vec<_> = (0..8).map(|i| (dressed.clone(), i)).collect();
    for f in pn_media::need(&list, &Default::default()) {
        assert!(f.unwrap().color.full_range);
    }
}
