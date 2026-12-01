//! Seeded styles and presets in stored pictures (`stored/fx-*.png`, 8 bit, 160 x 90): tape, old film, lines, JPEG damage (fx-analog), accidents and dragged
//! blocks (fx-glitch), flares (fx-lens-flare), looks (fx-film-look). They are the same in another run and on another day. POUNCE_BLESS=1 makes them again,
//! and then somebody looks at them, old and new (POUNCE_SHEETS=1 gives one sheet).
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stored");
const W: u32 = 160;
const H: u32 = 90;
fn values(id: &str) -> Value {
    let p = schemas::fx_preset(id).unwrap();
    let mut v = json!({});
    for (k, x) in p.values {
        v[*k] = json!(x)
    }
    v
}
/// Name, effect, settings, seconds.
fn styles() -> Vec<(String, &'static str, Value, f64)> {
    let mut out: Vec<(String, &str, Value, f64)> = vec![
        ("vhs".into(), "vhs", json!({"noise": 50, "tracking": 70, "bleed": 60, "softness": 50, "lines": 40, "jitter": 50, "seed": 3}), 1.0),
        ("old-film".into(), "old_film", json!({"dust": 100, "scratches": 100, "flicker": 60, "jitter": 100, "burns": 40, "seed": 2}), 1.0),
        ("scanlines".into(), "scanlines", json!({"spacing": 48, "thickness": 40, "opacity": 60, "speed": 20}), 1.0),
        ("jpeg".into(), "jpeg_damage", json!({"quality": 12, "block": 96}), 1.0),
        ("glitch".into(), "glitch", json!({"amount": 80, "block": 80, "shift": 40, "noise": 30, "seed": 5}), 1.0),
        ("mosh".into(), "glitch", json!({"amount": 0, "mosh": 100, "block": 60, "speed": 24, "seed": 2}), 11.0 / 24.0),
    ];
    for s in ["spherical", "anamorphic", "starburst", "warm"] {
        out.push((format!("flare-{s}"), "lens_flare", json!({"style": s, "position": [0.3, 0.3], "intensity": 80}), 0.0));
    }
    for p in schemas::FX_PRESETS.iter().filter(|p| p.fx() == "film_look") {
        out.push((p.id.replace('/', "-"), "film_look", values(p.id), 1.0));
    }
    out
}
#[test]
fn seeded_styles_and_presets_are_the_stored_pictures() {
    let bless = std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1");
    let mut sheet = Sheet::new(6, 320, 180);
    let mut seen: Vec<(String, Pic)> = vec![];
    for (name, kind, v, t) in styles() {
        let shot = || {
            let mut s = Setup::new(W, H);
            s.clip.fx = vec![effect(kind, v.clone())];
            let (p, q) = s.build();
            let f = scene_frame(if kind == "lens_flare" { Scene::Night } else { Scene::Portrait }, W as usize, H as usize);
            let pic = render_at(&p, &q, q.rate.snap_down(Time::from_secs(t)), &opts(W, H), &move |_: &Need| Some(f.clone()));
            Pic { px: pic.px.iter().map(|c| [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), 1.0]).collect(), ..pic }
        };
        let pic = shot();
        assert!(pic.finite() && pic.px == shot().px, "{name}");
        let file = std::path::Path::new(DIR).join(format!("fx-{name}.png"));
        if bless {
            std::fs::write(&file, png(W as usize, H as usize, &pic.px.iter().map(|c| [0, 1, 2].map(|k| (c[k] * 255.0).round() as u8)).collect::<Vec<_>>())).unwrap();
        }
        let want = Pic::from_image(&pn_media::load_image(&file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display())));
        assert_eq!((want.w, want.h), (pic.w, pic.h), "{name}");
        // half a code of what is stored, and half a code for another processor's rounding
        let d = max_diff(&pic, &want);
        assert!(d <= 1.0 / 255.0, "{name}: {:.2} codes off", d * 255.0);
        for (other, o) in &seen {
            assert!(psnr(&pic, o) < 45.0, "{name} looks like {other}");
        }
        sheet.add(&name, &pic);
        seen.push((name, pic));
    }
    // no picture is left behind by a style that is gone
    let stored = std::fs::read_dir(DIR).unwrap().filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| n.starts_with("fx-")).count();
    assert_eq!(stored, seen.len());
    if std::env::var_os("POUNCE_SHEETS").is_some() {
        println!("{}", sheet.save("fx_golden").display());
    }
}
