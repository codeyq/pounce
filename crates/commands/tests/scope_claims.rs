//! `scope_read` against a count on the CPU: every number of every channel, for an SDR and an HDR timeline, on a frame that has everything in it:
//! noise, clipped ends, values beyond the signal, skin, colours outside of Rec.709. The reference is worked out here from the rendered frame.
use pn_base::*;
use pn_color::{Gamut, Transfer};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::{Image, ImageFormat};
use pn_model::*;
use pn_render::RenderOpts;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const W: u32 = 320;
const H: u32 = 180;
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn hash(x: u32, y: u32, c: u32) -> f32 {
    let v = ((x * 7 + y * 131 + c * 977) as f32 * 12.9898).sin() * 43758.547;
    v - v.floor()
}
impl Rig {
    fn new(name: &str, output: &str) -> Rig {
        // beyond the signal at both ends
        Rig::of(name, output, json!({"exposure": if output == "pq" { 1.8 } else { 0.35 }, "offset": [0.0, 0.0, 0.0, -0.03], "saturation": 1.2}))
    }
    fn of(name: &str, output: &str, grade: Value) -> Rig {
        let dir = std::env::temp_dir().join(format!("pounce-scope-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let px = (0..H)
            .flat_map(|y| (0..W).map(move |x| (x, y)))
            .map(|(x, y)| {
                let n = |c| (hash(x, y, c) - 0.5) * 0.08;
                let c: [f32; 3] = match (x * 5 / W, y * 2 / H) {
                    (0, _) => [0.02 + 0.02 * hash(x, y, 9), 0.01, 0.0],
                    (1, 0) => [0.78 + n(0), 0.58 + n(1), 0.48 + n(2)],
                    (1, _) => [0.9, 0.1 + n(1), 0.05],
                    (2, _) => [0.2 + n(0), 0.35 + n(1), 0.7 + n(2)],
                    (3, 0) => [1.0, 1.0, 1.0],
                    (3, _) => [0.1, 0.8 + n(1), 0.2],
                    _ => [x as f32 / W as f32, y as f32 / H as f32, 0.4 + n(2)],
                };
                [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), 1.0]
            })
            .collect();
        let path = dir.join("card.png");
        pn_media::save_image(&path, &Image { w: W, h: H, px, color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
        let r = Rig { app: App::new(Engine::new()), dir };
        let set = |p: &mut Project| -> Result<()> {
            (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), output.into(), "none".into());
            Ok(())
        };
        r.app.engine.doc.edit("colour", "", set).unwrap();
        r.ok("media_import", json!({"paths": [path]}));
        r.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H]}));
        let o = r.ok("place", json!({"source": {"media": "media:1", "duration": "2"}, "mode": "append"}));
        let c = o["video"][0].as_str().unwrap().trim_start_matches("clip:").to_string();
        r.ok("param_set", json!({"target": format!("node:{c}/1"), "values": grade}));
        r
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    /// The frame that is measured.
    fn frame(&self) -> Image {
        let q = self.app.engine.active().unwrap();
        self.app.engine.render_frame(&q, Time::SECOND, &RenderOpts::new(W, H)).unwrap()
    }
}
fn num(v: &Value, k: &str) -> f64 {
    v[k].as_f64().unwrap_or_else(|| panic!("{k}: {v}"))
}
thread_local! {
    /// What is wrong in this test: all of it is told, not only the first.
    static WRONG: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(vec![]) };
}
fn near(got: f64, want: f64, tol: f64, what: &str) {
    if !((got - want).abs() <= tol) {
        WRONG.with_borrow_mut(|w| w.push(format!("{what}: {got} instead of {want}")));
    }
}
fn nothing_wrong() {
    let w = WRONG.take();
    assert!(w.is_empty(), "{} wrong:\n{}", w.len(), w.join("\n"));
}
/// All numbers of one frame, against the pixels of it.
fn check(name: &str, output: &str, kr: f64, kb: f64) {
    let r = Rig::new(name, output);
    let o = r.ok("scope_read", json!({"at": ["1s"], "histogram": true}));
    let s = &o["frames"][0]["stats"];
    let img = r.frame();
    assert_eq!((img.w, img.h), (W, H));
    let n = img.px.len() as f64;
    let px: Vec<[f64; 3]> = img.px.iter().map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]).collect();
    let luma = |c: &[f64; 3]| kr * c[0] + (1.0 - kr - kb) * c[1] + kb * c[2];
    let mut different = std::collections::BTreeSet::new();
    for (ch, key) in ["luma", "r", "g", "b"].iter().enumerate() {
        let mut v: Vec<f64> = px.iter().map(|c| if ch == 0 { luma(c) } else { c[ch - 1] }).collect();
        v.sort_by(f64::total_cmp);
        let at = |q: f64| v[(q * (v.len() - 1) as f64).round() as usize];
        let t = &s[key];
        for (k, want) in [("min", v[0]), ("max", v[v.len() - 1]), ("p05", at(0.05)), ("median", at(0.5)), ("p95", at(0.95)), ("mean", v.iter().sum::<f64>() / n)] {
            near(num(t, k), want, 1.2e-3, &format!("{name} {key} {k}"));
            different.insert((num(t, k) * 1e3).round() as i64);
        }
        // the first and the last of 256 bins of the 10 bit signal
        let code = |x: f64| (x * 1023.0 + 0.5).floor();
        near(num(t, "clip_low_pct"), v.iter().filter(|x| code(**x) < 4.0).count() as f64 / n * 100.0, 0.02, &format!("{name} {key} clipped low"));
        near(num(t, "clip_high_pct"), v.iter().filter(|x| code(**x) >= 1020.0).count() as f64 / n * 100.0, 0.02, &format!("{name} {key} clipped high"));
        // 64 bins, the ends with what lies beyond
        let mut h = [0f64; 64];
        v.iter().for_each(|x| h[(code(*x).clamp(0.0, 1023.0) / 16.0) as usize] += 1.0);
        let got: Vec<f64> = s["histogram_luma_r_g_b"].as_array().unwrap().iter().map(|b| b[ch].as_f64().unwrap()).collect();
        assert_eq!(got.len(), 64);
        let off: f64 = got.iter().zip(&h).map(|(a, b)| (a - b).abs()).sum();
        near(off, 0.0, n * 2e-3, &format!("{name} {key}: pixels in other bins"));
    }
    if different.len() <= 14 {
        WRONG.with_borrow_mut(|w| w.push(format!("the channels do not differ: {different:?}")));
    }
    // colour
    let mut sat: Vec<f64> = px.iter().map(|c| { let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2])); if mx > 1e-4 { ((mx - mn) / mx).clamp(0.0, 1.0) } else { 0.0 } }).collect();
    sat.sort_by(f64::total_cmp);
    near(num(s, "saturation_mean"), sat.iter().sum::<f64>() / n, 2e-3, "saturation");
    near(num(s, "saturation_p95"), sat[((n - 1.0) * 0.95).round() as usize], 5e-3, "saturation p95");
    let chroma = |c: &[f64; 3]| { let y = luma(c); [(c[2] - y) / (2.0 * (1.0 - kb)), (c[0] - y) / (2.0 * (1.0 - kr))] };
    let cast = px.iter().map(&chroma).fold([0.0; 2], |a, c| [a[0] + c[0], a[1] + c[1]]);
    near(num(s, "cast_cb"), cast[0] / n, 1e-3, "cast Cb");
    near(num(s, "cast_cr"), cast[1] / n, 1e-3, "cast Cr");
    assert!((cast[0] - cast[1]).abs() / n > 0.01, "the two casts differ");
    let skin: Vec<f64> = px
        .iter()
        .filter_map(|c| {
            let (y, t) = (luma(c), chroma(c));
            let e = t[1].atan2(t[0]).to_degrees() - 123.0;
            (t[0].hypot(t[1]) > 0.03 && y > 0.15 && y < 0.9 && e.abs() < 25.0).then_some(e)
        })
        .collect();
    let share = skin.len() as f64 / n * 100.0;
    assert!(share > 2.0, "there is skin: {share}");
    near(num(&s["skin"], "pct"), share, 0.05, "share of skin");
    near(num(&s["skin"], "hue_error_deg"), skin.iter().sum::<f64>() / skin.len() as f64, 0.1, "hue of skin");
    // legality
    let sp = pn_color::space(output);
    let eps = 0.5 / 1023.0;
    let pct = |f: &dyn Fn(&[f64; 3]) -> bool| px.iter().filter(|c| f(c)).count() as f64 / n * 100.0;
    let (below, above) = (pct(&|c| c.iter().any(|v| *v < -eps)), pct(&|c| c.iter().any(|v| *v > 1.0 + eps)));
    // (nothing is beyond the ends of PQ)
    assert!(sp.tf == Transfer::Pq || below > 0.5 && above > 0.5, "values beyond the signal: {below} {above}");
    near(num(&s["illegal_pct"], "below"), below, 0.05, "below");
    near(num(&s["illegal_pct"], "above"), above, 0.05, "above");
    let [crushed, clipped] = pn_render::scopes::limits(sp, r.app.project().color.peak_nits);
    let most = |c: &[f64; 3]| c[0].max(c[1]).max(c[2]);
    near(num(s, "crushed_pct"), pct(&|c| most(c) <= crushed as f64), 0.02, "crushed");
    near(num(s, "clipped_pct"), pct(&|c| most(c) >= clipped as f64), 0.02, "clipped");
    let out = |g: Gamut| {
        let m = sp.gamut.to(g);
        pct(&|c| {
            let l = c.map(|v| sp.tf.decode(v));
            let lim = 1e-3 * l.iter().fold(1.0f64, |a, v| a.max(v.abs()));
            m.apply(l).iter().any(|v| *v < -lim)
        })
    };
    near(num(&s["outside_gamut_pct"], "rec709"), out(Gamut::Rec709), 0.1, "outside Rec.709");
    near(num(&s["outside_gamut_pct"], "p3"), out(Gamut::P3D65), 0.1, "outside P3");
    if sp.tf == Transfer::Pq {
        // light: the brightest channel of every pixel, on the curve of ST 2084
        let light: Vec<f64> = px.iter().map(|c| c.iter().map(|v| pn_color::pq_to_nits(v.max(0.0))).fold(0.0, f64::max)).collect();
        let l = &s["nits"];
        let max = light.iter().copied().fold(0.0, f64::max);
        near(num(l, "max") / max, 1.0, 0.01, "brightest pixel");
        near(num(l, "average") / (light.iter().sum::<f64>() / n), 1.0, 0.01, "average light");
        let mut sorted = light.clone();
        sorted.sort_by(f64::total_cmp);
        near(num(l, "p99") / sorted[(0.99 * (n - 1.0)) as usize], 1.0, 0.01, "99th percentile of the light");
        // more than half a per cent over white: white itself, as codes round it, is not above it
        let white = light.iter().filter(|v| **v > 203.0 * 1.005).count() as f64 / n * 100.0;
        assert!((5.0..60.0).contains(&white), "some of it is above reference white: {white}");
        near(num(l, "above_white_pct"), white, 0.2, "above reference white (white itself is not)");
    } else {
        assert!(s["nits"].is_null(), "SDR has no light levels");
    }
    nothing_wrong();
}
#[test]
fn every_number_of_scope_read_is_a_count_of_the_frame() {
    check("sdr", "rec709-g24", 0.2126, 0.0722);
}
#[test]
fn the_same_for_hdr() {
    check("pq", "pq", 0.2627, 0.0593);
}
/// "Above reference white": the light is counted in codes of 10 bits, of which 594 is white (202.9 cd/m2) and 595 the first one above it (204.8): white
/// itself is not above white, and the next code is.
#[test]
fn white_itself_is_not_above_white() {
    let r = Rig::new("white", "pq");
    let o = r.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1", "params": {"color": [0.8, 0.8, 0.8, 1.0]}}, "mode": "append"}));
    let c = o["video"][0].as_str().unwrap().trim_start_matches("clip:").to_string();
    let at = r.app.project().active().unwrap().clip(c.parse().unwrap()).unwrap().start + Time::SECOND / 2;
    let light = |stops: f64| {
        r.ok("param_set", json!({"target": format!("node:{c}/1"), "values": {"exposure": stops}}));
        let q = r.app.engine.active().unwrap();
        pn_color::pq_to_nits(r.app.engine.render_frame(&q, at, &RenderOpts::new(W, H)).unwrap().px[0][1] as f64)
    };
    let mut stops = 1.0;
    for code in 592..599 {
        let nits = pn_color::pq_to_nits(code as f64 / 1023.0);
        for _ in 0..4 {
            stops += (nits / light(stops)).log2();
        }
        // (a code is 0.95 per cent of light)
        near(light(stops) / nits, 1.0, 0.0045, "the code that was meant");
        let o = r.ok("scope_read", json!({"at": [at.secs()]}));
        let l = &o["frames"][0]["stats"]["nits"];
        near(num(l, "max") / nits, 1.0, 0.002, "the light that was measured");
        near(num(l, "above_white_pct"), if code > 594 { 100.0 } else { 0.0 }, 0.001, &format!("code {code}"));
    }
    nothing_wrong();
}
/// Two frames that differ give different numbers, and each its own; a frame without grades is another one.
#[test]
fn numbers_belong_to_their_frame() {
    let r = Rig::new("frames", "rec709-g24");
    r.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "mode": "append"}));
    let o = r.ok("scope_read", json!({"at": ["1s", "3s"]}));
    let f = o["frames"].as_array().unwrap();
    let mean = |v: &Value| v["stats"]["luma"]["mean"].as_f64().unwrap();
    assert!((mean(&f[0]) - mean(&f[1])).abs() > 0.02, "{o}");
    let img = r.frame();
    let want = img.px.iter().map(|p| 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64).sum::<f64>() / img.px.len() as f64;
    near(mean(&f[0]), want, 1e-3, "the first one");
    let o = r.ok("scope_read", json!({"at": ["1s"], "bypass_grades": true}));
    assert!((mean(&o["frames"][0]) - want).abs() > 0.01);
    nothing_wrong();
}

