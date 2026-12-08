//! A clip that was extended by a provider (ai-gen-extend) is extended at its other end, and further: it shows what it showed, and so does every other piece of it; its edges can be pulled
//! into all that was made. The provider is a script of this test and reaches nothing.
mod common;
use common::*;
use pn_base::*;
use pn_commands::{Ctx, providers};
use pn_model::*;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

const SCRIPT: &str = r#"#!/bin/sh
here=$(dirname "$0"); job="$1"
get() { /usr/bin/plutil -extract "$1" raw -o - "$job" 2>/dev/null; }
out=$(get out); frames=$(get frames)
if [ -e "$(dirname "$out")/in/0001.wav" ]; then /bin/cp "$here/tone.wav" "$out/tone.wav"; else
n=1; while [ $n -le $frames ]; do /bin/cp "$here/red.png" "$out/$(printf %04d $n).png"; n=$((n + 1)); done; fi
echo '{"model": "mock"}'
"#;
struct Mock {
    k: Kit,
    _home: Home,
}
fn person() -> Ctx<'static> {
    Ctx { actor: "person", ..Ctx::none() }
}
impl Mock {
    fn new(name: &str, size: [u32; 2]) -> Option<Mock> {
        let home = Home::new();
        pn_commands::doors::with_all(); // what this version holds back is tested as if it were there
        providers::keys_stay_here();
        let k = empty(&format!("mend65-{name}"));
        let from = k.dir.join("Mock provider");
        std::fs::create_dir_all(&from).unwrap();
        let red = fixture("provider-red.png", &["-f", "lavfi", "-i", "color=red:size=320x180,format=rgb24", "-frames:v", "1"])?;
        let tone = fixture("provider-tone.wav", &["-f", "lavfi", "-i", "sine=300:d=2:r=48000", "-c:a", "pcm_s16le"])?;
        std::fs::copy(red, from.join("red.png")).unwrap();
        std::fs::copy(tone, from.join("tone.wav")).unwrap();
        std::fs::write(from.join("make.sh"), SCRIPT).unwrap();
        std::fs::set_permissions(from.join("make.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(from.join("provider.json"), json!({"pounce": "provider", "version": 1, "id": "mock.studio", "name": {"en": "Mock Studio"}, "program": "make.sh", "kinds": {"extend": {"price": {"currency": "USD"}}}}).to_string()).unwrap();
        let m = Mock { k, _home: home };
        m.k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": size, "path": m.k.dir.join("Film.pounce")}));
        m.k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": size}));
        let o = m.me("model", json!({"op": "provider_add", "path": from}));
        m.me("model", json!({"op": "provider_allow", "id": "mock.studio", "hash": o["hash"]}));
        Some(m)
    }
    fn me(&self, tool: &str, a: Value) -> Value {
        self.k.run_as(&person(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    fn import(&self, f: &PathBuf) -> String {
        self.me("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string()
    }
    fn extend(&self, clip: &str, edge: &str) -> Result<Value> {
        self.k.run_as(&person(), "model", json!({"op": "generate", "kind": "extend", "clip": clip, "edge": edge, "dur": "10f", "cost": "0 USD"}))
    }
}
fn floats(b: &[u8]) -> Vec<f32> {
    b.chunks_exact(4).map(|b| f32::from_ne_bytes(b.try_into().unwrap())).collect()
}
/// How far two pictures are apart: in the mean, at most, and the part of it that is more than a hundredth off.
fn apart(a: &[u8], b: &[u8]) -> (f32, f32, f32) {
    let (a, b) = (floats(a), floats(b));
    let d: Vec<f32> = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).collect();
    (d.iter().sum::<f32>() / d.len() as f32, d.iter().copied().fold(0.0, f32::max), d.iter().filter(|x| **x > 0.01).count() as f32 / d.len() as f32)
}
#[test]
fn extended_again_and_again() {
    let Some(m) = Mock::new("extend", [320, 180]) else { return };
    let Some(f) = movie() else { return };
    let id = m.import(&f);
    // all of the recording, in two pieces: a cut at 100
    let o = m.me("place", json!({"source": {"media": id, "audio": false}, "mode": "overwrite", "at": "50f"}));
    let clip = o["video"][0].as_str().unwrap().to_string();
    let at = [50, 51, 149, 150, 250, 299];
    let was = m.k.pictures(&at);
    let same = |what: &str| {
        for ((f, a), b) in at.iter().zip(&was).zip(m.k.pictures(&at)) {
            let (mean, _, part) = apart(a, &b);
            assert!(mean < 0.001 && part < 0.01, "{what} at {f}: {mean} in the mean, {part} of it differs");
        }
        assert!(validate::validate(&m.k.p()).is_empty(), "{what}");
    };
    m.extend(&clip, "tail").unwrap_or_else(|e| panic!("{e:#}"));
    same("after its end");
    // the cut: both pieces show the same timeline
    m.me("edit", json!({"op": "split", "clips": [clip], "at": "150f"}));
    let pieces: Vec<String> = m.k.p().active().unwrap().video[0].clips.iter().map(|c| format!("clip:{}", c.id)).collect();
    assert_eq!(pieces.len(), 2);
    m.extend(&pieces[0], "head").unwrap_or_else(|e| panic!("{e:#}"));
    same("before its beginning");
    // (there are ten frames that were made already, and twenty are asked for)
    let more = |clip: &str, edge: &str| m.k.run_as(&person(), "model", json!({"op": "generate", "kind": "extend", "clip": clip, "edge": edge, "dur": "20f", "cost": "0 USD"})).unwrap_or_else(|e| panic!("{e:#}"));
    more(&pieces[1], "tail");
    same("further");
    more(&pieces[0], "head");
    same("further before");
    let e = m.extend(&pieces[1], "tail").unwrap_err().to_string();
    assert!(e.contains("nothing has to be made"), "{e}");
    // thirty at either end, and no more
    for (clip, edge, by) in [(&pieces[1], "tail", "40f"), (&pieces[0], "head", "-40f")] {
        let t = m.me("trim", json!({"op": "resize", "clip": clip, "edge": edge, "delta": by}));
        assert_eq!(t["applied_f"].as_i64().unwrap().abs(), 30, "{t}");
    }
    same("pulled");
    // and all of that is what was made: red
    for (f, p) in [21, 29, 49, 300, 315, 329].iter().zip(m.k.pictures(&[21, 29, 49, 300, 315, 329])) {
        let px = floats(&p[(90 * 320 + 160) * 16..][..12]);
        assert!(px[0] > 0.1 && px[1] < px[0] * 0.5 && px[2] < px[0] * 0.5, "at {f}: {px:?}");
    }
}
