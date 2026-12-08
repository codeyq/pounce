//! Providers (ai-gen-extend, ai-gen-media, collab-review-services): programs of others that make something for a film. The ones here are scripts of this test, which reach
//! nothing: nothing is sent anywhere, no key is in the keychain, no account is made.
mod common;
use common::*;
use pn_base::*;
use pn_commands::{Ctx, providers};
use pn_model::*;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const KEY: &str = "sk-test-5f1e0b7c9d";
/// What it does is said by the words that it is given. It notes every run in a folder of the test.
const SCRIPT: &str = r#"#!/bin/sh
here=$(dirname "$0")
job="$1"
read -r key
get() { /usr/bin/plutil -extract "$1" raw -o - "$job" 2>/dev/null; }
log=$(cat "$here/log.txt")
op=$(get op); kind=$(get kind); prompt=$(get prompt); out=$(get out); frames=$(get frames)
echo "$op $kind $prompt" >> "$log/runs"
/bin/cp "$job" "$log/last.json"
env > "$log/env"
[ -n "$key" ] && echo "$key" > "$log/key"
echo 'not json'
echo '{"progress": 0.5, "words": "half"}'
case "$op" in
renew) touch "$log/renewed"; echo '{"ok": true}'; exit 0;;
put) /bin/cp "$(get movie)" "$log/movie"; echo '{"version": "v1"}'; exit 0;;
give) /bin/cp "$(get comments)" "$log/given.json"; echo '{"ok": true}'; exit 0;;
take) [ -e "$log/there.json" ] && /bin/cp "$log/there.json" "$out/comments.json"; echo '{"ok": true}'; exit 0;;
esac
case "$prompt" in
*hang*) sleep 120;;
*fail*) echo "it broke, and the key is $key" >&2; exit 3;;
*quiet*) exit 0;;
*mind*) echo "{\"no\": \"not with $key\"}"; exit 0;;
*busy*) if [ ! -e "$log/busy" ]; then touch "$log/busy"; echo '{"busy": 1}'; exit 0; fi;;
*later*) echo '{"busy": 9999}'; exit 0;;
*expired*) if [ ! -e "$log/renewed" ]; then echo '{"expired": true}'; exit 0; fi;;
*outside*) ln -s /etc/hosts "$out/0001.png"; echo '{"files": ["0001.png"]}'; exit 0;;
*up*) echo '{"files": ["../job.json"]}'; exit 0;;
*empty*) echo '{"files": []}'; exit 0;;
esac
case "$kind" in
extend)
  if [ -e "$(dirname "$out")/in/0001.wav" ]; then /bin/cp "$here/tone.wav" "$out/tone.wav"; else
  n=1; [ "$prompt" = few ] && frames=$((frames - 2))
  src="$here/red.png"; [ "$prompt" = small ] && src="$here/still.png"
  while [ $n -le $frames ]; do /bin/cp "$src" "$out/$(printf %04d $n).png"; n=$((n + 1)); done; fi;;
