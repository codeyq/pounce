//! What reaches in from outside, with the program itself: switches at the command line, scripts in JavaScript (a process of its own), clients in Python and
//! JavaScript over MCP. Nothing is opened on a network, no window, no sound.
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

struct Kit {
    /// What Pounce keeps for itself.
    home: PathBuf,
    /// What a person has.
    dir: PathBuf,
}
fn kit(name: &str) -> Kit {
    let all = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("outside-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&all);
    for d in ["home", "dir"] {
        std::fs::create_dir_all(all.join(d)).unwrap();
    }
    let all = all.canonicalize().unwrap();
    Kit { home: all.join("home"), dir: all.join("dir") }
}
impl Kit {
    fn cmd(&self, program: &Path) -> Command {
        let mut c = Command::new(program);
        c.env("POUNCE_HOME", &self.home).env("POUNCE_AUDIO", "null").env("POUNCE_ENCODER_LOCK", "/nonexistent/none").env("POUNCE", env!("CARGO_BIN_EXE_pounce"));
        // (what this version holds back is tested as if it were there: `pn_commands::doors::with_all` for a program that is started)
        c.env("POUNCE_HELD", "there");
        c.stdin(Stdio::null());
        c
    }
    fn pounce(&self, args: &[&str]) -> Output {
        self.cmd(Path::new(env!("CARGO_BIN_EXE_pounce"))).args(args).output().unwrap()
    }
    fn call(&self, tool: &str, a: Value, allow: &str) -> Result<Value, String> {
        let a = a.to_string();
        let mut v = vec!["call", tool, &a];
        if !allow.is_empty() {
            v.extend(["--allow", allow])
        }
        let o = self.pounce(&v);
        if !o.status.success() {
            return Err(String::from_utf8_lossy(&o.stderr).into_owned());
        }
        Ok(serde_json::from_slice(&o.stdout).unwrap_or(Value::Null))
    }
    fn on(&self, what: &str) {
        self.call("prefs", json!({"op": "set", "values": {what: true}}), "connections").unwrap();
    }
    fn js(&self, code: &str) -> Result<Value, String> {
        self.call("script", json!({"op": "run", "lang": "javascript", "code": code, "timeout": 5}), "review")
    }
}
/// A switch is the person's: the command line alone does not turn one on, nor a session that an agent began; with the person's word it stays on.
#[test]
fn the_command_line_alone_switches_nothing_on() {
    let k = kit("switch");
    for s in ["control_surfaces", "osc", "scripts", "links", "hooks", "capture", "mcp_remote"] {
        let e = k.call("prefs", json!({"op": "set", "values": {s: true}}), "").unwrap_err();
        assert!(e.contains("--allow connections") && e.contains("Nothing was changed"), "{s}: {e}");
    }
    let e = k.call("prefs", json!({"op": "set", "values": {"mcp.remote": true}}), "review,assistants").unwrap_err();
    assert!(e.contains("mcp_remote"), "{e}");
    let o = {
        let mut c = k.cmd(Path::new(env!("CARGO_BIN_EXE_pounce"))).arg("run").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        c.stdin.take().unwrap().write_all(b"{\"tool\": \"prefs\", \"args\": {\"op\": \"set\", \"values\": {\"osc\": true}}}\n").unwrap();
        c.wait_with_output().unwrap()
    };
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stdout).contains("only the person"), "{o:?}");
    let get = |s: &str| k.call("prefs", json!({"op": "get", "keys": [s]}), "").unwrap()["settings"][0]["value"].clone();
    assert_eq!(get("osc"), false);
    // a file of settings does not, and has none of them when it is written
    let f = k.dir.join("x.pouncesettings");
    std::fs::write(&f, json!({"pounce_settings": 1, "values": {"osc": true}}).to_string()).unwrap();
    let e = k.call("prefs", json!({"op": "import", "path": f}), "connections").unwrap_err();
    assert!(e.contains("decided on each Mac"), "{e}");
    let g = k.dir.join("y.pouncesettings");
    k.call("prefs", json!({"op": "export", "path": g}), "").unwrap();
    let t = std::fs::read_to_string(&g).unwrap();
    assert!(["control_surfaces", "osc", "scripts", "links", "hooks", "capture", "mcp_remote"].iter().all(|s| !t.contains(&format!("\"{s}\""))), "{t}");
    assert_eq!(get("osc"), false);
    k.on("scripts");
    assert_eq!(get("scripts"), true);
    k.call("prefs", json!({"op": "set", "values": {"scripts": false}}), "").unwrap();
    assert_eq!(get("scripts"), false, "off is off without a word");
    // the remote endpoint is the window's: nothing listens here
    k.on("mcp_remote");
    let o = k.call("remote", json!({"op": "state"}), "").unwrap();
    assert!(o["on"] == true && o["url"].is_null());
    assert!(k.call("remote", json!({"op": "approve", "code": "AAAA-AAAA"}), "").unwrap_err().contains("the person's"));
}
/// JavaScript: every command by its name, refusals as exceptions, the line of what is wrong, nothing but the commands; ended when it does not end.
#[test]
fn javascript_has_the_commands_and_nothing_else() {
    let k = kit("js");
    assert!(k.js("1").unwrap_err().contains("off on this Mac"));
    k.on("scripts");
    assert!(k.call("script", json!({"op": "run", "lang": "javascript", "code": "1"}), "").unwrap_err().contains("nobody has reviewed"));
    let r = k.js("pounce.timeline.create({name: 'A', rate: '25'}); for (const t of [1, 2]) pounce.marker.add({at: String(t)}); print('two', {n: 2}); pounce.marker.list().markers.length").unwrap();
    assert_eq!((&r["result"], &r["printed"], &r["calls"]), (&json!(2), &json!(["two {\"n\":2}"]), &json!(4)), "{r}");
    let r = k.js("Object.keys(TOOLS).every((t) => typeof pounce[t] === 'function' && TOOLS[t].every((o) => typeof pounce[t][o] === 'function')) ? Object.keys(TOOLS).length : 0").unwrap();
    assert_eq!(r["result"], pn_commands::tools::all().len(), "every command of the registry");
    let r = k.js("let w = ''; try { pounce.timeline.activate({timeline: 'none of that name'}) } catch (e) { w = (e instanceof PounceError) + ' ' + e.message } w").unwrap();
    assert!(r["result"].as_str().unwrap().starts_with("true ") && r["result"].as_str().unwrap().contains("none of that name"), "{r}");
    let e = k.js("var a = 1;\n\nnope()").unwrap_err();
    assert!(e.contains("nope") && e.contains("(line 3)"), "{e}");
    let r = k.js("['require', 'process', 'fetch', 'XMLHttpRequest', 'setTimeout', 'importScripts', 'Bun', 'Deno', 'WebSocket'].filter((n) => typeof globalThis[n] !== 'undefined')").unwrap();
    assert_eq!(r["result"], json!([]));
    let t = Instant::now();
    let e = k.js("for (;;) {}").unwrap_err();
    assert!(e.contains("did not end within 5 s") && t.elapsed() < Duration::from_secs(60), "{e}");
    // examples run
    let e = k.call("script", json!({"op": "run", "name": "level_dialogue"}), "").unwrap_err();
    assert!(e.contains("no active timeline") && e.contains("(line 4)"), "they come with Pounce: nobody has to review them: {e}");
    // and do what they say
    let level = pn_commands::scripts::EXAMPLES.iter().find(|e| e.0 == "level_dialogue").unwrap().2;
    let r = k.js(&format!("pounce.timeline.create({{name: 'A'}}); pounce.track.set({{track: 'A1', values: {{name: 'Dialogue 1'}}}}); var args = {{db: -9}}; {level}; pounce.param_get({{target: 'track:A1', params: ['volume']}})")).unwrap();
    assert!(r["result"].to_string().contains("-9"), "{r}");
    let queue = pn_commands::scripts::EXAMPLES.iter().find(|e| e.0 == "queue_versions").unwrap().2;
    let r = k.js(&format!("pounce.timeline.create({{name: 'A'}}); pounce.place({{source: {{kind: 'generator', generator: 'solid', duration: '1s'}}, mode: 'append'}}); var args = {{}}; {queue}")).unwrap();
    assert!(r["result"][0].is_string(), "{r}");
}
/// Programs outside: the files that Pounce writes talk to `pounce mcp`, every command is there, and they are agents.
#[test]
fn clients_outside_talk_over_mcp() {
    let k = kit("clients");
    let dir = k.dir.join("client");
    std::fs::create_dir_all(&dir).unwrap();
    let (py, js) = (dir.join("pounce.py"), dir.join("pounce.js"));
    for (lang, f) in [("python", &py), ("javascript", &js)] {
        k.call("script", json!({"op": "client", "lang": lang, "path": f}), "").unwrap_or_else(|e| panic!("{e}"));
    }
    let n = pn_commands::tools::all().len();
    if let Some(p) = pn_commands::scripts::python() {
        let code = "import sys; sys.path.insert(0, sys.argv[1]); import pounce, keyword\nwith pounce.connect() as p:\n    p.timeline.create(name='B')\n    print(p.project_get()['timelines'][0]['name'])\n    try:\n        p.prefs.set(values={'osc': True})\n        print('went through')\n    except pounce.PounceError as e:\n        print('refused', 'only the person' in str(e))\n    print(len(pounce.TOOLS), all(callable(getattr(getattr(p, t), o + '_' if keyword.iskeyword(o) else o)) for t, l in pounce.TOOLS.items() for o in l))\n    print([h['actor'] for h in p.history.list()['history']][-1] if 'history' in p.history.list() else p.history.list())\n";
        let o = k.cmd(&p).args(["-I", "-c", code]).arg(&dir).output().unwrap();
        let s = String::from_utf8_lossy(&o.stdout).into_owned();
        assert!(o.status.success(), "{s} {}", String::from_utf8_lossy(&o.stderr));
        let l: Vec<&str> = s.lines().collect();
        assert_eq!((l[0], l[1], l[2]), ("B", "refused True", format!("{n} True").as_str()), "{s}");
        assert!(l[3].contains("agent:pounce-python"), "{s}");
    }
    let node = ["/usr/local/bin/node", "/opt/homebrew/bin/node"].into_iter().map(PathBuf::from).find(|p| p.exists());
    if let Some(node) = node {
        let code = format!("(async () => {{ const {{ connect, TOOLS, PounceError }} = require({:?}); const p = await connect(); await p.timeline.create({{name: 'C'}}); console.log((await p.project_get()).timelines[0].name); try {{ await p.timeline.activate({{timeline: 'nope'}}); }} catch (e) {{ console.log(e instanceof PounceError); }} console.log(Object.keys(TOOLS).length); p.close(); }})()", js.to_string_lossy());
        let o = k.cmd(&node).args(["-e", &code]).output().unwrap();
        let s = String::from_utf8_lossy(&o.stdout).into_owned();
        assert_eq!(s.lines().collect::<Vec<_>>(), ["C", "true", &n.to_string()], "{s} {}", String::from_utf8_lossy(&o.stderr));
    }
}
/// Hooks of renders on the command line: what the person has set up runs, and the program waits for it.
#[test]
fn hooks_run_on_the_command_line() {
    let k = kit("hooks");
    use std::os::unix::fs::PermissionsExt;
    let (f, out) = (k.dir.join("hook.sh"), k.dir.join("got.json"));
    std::fs::write(&f, format!("#!/bin/sh\nsleep 0.5\ncat > '{}'\n", out.display())).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    k.call("hook", json!({"op": "set", "name": "mine", "kind": "script", "path": f, "all_jobs": true}), "").unwrap();
    k.on("hooks");
    assert!(k.call("hook", json!({"op": "review", "name": "mine"}), "").unwrap_err().contains("only the person"));
    k.call("hook", json!({"op": "review", "name": "mine"}), "review").unwrap();
    let wav = k.dir.join("x.wav");
    let ops = [
        json!({"tool": "timeline", "args": {"op": "create", "name": "A"}}),
        json!({"tool": "place", "args": {"source": {"kind": "generator", "generator": pn_model::schemas::GENERATORS[0].id, "duration": "1"}, "mode": "append"}}),
        json!({"tool": "render", "args": {"op": "add", "path": wav, "settings": {"kind": "audio_only", "audio": "pcm16"}}}),
    ];
    let mut c = k.cmd(Path::new(env!("CARGO_BIN_EXE_pounce"))).arg("run").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(ops.iter().map(|o| format!("{o}\n")).collect::<String>().as_bytes()).unwrap();
    let o = c.wait_with_output().unwrap();
    assert!(wav.exists(), "{o:?}");
    let v: Value = serde_json::from_slice(&std::fs::read(&out).unwrap_or_else(|e| panic!("{e}: {o:?}"))).unwrap();
    assert_eq!((v["event"].as_str(), v["job"]["path"].as_str()), (Some("render.after"), Some(&*wav.to_string_lossy())));
}
