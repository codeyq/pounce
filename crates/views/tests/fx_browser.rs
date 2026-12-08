//! The effects browser (fx-browser): what is seen while the pointer is over an effect is what is there after it was applied, for every effect, on the
//! picture at the playhead; and the browser looks as it did.
use looked::*;
use pn_base::*;
use pn_model::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod looked;

/// A picture with edges, colours and something that moves in it, the playhead in its middle.
fn shots() -> T {
    let mut t = T::with(1117.0, |p, q| {
        let mut v = vec![];
        for (i, g) in ["smpte_bars", "noise"].iter().enumerate() {
            let mut c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: g.to_string(), name: g.to_string(), start: Time::SECOND * (4 * i as i64), dur: Time::SECOND * 4, ..Default::default() };
            if *g == "noise" {
                c.video.set(schemas::clip_video(), "rotation", [8.0, 0.0, 0.0, 0.0], None).unwrap();
            }
            v.push(Arc::new(c));
        }
        q.video = vec![Arc::new(Track { id: p.new_id(), clips: v, target: true, ..Default::default() })];
    });
    t.sh.s.prefs.reduce_motion = reduced();
    t.tab("effects");
    t
}
/// The picture at rest, in its size: while something changes it may be smaller.
fn rest(t: &mut T) -> Vec<u8> {
    let hang = Instant::now();
    let b = t.hl.tree().nodes.iter().find(|n| n.path.ends_with("viewer/program")).map(|n| n.rect).expect("a viewer");
    let full = b.w as usize * b.h as usize * 8;
    let mut last = vec![];
    let mut same = 0;
    while same < 3 {
        t.pass(1.0 / 60.0);
        let p = t.picture();
        same = if p.len() == full && p == last { same + 1 } else { 0 };
        last = p;
        std::thread::sleep(Duration::from_millis(10));
        assert!(hang.elapsed() < Duration::from_secs(20), "no rest");
    }
    last
}
fn near(a: &[u8], b: &[u8], bpp: usize) -> (usize, u32) {
    let worst = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as u32).max().unwrap_or(0);
    (points(a, b, bpp), worst)
}
/// Every effect of the list: nothing of the project changes while it is looked at, the picture does, and it is the one that applying it gives.
#[test]
fn a_previewed_effect_is_the_applied_one() {
    let mut t = shots();
    let fx = |t: &T| t.sh.s.seq().unwrap().video[0].clips.iter().map(|c| c.fx.iter().map(|f| f.kind.clone()).collect::<Vec<_>>()).collect::<Vec<_>>();
    let doc = t.sh.s.app.engine.doc.clone();
    let (mut n, mut stood, mut wrong) = (0, vec![], vec![]);
    for (k, at) in [2, 6].into_iter().enumerate() {
        t.sh.s.place_playhead(Time::SECOND * at, false);
        t.away();
        t.frames(6);
        let bare = rest(&mut t);
        // (face_age and style_transfer are added where a network for them is on this Mac, and looked at there)
        for sc in schemas::VIDEO_FX.iter().filter(|sc| sc.id != "face_age" && sc.id != "style_transfer") {
            // the second picture for some of them
            if k == 1 && n % 4 != 0 {
                n += 1;
                continue;
            }
            n += 1;
            let key = format!("fx:{}", sc.id);
            // (by its id: the delivered presets of other effects are found by words of their names)
            t.find("effects", sc.id);
            let rev = doc.revision();
            t.hover(&key);
            t.frames(3);
            let seen = rest(&mut t);
            assert!(t.sh.s.preview.is_some(), "{key} is named");
            assert!(doc.revision() == rev && fx(&t).iter().all(|f| f.is_empty()), "{key}: looking changes nothing");
            t.go(&format!("dblclick {key}/row"));
            t.away();
            t.frames(4);
            assert_eq!(fx(&t)[k], [sc.id], "{key}");
            let applied = rest(&mut t);
            let (differ, by) = near(&seen, &applied, 8);
            if differ > 0 {
                wrong.push(format!("{key} at {at} s: {differ} points by up to {by}"))
            }
            if points(&bare, &applied, 8) == 0 {
                stood.push(sc.id)
            }
            assert!(doc.undo());
            t.sh.s.sel.clear();
            t.frames(4);
            let now = rest(&mut t);
            assert!(now == bare, "{key}: gone without a trace: {:?} {:?} {:?}", near(&now, &bare, 8), t.sh.s.preview, fx(&t));
        }
    }
    println!("{n}; nothing to see of {stood:?}");
    // what is told first where it works, or goes by what is found in a recording, has nothing to show of a picture that was just put there
    stood.retain(|k| !["dust", "dead_pixels", "patch", "retouch", "repair_frame", "remove", "surface", "sky", "face", "relight"].contains(k));
    assert!(wrong.is_empty(), "{} of {n}:\n{}", wrong.len(), wrong.join("\n"));
    assert!(n > 80 && stood.len() * 6 < n, "{stood:?}");
}
/// Leaving the row, the list or the page takes the preview away.
#[test]
fn leaving_takes_it_away() {
    let mut t = shots();
    t.away();
    t.frames(4);
    let bare = rest(&mut t);
    for (key, name) in [("fx:gaussian_blur", "Gaussian"), ("fx:vignette", "Vignette")] {
        t.find("effects", name);
        t.hover(key);
        t.frames(3);
        assert!(rest(&mut t) != bare, "{key}");
        t.away();
        t.frames(3);
        assert!(rest(&mut t) == bare && t.sh.s.preview.is_none(), "{key}");
    }
}
fn distance(px: &[u8], want: &pn_media::Image) -> (f64, usize) {
    let n = want.px.len();
    let d = px.chunks_exact(4).zip(&want.px).map(|(a, b)| (0..3).map(|i| (a[i] as f32 - b[i] * 255.0).abs()).fold(0.0, f32::max));
    d.fold((0.0, 0), |(s, far), d| (s + d as f64 / n as f64, far + (d > 24.0) as usize))
}
/// The list with its categories, names, pictures and stars, in both languages. Made on the reference machine; `POUNCE_BLESS=1` makes it again, and then
/// somebody looks at it.
#[test]
fn the_effects_browser_looks_as_it_did() {
    let golden = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let bless = std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1");
    let mut all: Vec<Vec<u8>> = vec![];
    for (name, lang) in [("en", pn_ui::i18n::Lang::En), ("zh", pn_ui::i18n::Lang::Zh)] {
        let mut t = shots();
        // a photograph: effects are shown on it stronger than they come
        let dir = std::env::temp_dir().join(format!("pn-fx-browser-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let px = (0..320 * 180).map(|i| {
            let (x, y) = ((i % 320) as f32, (i / 320) as f32);
            let disc = ((x - 90.0).hypot(y - 80.0) < 50.0) as u8 as f32;
            let bar = (((x * 0.8 + y * 0.6) / 22.0) as i32 % 2) as f32 * ((x > 170.0) as u8 as f32);
            [0.15 + x / 640.0 + 0.4 * disc, 0.2 + y / 500.0 + 0.35 * bar, 0.5 - x / 900.0 + 0.2 * disc, 1.0]
        });
        std::fs::write(dir.join("card.png"), pn_media::encode_image(&pn_media::Image { w: 320, h: 180, px: px.collect(), color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
        let app = t.sh.s.app.clone();
        let call = |tool: &str, a: serde_json::Value| app.call(&pn_commands::Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        let m = call("media_import", serde_json::json!({"paths": [dir.join("card.png")]}))["imported"][0]["id"].clone();
        call("place", serde_json::json!({"source": {"media": m, "duration": "4"}, "mode": "overwrite", "at": "0"}));
        t.sh.s.place_playhead(Time::SECOND * 2, false);
        t.frames(6);
        pn_ui::i18n::set_thread_lang(Some(lang));
        t.away();
        t.frames(6);
        // the pictures of the rows are made
        let hang = Instant::now();
        let mut quiet = 0;
        while quiet < 10 {
            t.pass_made(1.0 / 60.0);
            std::thread::sleep(Duration::from_millis(5));
            quiet = if t.sh.s.app.engine.thumbs.stats().running == 0 { quiet + 1 } else { 0 };
            assert!(hang.elapsed() < Duration::from_secs(60));
        }
        let b = t.hl.tree().nodes.iter().find(|n| n.path.ends_with("effects/search")).map(|n| n.rect).unwrap_or_else(|| panic!("{}", t.hl.dump()));
        let (x0, y0, w, h) = (0, b.y as usize - 4, b.r() as usize + 5, 520);
        let cut = |t: &mut T| -> Vec<u8> {
            let wide = t.hl.pixel_size().0 as usize;
            let px = t.hl.pixels().unwrap();
            (y0..y0 + h).flat_map(|y| px[(y * wide + x0) * 4..(y * wide + x0 + w) * 4].to_vec()).collect()
        };
        let _ = cut(&mut t);
        let mut px = cut(&mut t);
        let file = golden.join(format!("effects-{name}.png"));
        if bless {
            let i = pn_media::Image { w: w as u32, h: h as u32, px: px.chunks_exact(4).map(|c| [c[0], c[1], c[2], 255].map(|v| v as f32 / 255.0)).collect(), color_space: "srgb".into() };
            pn_media::save_image(&file, &i, pn_media::ImageFormat::Png8, 1.0).unwrap();
        }
        let want = pn_media::load_image(&file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display()));
        assert_eq!((want.w as usize, want.h as usize), (w, h), "{name}");
        // a letter's edge may move by a shade, nothing may come, go or move
        let same = |d: (f64, usize)| d.0 < 0.35 && d.1 * 2000 < w * h;
        let t0 = Instant::now();
        while !same(distance(&px, &want)) && t0.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(5));
            t.pass(1.0 / 60.0);
            px = cut(&mut t);
        }
        let (mean, far) = distance(&px, &want);
        assert!(same((mean, far)), "{name}: {far} of {} pixels differ, {mean:.3} on average", w * h);
        // and would not be taken for the same with a row that moved by a pixel, or a mark in it
        let moved: Vec<u8> = px[w * 4..].iter().chain(&px[..w * 4]).copied().collect();
        assert!(!same(distance(&moved, &want)), "moved");
        all.push(px);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    assert!(all[0] != all[1], "two languages");
}