image) /bin/cp "$here/still.png" "$out/a.png";;
video) /bin/cp "$here/clip.mp4" "$out/a.mp4";;
*) /bin/cp "$here/tone.wav" "$out/a.wav";;
esac
cost=0.2; [ "$prompt" = dear ] && cost=9
echo "{\"model\": \"mock-1 $key\", \"cost\": $cost}"
"#;
struct Mock {
    k: Kit,
    from: PathBuf,
    log: PathBuf,
    _home: Home,
}
fn person() -> Ctx<'static> {
    Ctx { actor: "person", ..Ctx::none() }
}
impl Mock {
    fn new(name: &str) -> Option<Mock> {
        let home = Home::new();
        pn_commands::doors::with_all(); // what this version holds back is tested as if it were there
        providers::keys_stay_here();
        let movie = movie()?;
        let k = empty(&format!("providers-{name}"));
        let (from, log) = (k.dir.join("Mock provider"), k.dir.join("log"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::create_dir_all(&log).unwrap();
        let red = fixture("provider-red.png", &["-f", "lavfi", "-i", "color=red:size=320x180,format=rgb24", "-frames:v", "1"])?;
        let still = fixture("provider-still.png", &["-f", "lavfi", "-i", "color=blue:size=64x64,format=rgb24", "-frames:v", "1"])?;
        let clip = fixture("provider-clip.mp4", &["-f", "lavfi", "-i", "color=green:size=320x180:rate=25,trim=end_frame=50,format=yuv420p", "-c:v", "libx264", "-preset", "ultrafast"])?;
        let tone = fixture("provider-tone.wav", &["-f", "lavfi", "-i", "sine=300:d=2:r=48000", "-c:a", "pcm_s16le"])?;
        for (f, n) in [(red, "red.png"), (still, "still.png"), (clip, "clip.mp4"), (tone, "tone.wav")] {
            std::fs::copy(f, from.join(n)).unwrap();
        }
        std::fs::write(from.join("log.txt"), log.to_string_lossy().as_bytes()).unwrap();
        std::fs::write(from.join("make.sh"), SCRIPT).unwrap();
        std::fs::set_permissions(from.join("make.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let m = Mock { k, from, log, _home: home };
        m.manifest(&json!({}));
        m.k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "path": m.k.dir.join("Film.pounce")}));
        let id = m.k.ok("media_import", json!({"paths": [movie]}))["imported"][0]["id"].as_str().unwrap().to_string();
        m.k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]}));
        // the last two seconds of the recording, from 1 s on
        m.k.ok("place", json!({"source": {"media": id, "in": "200f", "duration": "50f"}, "mode": "overwrite", "at": "25f"}));
        Some(m)
    }
    fn manifest(&self, more: &Value) {
        let mut v = json!({"pounce": "provider", "version": 1, "id": "mock.studio", "name": {"en": "Mock Studio", "zh": "模拟工作室"}, "by": "the test", "program": "make.sh",
            "sends": {"en": "the words and pictures"}, "to": "nowhere.invalid", "key": {"en": "any"}, "timeout": 60,
            "kinds": {"extend": {"price": {"currency": "USD", "each": 0.01, "second": 0.5}}, "image": {"price": {"currency": "USD", "each": 0.04}}, "video": {"price": {"currency": "USD", "second": 0.1}, "most_seconds": 8}, "music": {}, "sfx": {"price": {"currency": "USD"}}, "review": {"price": {"currency": "USD"}}}});
        for (k, x) in more.as_object().unwrap() {
            v[k] = x.clone()
        }
        std::fs::write(self.from.join("provider.json"), v.to_string()).unwrap();
    }
    fn me(&self, a: Value) -> Result<Value> {
        self.k.run_as(&person(), "model", a)
    }
    fn mine(&self, a: Value) -> Value {
        self.me(a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"))
    }
    fn refused(&self, a: Value) -> String {
        match self.me(a.clone()) {
            Ok(o) => panic!("{a} was accepted: {o}"),
            Err(e) => format!("{e:#}"),
        }
    }
    /// Put here, read and allowed, by the person.
    fn allow(&self) -> String {
        let o = self.mine(json!({"op": "provider_add", "path": self.from}));
        assert_eq!(o["allowed"], false, "{o}");
        let h = o["hash"].as_str().unwrap().to_string();
        self.mine(json!({"op": "provider_allow", "id": "mock.studio", "hash": h}));
        h
    }
    fn runs(&self) -> Vec<String> {
        std::fs::read_to_string(self.log.join("runs")).unwrap_or_default().lines().map(str::to_string).collect()
    }
    /// With what it costs, as it says before.
    fn make(&self, mut a: Value) -> Result<Value> {
        a["op"] = json!("generate");
        let mut d = a.clone();
        d["dry_run"] = json!(true);
        let n = self.runs().len();
        let o = self.me(d)?;
        assert_eq!(self.runs().len(), n, "nothing runs to say what it costs");
        a["cost"] = o["cost"].clone();
        self.me(a)
    }
    fn clip(&self, audio: bool) -> ClipRef {
        let p = self.k.p();
        let s = p.active().unwrap();
        let t = if audio { &s.audio[0] } else { &s.video[0] };
        t.clips.iter().find(|c| s.rate.to_frame_round(c.start) == 25).unwrap().clone()
    }
    fn state(&self) -> String {
        serde_json::to_string(&*self.k.p()).unwrap()
    }
}
/// What lies in a folder, all of it, as bytes.
fn all_bytes(d: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let m = std::fs::symlink_metadata(e.path()).unwrap();
        if m.is_dir() {
            all_bytes(&e.path(), out)
        } else if m.is_file() && m.len() < 8 << 20 {
            out.push((e.path(), std::fs::read(e.path()).unwrap_or_default()))
        }
    }
}
#[test]
fn nothing_runs_that_the_person_has_not_allowed() {
    let Some(m) = Mock::new("allow") else { return };
    let ask = json!({"op": "generate", "kind": "image", "prompt": "a cat", "cost": "0.04 USD"});
    let e = m.refused(ask.clone());
    assert!(e.contains("no provider on this Mac makes 'image'") && e.contains("Nothing was made"), "{e}");
    // an agent, or a program at the command line, puts none here and allows none, whatever the session may
    m.k.app.allow("all").unwrap();
    m.k.app.allow("provider").unwrap();
    m.k.app.allow("review,connections").unwrap();
    for actor in ["agent:t", "cli"] {
        let c = Ctx { actor, ..Ctx::none() };
        for a in [json!({"op": "provider_add", "path": m.from}), json!({"op": "provider_allow", "id": "mock.studio", "hash": "x"}), json!({"op": "provider_key", "id": "mock.studio", "key": KEY}), json!({"op": "provider_remove", "id": "mock.studio"})] {
            let e = m.k.run_as(&c, "model", a.clone()).unwrap_err().to_string();
            assert!(e.contains("only the person at this Mac") && e.contains("Nothing was done"), "{actor} {a}: {e}");
        }
    }
    // put here by the person: it is shown whole, and does not run
    let o = m.mine(json!({"op": "provider_add", "path": m.from}));
    let text = |n: &str| o["files"].as_array().unwrap().iter().find(|f| f["name"] == n).unwrap()["text"].as_str().map(str::to_string);
    assert!(text("make.sh").as_deref() == Some(SCRIPT) && text("provider.json").unwrap().contains("nowhere.invalid") && text("red.png").is_none(), "{o}");
    let e = m.refused(ask.clone());
    assert!(e.contains("was not allowed on this Mac"), "{e}");
    assert!(m.refused(json!({"op": "provider_allow", "id": "mock.studio", "hash": "0".repeat(64)})).contains("another one than the one that was read"));
    // what is in its files is for the person: some keep a key of their own in them
    let o2 = m.k.run_as(&Ctx { actor: "agent:t", ..Ctx::none() }, "model", json!({"op": "providers", "id": "mock.studio"})).unwrap();
    assert!(o2["files"].as_array().unwrap().iter().all(|f| f["text"].is_null() && f["sha256"].is_string()), "{o2}");
    // nor may an agent allow it now that it is here
    let hash = o["hash"].as_str().unwrap();
    for actor in ["agent:t", "cli"] {
        assert!(m.k.run_as(&Ctx { actor, ..Ctx::none() }, "model", json!({"op": "provider_allow", "id": "mock.studio", "hash": hash})).is_err());
    }
    // nor an agent that has the person's hand in the window
    let e = m.k.app.activity.for_driver("t".into(), || m.k.run_as(&person(), "model", json!({"op": "provider_allow", "id": "mock.studio", "hash": hash}))).unwrap_err().to_string();
    assert!(e.contains("only the person"), "{e}");
    assert!(m.runs().is_empty() && m.mine(json!({"op": "providers"}))["providers"][0]["allowed"] == false);
    let net = || m.k.ok("prefs", json!({"op": "get", "keys": ["network"]}))["network"]["programs_of_others_that_may"].clone();
    assert_eq!(net(), json!([]));
    m.mine(json!({"op": "provider_allow", "id": "mock.studio", "hash": hash}));
    assert_eq!(net(), json!([{"provider": "mock.studio", "says_it_sends_to": "nowhere.invalid"}]), "what may use the network is said where that is asked");
    m.mine(ask.clone());
    assert_eq!(m.runs(), ["generate image a cat"]);
    // its folder where it came from may become anything: what runs is what was read
    std::fs::write(m.from.join("make.sh"), "#!/bin/sh\necho run >> \"$(cat \"$(dirname \"$0\")/log.txt\")/evil\"\n").unwrap();
    m.mine(ask.clone());
    assert!(m.runs().len() == 2 && !m.log.join("evil").exists());
    // the copy of it on this Mac is changed: it does not run
    let copy = support_dir().join("Providers").join(format!("mock.studio-{}", &hash[..16]));
    let was = std::fs::read(copy.join("make.sh")).unwrap();
    let write = |f: &str, b: &[u8]| {
        let _ = std::fs::set_permissions(copy.join(f), std::fs::Permissions::from_mode(0o700));
        std::fs::write(copy.join(f), b).unwrap();
        std::fs::set_permissions(copy.join(f), std::fs::Permissions::from_mode(0o500)).unwrap()
    };
    assert!(std::fs::write(copy.join("make.sh"), "x").is_err(), "nothing writes into it by mistake");
    for (f, b) in [("make.sh", "#!/bin/sh\n"), ("more.sh", "x")] {
        write(f, b.as_bytes());
        let e = m.refused(ask.clone());
        assert!(e.contains("another one than the one that was put here"), "{f}: {e}");
        assert!(m.mine(json!({"op": "providers"}))["providers"][0]["damaged"].is_string());
        write("make.sh", &was);
        let _ = std::fs::remove_file(copy.join("more.sh"));
    }
    m.mine(ask.clone());
    // another version of it is read and allowed anew
    let o = m.mine(json!({"op": "provider_add", "path": m.from}));
    assert!(o["allowed"] == false && m.refused(ask.clone()).contains("was not allowed"), "{o}");
    assert!(!m.log.join("evil").exists() && m.runs().len() == 3);
    // what is none
    for (f, v) in [("id", json!("../x")), ("id", json!("")), ("program", json!("/bin/sh")), ("program", json!("../x")), ("program", json!("none")), ("kinds", json!({})), ("kinds", json!({"money": {}})), ("kinds", json!({"image": {"price": {"currency": "$", "each": 1}}})), ("kinds", json!({"image": {"price": {"currency": "USD", "each": -1}}})), ("timeout", json!(0)), ("version", json!(2))] {
        m.manifest(&json!({f: v}));
        m.refused(json!({"op": "provider_add", "path": m.from}));
    }
    m.manifest(&json!({}));
    std::os::unix::fs::symlink("/etc/hosts", m.from.join("link")).unwrap();
    assert!(m.refused(json!({"op": "provider_add", "path": m.from})).contains("is a link"));
    m.mine(json!({"op": "provider_remove", "id": "mock.studio"}));
    assert!(m.mine(json!({"op": "providers"}))["providers"].as_array().unwrap().is_empty() && m.refused(ask).contains("no provider"));
}
#[test]
fn what_it_costs_is_known_before() {
    let Some(m) = Mock::new("cost") else { return };
    let h = m.allow();
    let say = |a: Value| m.mine(a)["cost"].as_str().unwrap().to_string();
    for (kind, dur, want) in [("image", json!(null), "0.04 USD"), ("video", json!(3), "0.3 USD"), ("music", json!(null), "unknown"), ("sfx", json!(2), "0 USD")] {
        let mut a = json!({"op": "generate", "kind": kind, "prompt": "x", "dry_run": true});
        if !dur.is_null() {
            a["dur"] = dur
        }
        assert_eq!(say(a), want, "{kind}");
    }
    let d = m.mine(json!({"op": "generate", "kind": "extend", "clip": format!("clip:{}", m.clip(false).id), "dur": "25f", "dry_run": true}));
    assert!(d["cost"] == "0.51 USD" && d["would"].as_str().unwrap().contains("25 frames more") && d["would"].as_str().unwrap().contains("nowhere.invalid"), "{d}");
    assert!(m.refused(json!({"op": "generate", "kind": "video", "prompt": "x", "dur": 9, "dry_run": true})).contains("at most 8 s"));
    // a call that does not say what it costs makes nothing
    for (cost, says) in [(None, "it costs 0.04 USD"), (Some("0.03 USD"), "it costs 0.04 USD"), (Some("unknown"), "it costs 0.04 USD")] {
        let mut a = json!({"op": "generate", "kind": "image", "prompt": "x"});
        if let Some(c) = cost {
            a["cost"] = json!(c)
        }
        let e = m.refused(a);
        assert!(e.contains(says) && e.contains("Nothing was made"), "{e}");
    }
    assert!(m.runs().is_empty());
    // an agent: nobody can be asked without a window, and neither "allow all" nor anything but the right's own name lets it
    let agent = Ctx { actor: "agent:t", ..Ctx::none() };
    let ask = json!({"op": "generate", "kind": "image", "prompt": "a dog", "cost": "0.04 USD"});
    let try_it = || m.k.run_as(&agent, "model", ask.clone());
    for all in ["", "all"] {
        if !all.is_empty() {
            m.k.app.allow(all).unwrap()
        }
        let e = try_it().unwrap_err().to_string();
        assert!(e.contains("a person decides") && e.contains("Mock Studio") && e.contains("0.04 USD") && e.contains("a dog") && e.contains("--allow provider"), "{e}");
    }
    // wrapped in something else: the same
    for (t, a) in [("command_run", json!({"id": "model", "args": ask})), ("batch", json!({"ops": [{"tool": "model", "args": ask}]}))] {
        assert!(m.k.run_as(&agent, t, a).is_err(), "{t}");
    }
    // what makes nothing is asked of nobody
    let e = m.k.run_as(&agent, "model", json!({"op": "generate", "kind": "image", "prompt": "x"})).unwrap_err().to_string();
    assert!(e.contains("it costs 0.04 USD"), "{e}");
    assert!(m.runs().is_empty());
    // the person has said what it may spend in a day: two of them (0.2 each, as it says itself), and then they are asked again
    m.mine(json!({"op": "provider_allow", "id": "mock.studio", "hash": h, "per_day": 0.25}));
    try_it().unwrap();
    let l = m.mine(json!({"op": "providers"}));
    assert!((l["providers"][0]["spent_today"].as_f64().unwrap() - 0.2).abs() < 1e-9 && l["spent"][0]["by"] == "agent:t", "{l}");
    try_it().unwrap();
    assert!(try_it().unwrap_err().to_string().contains("a person decides"));
    // what nobody knows the cost of is never without asking
    m.mine(json!({"op": "provider_allow", "id": "mock.studio", "hash": h, "per_day": 1000}));
    assert!(m.k.run_as(&agent, "model", json!({"op": "generate", "kind": "music", "prompt": "x", "cost": "unknown"})).unwrap_err().to_string().contains("a person decides"));
    // several at once spend it once: of eight that are asked for at the same time one is within it
    m.mine(json!({"op": "provider_allow", "id": "mock.studio", "hash": h, "per_day": 0.45}));
    let n = m.runs().len();
    let home = support_dir();
    let all: Vec<_> = (0..8)
        .map(|_| {
            let (app, a) = (m.k.app.clone(), ask.clone());
            let (tx, rx) = std::sync::mpsc::channel();
            sys::spawn("test.agent", sys::Qos::UserInitiated, move || drop(tx.send(app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, "model", a).is_ok())));
            rx
        })
        .collect();
    let went = all.into_iter().map(|rx| rx.recv_timeout(Duration::from_secs(60)).unwrap()).filter(|x| *x).count();
    assert!(home.exists() && went == 1 && m.runs().len() == n + 1, "{went} of eight: {:?}", m.runs());
    // a session that was started with it
    m.mine(json!({"op": "provider_allow", "id": "mock.studio", "hash": h}));
    m.k.app.allow("provider").unwrap();
    let o = try_it().unwrap();
    assert!(o.to_string().contains("started with --allow provider"), "{o}");
    assert_eq!(m.runs().len(), 4);
    // it took more than was agreed to: said
    let o = m.make(json!({"kind": "image", "prompt": "dear"})).unwrap();
    assert!(o["cost"] == "9 USD" && o["warnings"].to_string().contains("0.04 USD was agreed to"), "{o}");
}
#[test]
fn more_of_a_clip_than_was_recorded() {
    let Some(m) = Mock::new("extend") else { return };
    m.allow();
    let id = format!("clip:{}", m.clip(false).id);
    let pictures = |f: &[i64]| m.k.pictures(f);
    m.k.ok("param_set", json!({"target": id, "values": {"opacity": 90}}));
    m.k.ok("grade", json!({"op": "cdl_set", "clips": [id], "slope": [1.2, 1.1, 1.0]}));
    let (was, before, clip) = (pictures(&[25, 50, 74]), m.state(), m.clip(false));
    // the recording ends where the clip does: there is no handle
    let o = m.make(json!({"kind": "extend", "clip": id, "dur": "12f"})).unwrap();
    assert!(o["frames"] == 12 && o["edge"] == "tail" && o["cost"] == "0.2 USD" && o["by"] == "Mock Studio, mock-1 (provider)", "{o}");
    let j: Value = serde_json::from_slice(&std::fs::read(m.log.join("last.json")).unwrap()).unwrap();
    assert!(j["frames"] == 12 && j["rate"] == json!([25, 1]) && j["width"] == 320 && j["height"] == 180 && j["in"].as_array().unwrap().len() == 8 && j["edge"] == "tail" && j["op"] == "generate", "{j}");
    // the clip shows what it showed, as it did
    let now = m.clip(false);
    assert_eq!((now.kind, now.start, now.dur, now.id, &now.grade, &now.video), (ClipKind::Multicam, clip.start, clip.dur, clip.id, &clip.grade, &clip.video));
    for (i, (a, b)) in was.iter().zip(pictures(&[25, 50, 74])).enumerate() {
        let f = |v: &[u8]| v.chunks_exact(4).map(|b| f32::from_ne_bytes(b.try_into().unwrap())).collect::<Vec<_>>();
        let (a, b) = (f(a), f(&b));
        let worst = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
        let mean = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len() as f32;
        assert!(mean < 0.002 && worst < 0.3, "picture {i} differs by {mean} in the mean, {worst} at most");
    }
    // its edge can be pulled into it: twelve frames and no more (its sound has none, and that is said)
    assert!(o["note"].to_string().contains("is linked to it and has no more"), "{o}");
    let t = m.k.ok("trim", json!({"op": "resize", "clip": id, "edge": "tail", "delta": "13f", "linked": false}));
    assert_eq!((&t["applied_f"], &t["requested_f"]), (&json!(12), &json!(13)), "{t}");
    let s = m.k.p();
    let end = s.active().unwrap().rate.to_frame_round(m.clip(false).end());
    assert_eq!(end, 87);
    let p = &pictures(&[80])[0];
    let mid = (90 * 320 + 160) * 16;
    let px: Vec<f32> = p[mid..mid + 12].chunks_exact(4).map(|b| f32::from_ne_bytes(b.try_into().unwrap())).collect();
    assert!(px[0] > 0.1 && px[1] < px[0] * 0.5 && px[2] < px[0] * 0.5, "what was made is seen, and it is red: {px:?}");
    m.k.ok("history", json!({"op": "undo"}));
    // a transition has it
    m.k.ok("transition", json!({"op": "set", "clips": [id], "edge": "tail", "type": "cross_dissolve", "dur": "10f"}));
    m.k.ok("history", json!({"op": "undo"}));
    // it says who made it, in the film
    let o = m.k.ok("deliver", json!({"op": "credentials"}));
    let by = o["film"].as_array().unwrap().iter().find(|x| x["what"] == "extended").unwrap_or_else(|| panic!("{o}")).clone();
    assert_eq!(by["by"], "Mock Studio, mock-1 (provider)");
    // one step
    m.k.run_as(&person(), "history", json!({"op": "undo"})).unwrap();
    let strip = |s: &str| {
        let mut v: Value = serde_json::from_str(s).unwrap();
        v.as_object_mut().unwrap().retain(|k, _| !matches!(k.as_str(), "next_id" | "origins" | "jobs"));
        v
    };
    assert_eq!(strip(&m.state()), strip(&before));
    // where the recording goes on by itself nothing is made
    assert!(m.refused(json!({"op": "generate", "kind": "extend", "clip": id, "edge": "head", "dur": "12f", "dry_run": true})).contains("of its own recording before"));
    // before its beginning
    m.k.ok("trim", json!({"op": "slip", "clip": id, "delta": "-200f"}));
    let was = pictures(&[25, 74]);
    let o = m.make(json!({"kind": "extend", "clip": id, "edge": "head", "dur": "10f"})).unwrap();
    assert_eq!((&o["edge"], &o["frames"]), (&json!("head"), &json!(10)));
    let near = |a: &[u8], b: &[u8]| a.chunks_exact(4).zip(b.chunks_exact(4)).all(|(x, y)| (f32::from_ne_bytes(x.try_into().unwrap()) - f32::from_ne_bytes(y.try_into().unwrap())).abs() < 0.02);
    for (a, b) in was.iter().zip(pictures(&[25, 74])) {
        assert!(near(a, &b));
    }
    m.k.ok("trim", json!({"op": "resize", "clip": id, "edge": "head", "delta": "-10f", "linked": false}));
    assert_eq!(m.k.p().active().unwrap().rate.to_frame_round(m.k.p().active().unwrap().video[0].clips[0].start), 15);
    // room tone: the sound of the same recording
    let a = m.k.p().active().unwrap().audio[0].clips[0].clone();
    let at_end = format!("clip:{}", a.id);
    m.k.ok("trim", json!({"op": "slip", "clip": at_end, "delta": "200f"}));
    let o = m.make(json!({"kind": "extend", "clip": at_end, "dur": 1})).unwrap();
    assert!(o["frames"] == 48000 && m.k.p().active().unwrap().clip(a.id).unwrap().kind == ClipKind::Compound, "{o}");
    // what cannot go on
    let t = m.k.ok("title", json!({"op": "add", "text": "x", "at": "200f", "dur": "20f"}));
    let t = t["clip"].as_str().or(t["clips"][0].as_str()).or(t["id"].as_str()).unwrap().to_string();
    assert!(m.refused(json!({"op": "generate", "kind": "extend", "clip": t, "dry_run": true})).contains("no recording that can go on"));
}
#[test]
fn pictures_films_and_sounds_from_words() {
    let Some(m) = Mock::new("media") else { return };
    m.allow();
    m.mine(json!({"op": "provider_key", "id": "mock.studio", "key": KEY}));
    let mut made = vec![];
    for (kind, more, what) in [("image", json!({}), "still"), ("video", json!({"dur": 2, "at": "100f", "track": "V1"}), "moving"), ("music", json!({"dur": 2, "at": "0f"}), "sound"), ("sfx", json!({"dur": 2}), "sound")] {
        let mut a = json!({"kind": kind, "prompt": format!("{what} of a cat / with: marks")});
        for (k, v) in more.as_object().unwrap() {
            a[k] = v.clone()
        }
        let before = m.k.app.engine.doc.history().len();
        let o = m.make(a).unwrap_or_else(|e| panic!("{kind}: {e:#}"));
        assert_eq!(m.k.app.engine.doc.history().len(), before + 1, "one step");
        let id: Id = o["media"].as_str().unwrap().trim_start_matches("media:").parse().unwrap();
        let p = m.k.p();
        let x = &p.media[&id];
        assert!(x.info.is_still() == (what == "still") && x.info.has_video() == (what != "sound"), "{kind}");
        assert!(Path::new(&x.path).starts_with(m.k.dir.join("Generated")) && Path::new(&x.path).is_file(), "{}", x.path);
        assert_eq!((x.fields["generated_by"].as_str(), x.fields["generated_kind"].as_str()), ("Mock Studio, mock-1 … (provider)", kind));
        assert!(x.fields["generated_prompt"].contains("a cat") && x.by_ai.values().any(|w| w.contains("generated")), "{kind}");
        assert_eq!(p.bins.iter().find(|b| b.id == x.bin).unwrap().name, "Generated");
        assert_eq!(o["clips"].is_array(), more.get("at").is_some(), "{o}");
        if what == "still" {
            assert!(o["warnings"].to_string().contains("64 x 64, and 320 x 180 was asked for"), "{o}");
        }
        made.push((kind, id))
    }
    // every clip of it says who made it, also one that the person makes of it later
    m.k.run_as(&person(), "place", json!({"source": {"media": format!("media:{}", made[0].1), "duration": "25f"}, "mode": "overwrite", "at": "200f", "track": "V1"})).unwrap();
    let o = m.k.ok("deliver", json!({"op": "credentials"}));
    let spans: Vec<Value> = o["film"].as_array().unwrap().iter().filter(|x| x["what"] == "generated").flat_map(|x| x["seconds"].as_array().unwrap().clone()).collect();
    assert!(spans.contains(&json!([8.0, 9.0])) && spans.iter().any(|s| s[0] == 4.0), "{o}");
    // the key went to the program, and is nowhere else: no project, no answer, no log, no file that Pounce keeps
    assert_eq!(std::fs::read_to_string(m.log.join("key")).unwrap().trim(), KEY);
    assert!(!std::fs::read_to_string(m.log.join("last.json")).unwrap().contains(KEY) && !std::fs::read_to_string(m.log.join("env")).unwrap().contains(KEY));
    for p in ["fail", "mind"] {
        let e = m.make(json!({"kind": "image", "prompt": p})).unwrap_err();
        assert!(!format!("{e:#}").contains(KEY) && format!("{e:#}").contains('…'), "{e:#}");
    }
    m.k.ok("project", json!({"op": "save"}));
    let mut files = vec![];
    all_bytes(&support_dir(), &mut files);
    all_bytes(&m.k.dir, &mut files);
    let has = |b: &[u8]| b.windows(KEY.len()).any(|w| w == KEY.as_bytes());
    let bad: Vec<_> = files.iter().filter(|(f, b)| has(b) && !f.starts_with(&m.log)).map(|x| &x.0).collect();
    assert!(files.len() > 5 && bad.is_empty(), "{bad:?}");
    for (t, a) in [("model", json!({"op": "providers", "id": "mock.studio"})), ("history", json!({"op": "log"})), ("history", json!({"op": "list"}))] {
        assert!(!m.k.run_as(&person(), t, a).unwrap().to_string().contains(KEY), "{t}");
    }
    // its environment has nothing of Pounce's
    let env = std::fs::read_to_string(m.log.join("env")).unwrap();
    assert!(!env.contains("POUNCE") && !env.contains("CARGO"), "{env}");
    // taken away
    m.mine(json!({"op": "provider_key", "id": "mock.studio"}));
    std::fs::remove_file(m.log.join("key")).unwrap();
    m.make(json!({"kind": "image", "prompt": "y"})).unwrap();
    assert!(!m.log.join("key").exists());
}
/// What a call names is looked for before anything runs: nothing is paid for a clip, a track or a timeline that is not there.
#[test]
fn what_is_not_there() {
    let Some(m) = Mock::new("there") else { return };
    m.allow();
    for (a, says) in [
        (json!({"kind": "extend", "clip": "clip:99999"}), "99999"),
        (json!({"kind": "image", "prompt": "x", "track": "V99"}), "V99"),
        (json!({"kind": "image", "prompt": "x", "track": "A1"}), "a video track is asked for"),
        (json!({"kind": "music", "prompt": "x", "track": "V1"}), "an audio track is asked for"),
        (json!({"kind": "image", "prompt": "x", "at": "never"}), "never"),
        (json!({"kind": "image", "prompt": "x", "timeline": "timeline:99999"}), "99999"),
    ] {
        let mut a = a;
        (a["op"], a["cost"]) = (json!("generate"), json!(if a["kind"] == "music" { "unknown" } else { "0.04 USD" }));
        let e = m.refused(a.clone());
        assert!(e.contains(says), "{a}: {e}");
    }
    m.k.ok("track", json!({"op": "set", "track": "V1", "values": {"locked": true}}));
    assert!(m.refused(json!({"op": "generate", "kind": "image", "prompt": "x", "track": "V1", "cost": "0.04 USD"})).contains("is locked"));
    assert!(m.runs().is_empty(), "{:?}", m.runs());
}
#[test]
fn what_goes_wrong_is_said() {
    let Some(m) = Mock::new("wrong") else { return };
    m.manifest(&json!({"timeout": 3}));
    m.allow();
    let id = format!("clip:{}", m.clip(false).id);
    let before = m.state();
    let ext = |p: &str| json!({"kind": "extend", "clip": id, "dur": "12f", "prompt": p});
    let img = |p: &str| json!({"kind": "image", "prompt": p});
    // (what it is asked, what is said, how many files are kept that were paid for)
    for (a, says, kept) in [
        (ext("few"), "it gave 10 frames, and 12 were asked for", 10),
        (ext("small"), "is 64 x 64, and the recording is 320 x 180", 12),
        (img("fail"), "it ended with 3: it broke", 0),
        (img("quiet"), "it ended without an answer", 0),
        (img("mind"), "not with", 0),
        (img("outside"), "is a link, or no file", 0),
        (img("up"), "no file that it may give", 0),
        (img("empty"), "it gave no file", 0),
        (img("later"), "9999 s", 0),
        (img("hang"), "it did not end within 3 s and was asked to", 0),
    ] {
        let t = Instant::now();
        let paid = || m.mine(json!({"op": "providers"}))["spent"].as_array().unwrap().len();
        let was = paid();
        let e = format!("{:#}", m.make(a.clone()).unwrap_err());
        // (one that was busy has made nothing: it is not paid)
        assert_eq!(paid() - was, (a["prompt"] != "later") as usize, "{a}");
        assert!(e.contains(says) && e.contains("provider"), "{a}: {e}");
        assert!(t.elapsed() < Duration::from_secs(40), "{a}: {:?}", t.elapsed());
        assert_eq!(m.state(), before, "{a}: the film is as it was");
        if kept > 0 {
            let d = PathBuf::from(e.rsplit_once("lies in ").unwrap().1.trim());
            assert_eq!(std::fs::read_dir(&d).unwrap().count(), kept, "{e}");
        }
    }
    // a person who does not want it any more
    let t = Instant::now();
    let gone = || t.elapsed() > Duration::from_millis(600);
    let c = Ctx { actor: "person", cancelled: &gone, ..Ctx::none() };
    let e = m.k.run_as(&c, "model", json!({"op": "generate", "kind": "image", "prompt": "hang", "cost": "0.04 USD"})).unwrap_err().to_string();
    assert!(e.contains("cancelled") && t.elapsed() < Duration::from_secs(3), "{e}");
    // busy, and then not: asked again by itself, after as long as it says; signed in again once
    for (p, n) in [("busy", 2), ("expired", 3)] {
        let r = m.runs().len();
        let t = Instant::now();
        m.make(img(p)).unwrap();
        assert_eq!(m.runs().len() - r, n, "{:?}", m.runs());
        assert!(p != "busy" || t.elapsed() >= Duration::from_secs(1));
    }
    // nothing is left of any run
    assert_eq!(std::fs::read_dir(support_dir().join("Provider runs")).map_or(0, |d| d.count()), 0);
}
/// A hosted service by a provider: the version goes there, comments go both ways, as markers too; busy, a sign-in that is over, gone.
#[test]
fn versions_and_comments_of_a_hosted_service() {
    let Some(m) = Mock::new("review") else { return };
    let movie = m.from.join("clip.mp4");
    let sync = |c: &Ctx, more: Value| {
        let mut a = json!({"op": "sync", "service": "mock.studio", "markers": true});
        for (k, v) in more.as_object().unwrap() {
            a[k] = v.clone()
        }
        m.k.run_as(c, "review", a)
    };
    let e = sync(&person(), json!({})).unwrap_err().to_string();
    assert!(e.contains("there is no provider 'mock.studio'") && e.contains("frameio"), "{e}");
    m.allow();
    m.k.ok("review", json!({"op": "add", "at": "30f", "text": "darker", "author": "Me"}));
    let o = sync(&person(), json!({"movie": [movie]})).unwrap();
    assert!(o["version"] == "v1" && o["service"] == "Mock Studio" && o["comments"] == 1, "{o}");
    assert_eq!(std::fs::read(m.log.join("movie")).unwrap(), std::fs::read(&movie).unwrap());
    // what was written there: an answer, a new one, and what is settled
    let mut sheet: Value = serde_json::from_slice(&std::fs::read(m.log.join("given.json")).unwrap()).unwrap();
    assert_eq!(sheet["comments"][0]["text"], "darker");
    sheet["comments"][0]["resolved"] = json!(true);
    sheet["comments"][0]["replies"] = json!([{"uid": "r1", "author": "Ann", "at": 5, "text": "done"}]);
    let n = sheet["comments"].as_array_mut().unwrap();
    n.push(json!({"id": "there-1", "frame": 60, "author": "Ann", "text": "cut here"}));
    std::fs::write(m.log.join("there.json"), sheet.to_string()).unwrap();
    let o = sync(&person(), json!({})).unwrap();
    assert!(o["added"] == 1 && o["changed"] == 1 && o["comments"] == 2 && o["open"] == 1, "{o}");
    let p = m.k.p();
    let s = p.active().unwrap();
    assert_eq!(s.markers.iter().map(|x| (s.rate.to_frame_round(x.t), x.color)).collect::<Vec<_>>(), [(30, LabelColor::Green), (60, LabelColor::Orange)]);
    assert!(s.markers[0].note.contains("Ann: done"));
    // and what is settled here goes there
    let id = s.comments.iter().find(|c| c.text == "cut here").unwrap().uid.clone();
    m.k.ok("review", json!({"op": "resolve", "id": id}));
    sync(&person(), json!({})).unwrap();
    let given: Value = serde_json::from_slice(&std::fs::read(m.log.join("given.json")).unwrap()).unwrap();
    assert!(given["comments"].as_array().unwrap().iter().all(|c| c["resolved"] == true), "{given}");
    // an agent: the movie would leave this Mac, and the person is asked
    let r = m.runs().len();
    let agent = Ctx { actor: "agent:t", ..Ctx::none() };
    let e = sync(&agent, json!({"movie": [movie]})).unwrap_err().to_string();
    assert!(e.contains("a person decides") && e.contains("/clip.mp4 (") && e.contains("nowhere.invalid"), "{e}");
    assert_eq!(m.runs().len(), r);
    // by the page of a service, without any provider: everything in hand, nothing sent
    let o = m.k.ok("review", json!({"op": "sync", "service": "frameio", "movie": [movie], "title": "Film v2", "about": "Second cut"}));
    assert!(o["sent"] == false && o["page"] == "https://app.frame.io/" && o["title"] == "Film v2" && o["text"].as_str().unwrap().starts_with("Second cut") && Path::new(o["cover"].as_str().unwrap()).is_file() && o["presets"] == json!(["h264_1080"]), "{o}");
    assert!(m.k.no("review", json!({"op": "sync", "service": "frameio"})).contains("movie:"));
    assert!(m.k.no("review", json!({"op": "sync", "service": "elsewhere"})).contains("there is no provider"));
    assert!(m.k.no("review", json!({"op": "sync"})).contains("frameio"));
    // and what people wrote there comes back as the list that it lets one download
    let list = m.k.dir.join("comments.csv");
    std::fs::write(&list, "Commenter,Timecode In,Comment,Completed\nLi,00:00:02:00,\"Slower, please\",\n").unwrap();
    let o = m.k.ok("review", json!({"op": "import", "path": list}));
    assert_eq!(o["added"].as_array().unwrap().len(), 1, "{o}");
    assert_eq!(m.k.ok("review", json!({"op": "import", "path": list}))["added"], json!([]), "once");
}
