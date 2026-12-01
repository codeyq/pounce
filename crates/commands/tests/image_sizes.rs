//! What size pictures have that nobody asked a size for (mcp-budget): an answer holds a picture that a model reads whole, whatever the timeline or the
//! recording is. Who asks for a width gets it.
use pn_base::*;
use pn_commands::{App, Ctx, Out};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::sync::Arc;

/// Longer sides are scaled down by models, and paid for: what nobody asked for is never sent.
const LONGEST: u32 = 1568;
/// As models count a picture, width x height / 750.
const TOKENS: u64 = 1600;
fn call(app: &App, tool: &str, a: Value) -> Out {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a.clone())).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
fn size(bytes: &[u8]) -> (u32, u32) {
    // PNG, or the frame header of a JPEG
    if bytes.starts_with(b"\x89PNG") {
        let n = |i: usize| u32::from_be_bytes(bytes[i..i + 4].try_into().unwrap());
        return (n(16), n(20));
    }
    let mut i = 2;
    loop {
        assert_eq!(bytes[i], 0xff, "no JPEG");
        let (m, n) = (bytes[i + 1], u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize);
        if (0xc0..=0xcf).contains(&m) && ![0xc4, 0xc8, 0xcc].contains(&m) {
            let at = |k: usize| u16::from_be_bytes([bytes[i + k], bytes[i + k + 1]]) as u32;
            return (at(7), at(5));
        }
        i += 2 + n;
    }
}
fn film(dir: &std::path::Path, w: u32, h: u32) -> (Arc<App>, String) {
    let app = App::new(Engine::new());
    let ok = |t: &str, a: Value| call(&app, t, a).json;
    ok("project", json!({"op": "new", "name": "film", "discard": true}));
    ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [w, h]}));
    for g in ["smpte_bars", "gradient"] {
        ok("place", json!({"source": {"kind": "generator", "generator": g, "duration": "3"}, "mode": "append"}));
    }
    // a still of the same shape, as large
    let img = pn_media::Image { w: w.min(4000), h: h.min(4000), px: vec![[0.5, 0.4, 0.3, 1.0]; (w.min(4000) * h.min(4000)) as usize], color_space: "srgb".into() };
    let f = dir.join(format!("{w}x{h}.png"));
    pn_media::save_image(&f, &img, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let m = ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    (app, m)
}
#[test]
fn a_picture_that_nobody_asked_a_size_for_is_read_whole() {
    let dir = std::env::temp_dir().join(format!("pn-image-sizes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut bad = vec![];
    for (w, h) in [(7680, 4320), (1920, 1080), (4320, 7680), (1080, 1920), (4096, 1716), (1080, 1080), (640, 360)] {
        let (app, m) = film(&dir, w, h);
        let at = |n: usize| (0..n).map(|i| format!("{}f", i * 5)).collect::<Vec<_>>();
        let clip = format!("clip:{}", app.project().active().unwrap().video[0].clips[0].id);
        let calls: Vec<(&str, Value)> = vec![
            ("frame_get", json!({"op": "frame", "at": ["5f"]})),
            ("frame_get", json!({"op": "frame", "clip": clip})),
            ("frame_get", json!({"op": "frame", "at": ["5f"], "format": "png"})),
            ("frame_get", json!({"op": "grid", "at": at(2)})),
            ("frame_get", json!({"op": "grid", "at": at(9)})),
            ("frame_get", json!({"op": "grid", "at": at(24)})),
            ("frame_get", json!({"op": "grid", "at": at(6), "scopes": true})),
            ("frame_get", json!({"op": "grid", "at": at(5), "cols": 1})),
            ("frame_get", json!({"op": "before_after", "clips": [clip]})),
            ("frame_get", json!({"op": "contact_sheet"})),
            ("frame_get", json!({"op": "contact_sheet", "count": 24})),
            ("frame_get", json!({"op": "media", "ids": [m]})),
            ("frame_get", json!({"op": "media", "ids": [m], "at": ["0", "0", "0", "0"]})),
            ("frame_get", json!({"op": "clip", "clip": clip})),
            ("frame_compare", json!({"a": "5f", "b": "90f", "image": true})),
        ];
        for (tool, a) in calls {
            let o = call(&app, tool, a.clone());
            assert!(!o.images.is_empty(), "{tool} {a}: no picture");
            for i in &o.images {
                let (x, y) = size(&i.bytes);
                let tokens = x as u64 * y as u64 / 750;
                if x.max(y) > LONGEST || tokens > TOKENS {
                    bad.push(format!("{w}x{h} {tool} {a}: {x}x{y}, about {tokens} tokens"));
                }
                // and large enough to see something: no shape is sent as a thumbnail
                if x.max(y) < 500.min(w.max(h)) {
                    bad.push(format!("{w}x{h} {tool} {a}: only {x}x{y}"));
                }
            }
        }
        // who asks for a width gets it
        let o = call(&app, "frame_get", json!({"op": "frame", "at": ["5f"], "width": 1600}));
        assert_eq!(size(&o.images[0].bytes).0, 1600.min(w), "{w}x{h}");
        app.engine.shutdown(true);
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(bad.is_empty(), "{} pictures:\n{}", bad.len(), bad.join("\n"));
}
