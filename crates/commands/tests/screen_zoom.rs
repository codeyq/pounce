//! `stabilize op=screen`: a recording of a screen comes closer to where something happens.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::json;

/// Letters as they are typed, at the upper left from the second second on, at the lower right from the eighth; a page that comes in between is none.
fn screen() -> Option<std::path::PathBuf> {
    let letter = |x: usize, y: usize, t: f64| format!("drawbox=x={x}:y={y}:w=12:h=20:color=black:t=fill:enable='gte(t,{t:.2})'");
    let first = (0..18).map(|i| letter(120 + i * 12, 100, 2.0 + i as f64 * 0.17));
    let second = (0..15).map(|i| letter(680 + i * 12, 430, 8.0 + i as f64 * 0.17));
    let f = first.chain(second).collect::<Vec<_>>().join(",");
    fixture("typed.mov", &["-f", "lavfi", "-i", "color=0xe8e8e8:s=960x540:r=25:d=14", "-vf", &f, "-c:v", "prores_ks", "-profile:v", "1"])
}
/// The middle of what is dark, shares of the frame.
fn dark(k: &Kit, t: f64) -> [f64; 2] {
    let q = k.app.engine.active().unwrap();
    let i = pn_gpu::autorelease(|| k.app.engine.render_frame(&q, Time::from_secs(t), &pn_render::RenderOpts::new(480, 270)).unwrap());
    let v: Vec<usize> = (0..i.px.len()).filter(|n| f32::from(i.px[*n][1]) < 0.3).collect();
    assert!(!v.is_empty(), "nothing is dark at {t}");
    let w = i.w as usize;
    [v.iter().map(|n| n % w).sum::<usize>() as f64 / v.len() as f64 / i.w as f64, v.iter().map(|n| n / w).sum::<usize>() as f64 / v.len() as f64 / i.h as f64]
}
#[test]
fn it_comes_closer_to_what_is_typed() {
    let Some(f) = screen() else { return };
    let k = empty("screen-zoom");
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [960, 540]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [960, 540]}));
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let c = k.ok("place", json!({"source": m, "mode": "append"}))["video"][0].clone();
    let was = dark(&k, 4.9);
    assert!((was[0] - 0.237).abs() < 0.03 && (was[1] - 0.2).abs() < 0.03, "{was:?}");
    let o = k.ok("stabilize", json!({"op": "screen", "clips": [c]}));
    println!("{o}");
    assert_eq!((&o["clips"][0]["places"], &o["clips"][0]["closest"]), (&json!(2), &json!(1.8)), "{o}");
    let p = k.p();
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let x = p.active().unwrap().clip(c.as_str().unwrap().trim_start_matches("clip:").parse().unwrap()).unwrap().clone();
    let zoom = |t: f64| x.video.value(schemas::clip_video(), "zoom", x.local_time(Time::from_secs(t)))[0];
    let v: Vec<f32> = [0.5, 1.3, 3.5, 5.5, 9.5, 13.9].iter().map(|t| (zoom(*t) * 100.0).round() / 100.0).collect();
    assert!(v[..2] == [1.0, 1.0] && v[2] == 1.8 && v[4] == 1.8 && v[5] == 1.0, "{v:?}");
    // what is typed is nearer to the middle
    let now = dark(&k, 4.9);
    assert!((0.3..0.5).contains(&now[0]) && (0.3..0.5).contains(&now[1]), "{now:?}");
    // the second line alone is seen later, as the picture is there
    let late = dark(&k, 10.5);
    assert!((0.5..0.75).contains(&late[0]) && (0.5..0.8).contains(&late[1]), "{late:?}");
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(dark(&k, 4.9), was);
    // not so close; as it is played backwards
    let o = k.ok("stabilize", json!({"op": "screen", "clips": [c], "zoom": 1.3}));
    assert_eq!(o["clips"][0]["closest"], 1.3);
    k.ok("history", json!({"op": "undo"}));
    for (z, want) in [(0.5, "from 1.1"), (9.0, "from 1.1")] {
        let e = k.no("stabilize", json!({"op": "screen", "clips": [c], "zoom": z}));
        assert!(e.contains(want), "{e}");
    }
    // where nothing happens nothing is done
    let f = fixture("typed-not.mov", &["-f", "lavfi", "-i", "color=0xe8e8e8:s=960x540:r=25:d=4", "-c:v", "prores_ks", "-profile:v", "1"]).unwrap();
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let n = k.ok("place", json!({"source": m, "mode": "append"}))["video"][0].clone();
    let e = k.no("stabilize", json!({"op": "screen", "clips": [n]}));
    assert!(e.contains("recordings of a screen"), "{e}");
    let o = k.ok("stabilize", json!({"op": "screen", "clips": [c, n]}));
    assert!(o["clips"].as_array().unwrap().len() == 1 && o["quiet"][0]["clip"] == n, "{o}");
}