// ------------------------------------------------------------------ mean in Lab, noise, zones, a region
/// CIE 1976 L*a*b*, D65, of codes of Rec.709 with a gamma of 2.4.
fn lab(p: &[f32; 4]) -> [f64; 3] {
    let l = [p[0], p[1], p[2]].map(|v| (v as f64).max(0.0).powf(2.4));
    let x = [0.4123908 * l[0] + 0.3575843 * l[1] + 0.1804808 * l[2], 0.2126390 * l[0] + 0.7151687 * l[1] + 0.0721923 * l[2], 0.0193308 * l[0] + 0.1191948 * l[1] + 0.9505322 * l[2]];
    let f = |t: f64| if t > 216.0 / 24389.0 { t.cbrt() } else { (24389.0 / 27.0 * t + 16.0) / 116.0 };
    let [a, b, c] = [f(x[0] / 0.9504559), f(x[1]), f(x[2] / 1.0890578)];
    [116.0 * b - 16.0, 500.0 * (a - b), 200.0 * (b - c)]
}
fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len() as f64
}
/// "Mean RGB/Lab", "per zone", "region of interest": of the whole frame, and of a part of it that is counted here, pixel by pixel. A thousandth of the scale
/// where the picture lies within the signal (0.1 of L*, a*, b*); values far beyond it count as the last code there is (1.125), which a mean sees.
#[test]
fn lab_zones_and_a_region_are_counts_of_their_pixels() {
    for (name, grade, mean_by, lab_by) in [("within", Some(json!({"exposure": -0.02, "offset": [0.0, 0.0, 0.0, 0.002], "saturation": 0.99})), 1e-3, 0.1), ("more", None, 1.2e-3, 0.25)] {
        lab_zones(&grade.map_or_else(|| Rig::new(name, "rec709-g24"), |g| Rig::of(name, "rec709-g24", g)), mean_by, lab_by);
    }
}
fn lab_zones(r: &Rig, mean_by: f64, lab_by: f64) {
    let img = r.frame();
    let y = |p: &[f32; 4]| 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64;
    // left to right, top to bottom, in pixels
    for (region, [x0, y0, x1, y1]) in [(None, [0u32, 0, W, H]), (Some(json!([0.0, 0.0, 0.5, 1.0])), [0, 0, W / 2, H]), (Some(json!([0.25, 0.5, 0.5, 0.25])), [W / 4, H / 2, W * 3 / 4, H * 3 / 4])] {
        let mut a = json!({"at": ["1s"], "zones": true});
        if let Some(g) = &region {
            a["region"] = g.clone();
        }
        let o = r.ok("scope_read", a);
        let s = &o["frames"][0]["stats"];
        let px: Vec<[f32; 4]> = (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).map(|(x, y)| img.px[(y * W + x) as usize]).collect();
        let what = format!("{region:?}");
        // what was there before is of the region as well
        near(num(&s["luma"], "mean"), mean(&px.iter().map(y).collect::<Vec<_>>()), mean_by, &format!("{what} mean of luma"));
        for (c, key) in ["r", "g", "b"].iter().enumerate() {
            let v: Vec<f64> = px.iter().map(|p| p[c] as f64).collect();
            near(num(&s[key], "mean"), mean(&v), mean_by, &format!("{what} mean of {key}"));
            near(num(&s[key], "max"), v.iter().copied().fold(f64::MIN, f64::max), mean_by, &format!("{what} max of {key}"));
            near(num(&s[key], "min"), v.iter().copied().fold(f64::MAX, f64::min), mean_by, &format!("{what} min of {key}"));
        }
        let l: Vec<[f64; 3]> = px.iter().map(lab).collect();
        for (c, key) in ["l", "a", "b"].iter().enumerate() {
            // (values below 0 are light below 0 for a display: those are left out of what is compared so closely)
            near(num(&s["lab_mean"], key), mean(&l.iter().map(|v| v[c]).collect::<Vec<_>>()), lab_by, &format!("{what} mean {key}*"));
        }
        let zones = s["zones"].as_array().unwrap();
        assert_eq!(zones.len(), 3);
        for (k, z) in zones.iter().enumerate() {
            let (lo, hi) = ([f64::MIN, 1.0 / 3.0, 2.0 / 3.0][k], [1.0 / 3.0, 2.0 / 3.0, f64::MAX][k]);
            let of: Vec<&[f32; 4]> = px.iter().filter(|p| (lo..hi).contains(&y(p))).collect();
            assert_eq!(z["zone"], ["shadows", "midtones", "highlights"][k]);
            near(num(z, "pct"), of.len() as f64 / px.len() as f64 * 100.0, 1e-2, &format!("{what} share of zone {k}"));
            if of.is_empty() {
                assert!(z["luma"].is_null());
                continue;
            }
            for (c, key) in ["luma", "r", "g", "b"].iter().enumerate() {
                let mut v: Vec<f64> = of.iter().map(|p| if c == 0 { y(p) } else { p[c - 1] as f64 }).collect();
                v.sort_by(f64::total_cmp);
                let at = |q: f64| v[(q * (v.len() - 1) as f64).round() as usize];
                for (name, want) in [("min", v[0]), ("max", v[v.len() - 1]), ("median", at(0.5)), ("p05", at(0.05)), ("p95", at(0.95)), ("mean", mean(&v))] {
                    near(num(&z[key], name), want, 1e-3, &format!("{what} zone {k} {key} {name}"));
                }
                let code = |x: f64| (x * 1023.0 + 0.5).floor();
                near(num(&z[key], "clip_low_pct"), v.iter().filter(|x| code(**x) < 4.0).count() as f64 / v.len() as f64 * 100.0, 0.02, "clipped low");
                near(num(&z[key], "clip_high_pct"), v.iter().filter(|x| code(**x) >= 1020.0).count() as f64 / v.len() as f64 * 100.0, 0.02, "clipped high");
            }
        }
    }
    for bad in [json!([0.5, 0.5, 0.6, 0.1]), json!([0, 0, 0, 1]), json!([0, 0, 1]), json!(["a", 0, 1, 1])] {
        let e = r.app.call(&Ctx::none(), "scope_read", json!({"at": ["1s"], "region": bad})).map(|o| o.json.to_string()).unwrap_err();
        assert!(format!("{e:#}").contains("region"), "{bad}: {e:#}");
    }
    nothing_wrong();
}
/// "Noise": the deviation of what is added to a picture, whatever the picture is: edges, gradients and another level beside it are none.
#[test]
fn noise_is_the_deviation_of_the_noise() {
    let dir = std::env::temp_dir().join(format!("pounce-noise-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let app = App::new(Engine::new());
    let ok = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    let set = |p: &mut Project| -> Result<()> {
        (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
        Ok(())
    };
    app.engine.doc.edit("colour", "", set).unwrap();
    ok("timeline", json!({"op": "create", "name": "N", "rate": "25", "size": [W, H]}));
    // a gradient with hard bars, and noise of a deviation per channel (sums of twelve: as good as normal)
    let shot = |sigma: [f64; 3], name: &str| {
        let mut s = 17u64;
        let mut n = move || (0..12).fold(-6.0, |a, _| { s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); a + (s >> 40) as f64 / 16777216.0 });
        let px = (0..W * H)
            .map(|i| {
                let (x, y) = (i % W, i / W);
                let base = 0.3 + 0.2 * x as f64 / W as f64 + if (y / 30) % 2 == 0 { 0.15 } else { 0.0 };
                let c: [f32; 3] = std::array::from_fn(|k| (base + sigma[k] * n()) as f32);
                [c[0], c[1], c[2], 1.0]
            })
            .collect();
        let path = dir.join(format!("{name}.png"));
        pn_media::save_image(&path, &Image { w: W, h: H, px, color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
        ok("media_import", json!({"paths": [path]}));
        let id = *app.engine.doc.snapshot().media.keys().max().unwrap();
        ok("color_manage", json!({"op": "input", "ids": [format!("media:{id}")], "space": "rec709-g24", "range": "full"}));
        let o = ok("place", json!({"source": {"media": format!("media:{id}"), "in": "0", "out": "1"}, "mode": "append"}));
        let clip = o["video"][0].as_str().unwrap().to_string();
        ok("scope_read", json!({"clips": [clip]}))["frames"][0]["stats"]["noise"].clone()
    };
    for (sigma, name) in [([0.02, 0.02, 0.02], "even"), ([0.01, 0.005, 0.03], "blue"), ([0.0, 0.0, 0.0], "none")] {
        let v = shot(sigma, name);
        for (k, key) in ["r", "g", "b"].iter().enumerate() {
            near(num(&v, key), sigma[k], 1e-3, &format!("{name}: {key}"));
        }
        // luma: of the three together
        let y = (0.2126 * sigma[0]).hypot(0.7152 * sigma[1]).hypot(0.0722 * sigma[2]);
        near(num(&v, "luma"), y, 1e-3, &format!("{name}: luma"));
    }
    let _ = std::fs::remove_dir_all(&dir);
    nothing_wrong();
}
