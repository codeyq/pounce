//! media-layered-images: Photoshop documents and TIFF files of Photoshop lie flattened on the timeline and become their layers in place.
mod cutting;
use cutting::*;
use pn_image::psd::make::{L, psd, tiff};
use serde_json::{Value, json};

const W: u32 = 320;
const H: u32 = 200;
type Px = [u16; 4];
fn code(v: f64) -> u16 {
    (v.clamp(0.0, 1.0) * 65535.0).round() as u16
}
/// A layer: name, place (top, left, bottom, right), opacity, blend mode, colours of its own pixels.
struct Own {
    name: &'static str,
    rect: [i32; 4],
    opacity: u8,
    blend: &'static [u8; 4],
    visible: bool,
    px: Box<dyn Fn(f64, f64) -> [f64; 4]>,
}
fn layers() -> Vec<Own> {
    let l = |name, rect, opacity, blend, px: Box<dyn Fn(f64, f64) -> [f64; 4]>| Own { name, rect, opacity, blend, visible: true, px };
    vec![
        l("Background", [0, 0, 200, 320], 255, b"norm", Box::new(|x, y| [0.2 + 0.6 * x, 0.3 + 0.4 * y, 0.6 - 0.3 * x, 1.0])),
        l("Soft disc", [20, 40, 160, 220], 255, b"norm", Box::new(|x, y| { let r = ((x - 0.5).powi(2) + (y - 0.5).powi(2)).sqrt(); [0.9, 0.5, 0.2, (1.4 - 3.2 * r).clamp(0.0, 1.0)] })),
        l("Shade", [60, 100, 190, 310], 255, b"mul ", Box::new(|x, _| [0.6, 0.7 + 0.3 * x, 0.8, 1.0])),
        l("Glow", [10, 150, 120, 300], 180, b"scrn", Box::new(|_, y| [0.5 * y, 0.4, 0.2, 1.0])),
        l("Half", [90, 10, 180, 130], 128, b"norm", Box::new(|x, y| [x, y, 0.5, 1.0])),
        l("Beyond", [-20, -30, 50, 60], 200, b"over", Box::new(|_, _| [0.7, 0.3, 0.5, 1.0])),
    ]
}
/// The modes as they are defined (ISO 32000-1, 11.3.5), on code values.
fn mixed(mode: &[u8; 4], b: f64, s: f64) -> f64 {
    match mode {
        b"mul " => b * s,
        b"scrn" => b + s - b * s,
        b"over" => if b <= 0.5 { 2.0 * b * s } else { let k = 2.0 * b - 1.0; s + k - s * k },
        _ => s,
    }
}
/// What the document looks like, on code values, as Photoshop mixes it: of the codes that its layers have in a file of so many bits.
fn flattened(l: &[Own], bits: u16) -> Vec<[f64; 4]> {
    let mut o = vec![[0f64; 4]; (W * H) as usize];
    for x in l.iter().filter(|l| l.visible) {
        let (h, w) = ((x.rect[2] - x.rect[0]) as f64, (x.rect[3] - x.rect[1]) as f64);
        for i in 0..o.len() {
            let (cx, cy) = (i as i32 % W as i32, i as i32 / W as i32);
            if cy < x.rect[0] || cy >= x.rect[2] || cx < x.rect[1] || cx >= x.rect[3] {
                continue;
            }
            let s = (x.px)(((cx - x.rect[1]) as f64 + 0.5) / w, ((cy - x.rect[0]) as f64 + 0.5) / h);
            let s = s.map(|v| if bits == 8 { (code(v) >> 8) as f64 / 255.0 } else { code(v) as f64 / 65535.0 });
            let a = s[3] * x.opacity as f64 / 255.0;
            let b = o[i];
            for k in 0..3 {
                o[i][k] = b[k] * (1.0 - a) + a * mixed(x.blend, b[k], s[k])
            }
            o[i][3] = b[3] + a - a * b[3];
        }
    }
    o
}
fn document(kind: &str, bits: u16, l: &[Own]) -> Vec<u8> {
    let flat: Vec<Px> = flattened(l, bits).iter().map(|p| p.map(code)).collect();
    let made: Vec<L> = l
        .iter()
        .map(|x| {
            let (h, w) = (x.rect[2] - x.rect[0], x.rect[3] - x.rect[1]);
            let px = (0..w * h).map(|i| (x.px)(((i % w) as f64 + 0.5) / w as f64, ((i / w) as f64 + 0.5) / h as f64).map(code)).collect();
            L { name: x.name, rect: x.rect, opacity: x.opacity, visible: x.visible, blend: x.blend, section: 0, px, packed: x.name.len() % 2 == 0 }
        })
        .collect();
    match kind {
        "psd" => psd(W, H, bits, &made, &flat),
        "tif" => tiff(W, H, bits, &made, &flat, true),
        _ => tiff(W, H, bits, &made, &flat, false),
    }
}
/// Difference of two colours in code values of Rec.709 or sRGB (CIE 1976).
fn apart(a: [f32; 3], b: [f32; 3]) -> f64 {
    let lab = |c: [f32; 3]| {
        let l = c.map(|v| { let v = v as f64; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } });
        let x = (0.4124564 * l[0] + 0.3575761 * l[1] + 0.1804375 * l[2]) / 0.95047;
        let y = 0.2126729 * l[0] + 0.7151522 * l[1] + 0.0721750 * l[2];
        let z = (0.0193339 * l[0] + 0.1191920 * l[1] + 0.9503041 * l[2]) / 1.08883;
        let f = |t: f64| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
        [116.0 * f(y) - 16.0, 500.0 * (f(x) - f(y)), 200.0 * (f(y) - f(z))]
    };
    let (p, q) = (lab(a), lab(b));
    ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
}
fn shown(f: &Film) -> Vec<[f32; 4]> {
    let p = f.app.project();
    let s = p.active().unwrap().clone();
    let o = pn_render::RenderOpts { output: Some("srgb".into()), ..pn_render::RenderOpts::new(s.width, s.height) };
    pn_gpu::autorelease(|| f.app.engine.render_frame(&s, pn_base::Time::ZERO, &o)).unwrap().px
}
fn desk(name: &str, file: &str, bytes: &[u8], size: (u32, u32)) -> Film {
    let mut f = picture_film(&format!("layers-{name}"), 1, (16, 16), (16, 16), |_, _, _| [0.0; 3]);
    let p = f.dir.join(file);
    std::fs::write(&p, bytes).unwrap();
    f.call("timeline", json!({"op": "create", "name": "m", "rate": "25", "size": [size.0, size.1]}));
    f.media = f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone();
    f.clip = f.call("place", json!({"source": {"media": f.media}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    f
}
/// "Import PSD or layered TIFF flattened, then split layers in place onto tracks keeping blend, opacity and position"; "split layers re-composite to the flattened
/// image within dE 1": documents of 8 and 16 bits, TIFF files of both byte orders.
#[test]
fn layers_are_the_picture_again() {
    for (kind, bits) in [("psd", 8), ("psd", 16), ("tif", 8), ("tif", 16), ("tiff", 8), ("tiff", 16)] {
        let l = layers();
        let f = desk(&format!("{kind}{bits}"), &format!("a.{kind}"), &document(kind, bits, &l), (W, H));
        let flat = shown(&f);
        let want = flattened(&l, bits);
        let e = flat.iter().zip(&want).map(|(a, b)| apart([a[0], a[1], a[2]], [b[0] as f32, b[1] as f32, b[2] as f32])).fold(0.0, f64::max);
        println!("{kind} {bits}: flattened {e:.3}");
        assert!(e < 1.0, "{kind} {bits}: flattened {e}");
        let before = pn_model::serialize::project_bytes(&f.app.project(), None).unwrap();
        let o = f.call("edit", json!({"op": "split_layers", "clip": f.clip}));
        let rows = o["layers"].as_array().unwrap();
        assert_eq!(rows.iter().map(|r| r["name"].as_str().unwrap()).collect::<Vec<_>>(), l.iter().map(|x| x.name).collect::<Vec<_>>());
        assert_eq!(rows.iter().map(|r| r["track"].as_str().unwrap()).collect::<Vec<_>>(), ["V1", "V2", "V3", "V4", "V5", "V6"]);
        assert!(o.get("warnings").is_none(), "{o}");
        let now = shown(&f);
        let mut worst = (0.0, 0);
        for (i, (a, b)) in now.iter().zip(&flat).enumerate() {
            let d = apart([a[0], a[1], a[2]], [b[0], b[1], b[2]]);
            if d > worst.0 {
                worst = (d, i)
            }
        }
        println!("{kind} {bits}: split {:.3} at {}, {}: {:?} for {:?} ({:?})", worst.0, worst.1 as u32 % W, worst.1 as u32 / W, now[worst.1], flat[worst.1], want[worst.1]);
        assert!(worst.0 < 1.0 || std::env::var("ALL").is_ok(), "{kind} {bits}: {worst:?}");
        // blend and opacity are those of the clips, the place that of the document
        let s = f.app.project().active().unwrap().clone();
        let sc = pn_model::schemas::clip_video();
        for (t, x) in s.video.iter().zip(&l) {
            let c = &t.clips[0];
            assert!((c.video.f(sc, pn_model::schemas::cv::OPACITY, pn_base::Time::ZERO) - x.opacity as f32 / 2.55).abs() < 0.01, "{}", x.name);
            assert_eq!((c.start, c.dur, c.name.as_str()), (s.video[0].clips[0].start, s.video[0].clips[0].dur, x.name));
        }
        // one step
        f.undo();
        assert!(pn_model::serialize::project_bytes(&f.app.project(), None).unwrap() == before);
    }
}
/// In place: what lies above stays above, what the clip had (its place, its fade, its time) its layers have; a track that is free is used; hidden layers are there
/// and off; splitting another clip of the file makes no second set of items.
#[test]
fn in_place() {
    let mut l = layers();
    l[4].visible = false;
    let f = desk("place", "a.psd", &document("psd", 8, &l), (W, H));
    f.call("param_set", json!({"target": f.clip, "values": {"position": [40, -10], "zoom": [0.5, 0.5], "opacity": 60}}));
    let first = f.call("title", json!({"op": "add", "text": "ABOVE", "at": "0f", "dur": "20f"}));
    let title = first["clip"].as_str().unwrap().to_string();
    let label = |id: &str| { let p = f.app.project(); let s = p.active().unwrap().clone(); let (t, _, _) = s.find(pn_commands::id_of(&json!(id)).unwrap()).unwrap(); s.track_label(t.id) };
    assert_eq!(label(&title), "V2");
    let pool = f.app.project().media.len();
    let o = f.call("edit", json!({"op": "split_layers", "clip": f.clip}));
    let rows = o["layers"].as_array().unwrap().clone();
    assert_eq!(rows.len(), 6);
    assert_eq!(label(&title), "V7", "what was above is above all of them: {o}");
    assert_eq!(f.app.project().media.len(), pool + 6);
    let s = f.app.project().active().unwrap().clone();
    let sc = pn_model::schemas::clip_video();
    for (i, r) in rows.iter().enumerate() {
        let c = s.clip(pn_commands::id_of(&r["clip"]).unwrap()).unwrap();
        assert_eq!(c.video.v2(sc, pn_model::schemas::cv::POSITION, pn_base::Time::ZERO).x, 40.0);
        assert!((c.video.f(sc, pn_model::schemas::cv::OPACITY, pn_base::Time::ZERO) - 0.6 * l[i].opacity as f32 / 2.55).abs() < 0.01);
        assert_eq!(c.enabled, l[i].visible);
        assert!(c.link != 0 && c.link == s.video[0].clips[0].link, "they go together");
    }
    let c = f.call("place", json!({"source": {"media": f.media}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    let o = f.call("edit", json!({"op": "split_layers", "clip": c}));
    assert_eq!(f.app.project().media.len(), pool + 6, "{o}");
    assert_eq!(o["layers"][1]["track"], "V2", "there is room on it: {o}");
    // a layer is one; a picture without layers has none
    let e = f.no("edit", json!({"op": "split_layers", "clip": rows[1]["clip"]}));
    assert!(e.contains("is one layer of"), "{e}");
    let e = f.no("edit", json!({"op": "split_layers", "clip": title}));
    assert!(e.contains("no picture of a file"), "{e}");
    let png = f.dir.join("s_0000.png");
    let m = f.call("media_import", json!({"paths": [png]}));
    let m = m["imported"][0]["id"].as_str().or(m["existing"][0]["id"].as_str()).or(m["skipped"][0]["id"].as_str()).map(str::to_string).unwrap_or_else(|| f.app.project().media.values().find(|x| x.name == "s_0000.png").map(|x| format!("media:{}", x.id)).unwrap());
    let c = f.call("place", json!({"source": {"media": m}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    let e = f.no("edit", json!({"op": "split_layers", "clip": c}));
    assert!(e.contains("has no layers"), "{e}");
    let _ = Value::Null;
}
