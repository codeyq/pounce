//! H1, H2 and H13 of V-6, round 17, and what lies beside them: what `pounce call` and `pounce run` do with the film of `-p`. The real program.
mod client;
use client::Rig;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

struct Said {
    code: i32,
    out: String,
    err: String,
}
fn program(r: &Rig) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_pounce"));
    sealed(&mut c, r);
    c
}
fn sealed(c: &mut Command, r: &Rig) {
    std::fs::create_dir_all(r.dir.join("person")).unwrap();
    c.current_dir(&r.dir).env("POUNCE_HOME", &r.home).env("HOME", r.dir.join("person")).env("POUNCE_AUDIO", "null").env("POUNCE_ENCODER_LOCK", "/nonexistent/none");
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
}
fn over(mut p: Child) -> Said {
    drop(p.stdin.take());
    let o = p.wait_with_output().unwrap();
    use std::os::unix::process::ExitStatusExt;
    let code = o.status.code().unwrap_or_else(|| 128 + o.status.signal().unwrap_or(0));
    Said { code, out: String::from_utf8_lossy(&o.stdout).into(), err: String::from_utf8_lossy(&o.stderr).into() }
}
fn pounce(r: &Rig, args: &[&str], stdin: &[u8]) -> Said {
    let mut p = program(r).args(args).spawn().unwrap();
    let _ = p.stdin.as_mut().unwrap().write_all(stdin);
    over(p)
}
fn lines(ops: &[(&str, Value)]) -> String {
    ops.iter().map(|(t, a)| format!("{}\n", json!({"tool": t, "args": a}))).collect()
}
fn run(r: &Rig, film: &Path, ops: &[(&str, Value)]) -> Said {
    pounce(r, &["run", "-p", s(film)], lines(ops).as_bytes())
}
fn call(r: &Rig, film: &Path, tool: &str, a: Value) -> Said {
    pounce(r, &["call", tool, &a.to_string(), "-p", s(film)], b"")
}
fn s(f: &Path) -> &str {
    f.to_str().unwrap()
}
fn mark(name: &str) -> (&'static str, Value) {
    ("marker", json!({"op": "add", "at": "3", "name": name}))
}
fn timeline() -> (&'static str, Value) {
    ("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}))
}
/// A sound: nothing is encoded by the hardware.
fn rendered(f: &Path) -> (&'static str, Value) {
    ("render", json!({"op": "add", "path": f, "settings": {"kind": "audio_only", "audio": "pcm24"}}))
}
fn project(a: Value) -> (&'static str, Value) {
    ("project", a)
}
/// The markers of a project file.
fn marks(f: &Path) -> Vec<String> {
    let v: Value = std::fs::read(f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let all = v["sequences"].as_object().into_iter().flat_map(|s| s.values()).flat_map(|s| s["markers"].as_array().cloned().unwrap_or_default());
    let mut n: Vec<String> = all.filter_map(|m| m["name"].as_str().map(String::from)).collect();
    n.sort();
    n
}
fn bytes(f: &Path) -> Vec<u8> {
    std::fs::read(f).unwrap_or_default()
}
/// What lies in the folder of the films, and below.
fn films(r: &Rig) -> BTreeMap<PathBuf, Vec<u8>> {
    r.library().into_iter().filter(|f| f.0.starts_with(r.dir.join("films"))).collect()
}
/// Unsaved work of the library, by its markers.
fn kept(r: &Rig) -> BTreeMap<PathBuf, Vec<String>> {
    let d = std::fs::read_dir(r.home.join("Autosave")).into_iter().flatten().flatten().map(|e| e.path());
    d.filter(|f| f.extension().is_some_and(|x| x == "pounce")).map(|f| (f.clone(), marks(&f))).collect()
}
/// Another film.
fn other(r: &Rig, name: &str) -> PathBuf {
    let g = r.dir.join(format!("films/{name}.pounce"));
    let mut m = r.session("maker");
    m.call("project", json!({"op": "new", "name": name, "path": g}));
    m.call("timeline", json!({"op": "create", "name": name, "rate": "25", "size": [320, 180]}));
    m.call("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4s"}}));
    m.call("project", json!({"op": "save"}));
    m.end("client gone");
    g
}
/// What somebody left in no file.
fn left(r: &Rig, film: &Path, who: &str, name: &str) -> PathBuf {
    let mut m = r.session(who);
    m.call("project", json!({"op": "open", "path": film}));
    m.call("marker", json!({"op": "add", "at": "1", "name": name}));
    let f = m.kept(name);
    m.end("client gone");
    f
}
/// Work that could not be saved is kept, and where is said.
fn told(r: &Rig, x: &Said, name: &str) -> Result<(), String> {
    let k = kept(r);
    let Some(f) = k.iter().find(|k| k.1.iter().any(|n| n == name)).map(|k| k.0) else { return Err(format!("{name} is kept nowhere ({k:?})")) };
    if x.code == 0 || !x.err.contains(s(f)) { Err(format!("exit {}, {} is not said: {}", x.code, f.display(), x.err)) } else { Ok(()) }
}

// ------------------------------------------------------------------ H1
/// The film of -p gets what is made of itself, and nothing else is written. What was made of others is kept and said.
#[test]
fn the_film_gets_its_own_work_alone() {
    let mut bad: Vec<String> = vec![];
    type Ops = Vec<(&'static str, Value)>;
    // (name, what is called, where A and B are in the end ("" = kept), exit 0)
    let cases: Vec<(&str, Box<dyn Fn(&Rig, &Path, &Path) -> Ops>, &str, bool)> = vec![
        ("an edit", Box::new(|_, _, _| vec![mark("A")]), "film", true),
        ("save_as", Box::new(|_, f, _| vec![project(json!({"op": "save_as", "path": f.with_file_name("v2.pounce")})), mark("A")]), "", false),
        ("save_as and save", Box::new(|_, f, _| vec![project(json!({"op": "save_as", "path": f.with_file_name("v2.pounce")})), mark("A"), project(json!({"op": "save"}))]), "v2", true),
        ("save_as alone", Box::new(|_, f, _| vec![mark("A"), project(json!({"op": "save_as", "path": f.with_file_name("v2.pounce")}))]), "v2", true),
        ("open another", Box::new(|_, _, g| vec![project(json!({"op": "open", "path": g})), mark("A")]), "", false),
        ("open and save another", Box::new(|_, _, g| vec![project(json!({"op": "open", "path": g})), mark("A"), project(json!({"op": "save"}))]), "g", true),
        ("a copy of the film", Box::new(|_, f, _| {
            // (the same identity, another file)
            std::fs::copy(f, f.with_file_name("v2.pounce")).unwrap();
            vec![project(json!({"op": "open", "path": f.with_file_name("v2.pounce")})), mark("A")]
        }), "", false),
        ("render another", Box::new(|_, f, g| vec![project(json!({"op": "open", "path": g})), rendered(&f.with_file_name("x.wav"))]), "nowhere", true),
        ("a look at another", Box::new(|_, _, g| vec![project(json!({"op": "open", "path": g})), ("marker", json!({"op": "list"}))]), "nowhere", true),
        ("new", Box::new(|_, _, _| vec![project(json!({"op": "new"})), timeline(), mark("A")]), "", false),
        ("close", Box::new(|_, _, _| vec![project(json!({"op": "close"})), timeline(), mark("A")]), "", false),
        ("new alone", Box::new(|_, _, _| vec![project(json!({"op": "new"}))]), "nowhere", true),
        ("new with a path", Box::new(|_, f, _| vec![project(json!({"op": "new", "path": f.with_file_name("n.pounce")})), timeline(), mark("A")]), "", false),
        ("recover", Box::new(|r, _, g| vec![project(json!({"op": "recover", "path": left(r, g, "lin", "L")})), mark("A")]), "", false),
        ("back again", Box::new(|_, f, g| vec![project(json!({"op": "open", "path": g})), project(json!({"op": "open", "path": f})), mark("A")]), "film", true),
        ("left behind", Box::new(|_, _, g| vec![mark("A"), project(json!({"op": "open", "path": g}))]), "", false),
        ("left behind and closed", Box::new(|_, _, _| vec![mark("A"), project(json!({"op": "close"}))]), "", false),
        ("another left behind", Box::new(|_, f, g| vec![project(json!({"op": "open", "path": g})), mark("A"), project(json!({"op": "open", "path": f}))]), "", false),
        ("an older version that was looked at", Box::new(|r, f, _| {
            run(r, f, &[mark("old")]);
            vec![project(json!({"op": "open", "path": f, "version": "backup:1"})), ("marker", json!({"op": "list"}))]
        }), "nowhere", true),
        ("a backup", Box::new(|r, f, _| {
            run(r, f, &[mark("old")]);
            vec![project(json!({"op": "open", "path": f.with_file_name(".film.pounce.saves/1.pounce")})), mark("A")]
        }), "", false),
        ("an older version in its place", Box::new(|r, f, _| {
            run(r, f, &[mark("old")]);
            vec![project(json!({"op": "open", "path": f, "version": "backup:1"})), mark("A")]
        }), "film", true),
    ];
    for (n, ops, at, well) in &cases {
        let r = Rig::new(&format!("cli-{}", n.replace(' ', "-")));
        let g = other(&r, "g");
        let ops = ops(&r, &r.film, &g);
        let (was, k) = (films(&r), kept(&r));
        let x = run(&r, &r.film, &ops);
        let mut no = |t: String| bad.push(format!("{n}: {t}\n    {}", x.err.trim().replace('\n', "\n    ")));
        if (x.code == 0) != *well {
            no(format!("exit {}", x.code))
        }
        let now = films(&r);
        for (f, name) in [(r.film.clone(), "film"), (g.clone(), "g"), (r.film.with_file_name("v2.pounce"), "v2"), (r.film.with_file_name("n.pounce"), "n")] {
            let has = marks(&f).contains(&"A".to_string());
            if has != (name == *at) {
                no(format!("A is {}in {name}", if has { "" } else { "not " }))
            }
            // (what the script writes itself)
            let itself = n.starts_with("save_as") && name == "v2" || *n == "new with a path" && name == "n";
            if name != *at && was.get(&f) != now.get(&f) && !itself {
                no(format!("{name} was written"))
            }
        }
        if at.is_empty() && let Err(e) = told(&r, &x, "A") {
            no(e)
        }
        // it is let go of
        if let Some(l) = now.keys().find(|f| s(f).ends_with(".lock")) {
            no(format!("{} stays", l.display()))
        }
        // what was kept before is still kept, as it was
        for (f, m) in &k {
            if marks(f) != *m {
                no(format!("{} is gone or another", f.display()))
            }
        }
        // what was kept and said is all there is, and nothing is kept without a word
        if !at.is_empty() && kept(&r).len() != k.len() {
            no(format!("something is kept: {:?}", kept(&r)))
        }
        if *n == "open another" && !(x.err.contains("g.pounce was edited and not saved (-p writes") && x.err.contains("project(op=save)")) {
            no("what was edited is not named".into())
        }
        if *n == "an older version in its place" && !x.err.contains("is kept") {
            no("what stood in the film is not named".into())
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// One call: work that is taken up is not written by a look, nor taken away.
#[test]
fn a_call_that_takes_up_work_writes_nothing() {
    let r = Rig::new("cli-recover");
    let k = left(&r, &r.film, "lin", "L");
    let (was, state) = (films(&r), bytes(&k));
    let x = call(&r, &r.film, "project", json!({"op": "recover", "path": k}));
    assert!(films(&r) == was, "{}", x.err);
    assert!(bytes(&k) == state, "the work is gone: {}", x.err);
    assert!(x.code == 0 && x.out.contains("belongs_to"), "{} {}", x.out, x.err);
    // and goes into its film when that is asked for
    let x = run(&r, &r.film, &[project(json!({"op": "recover", "path": k})), project(json!({"op": "save_as", "path": r.film, "overwrite": true})), mark("A")]);
    assert!(x.code == 0 && marks(&r.film) == ["A", "L"], "{:?} {}", marks(&r.film), x.err);
    // a call saves its film as a run does
    let x = call(&r, &r.film, mark("B").0, mark("B").1);
    assert!(x.code == 0 && marks(&r.film) == ["A", "B", "L"], "{}", x.err);
    // what it copied has its work, and the film stays
    let was = bytes(&r.film);
    let x = call(&r, &r.film, "project", json!({"op": "save_as", "path": r.film.with_file_name("v2.pounce")}));
    assert!(x.code == 0 && bytes(&r.film) == was && marks(&r.film.with_file_name("v2.pounce")) == ["A", "B", "L"], "{}", x.err);
}
// ------------------------------------------------------------------ H2
/// A film that is not there is not made by the way: not by a look, not by an edit, under no name.
#[test]
fn a_film_that_is_not_there_is_not_made() {
    let r = Rig::new("cli-missing");
    let film = |n: &str| r.dir.join(n);
    std::os::unix::fs::symlink(film("films/nothing.pounce"), film("films/dangling.pounce")).unwrap();
    let was = films(&r);
    let top = || std::fs::read_dir(&r.dir).unwrap().flatten().map(|e| e.file_name()).collect::<std::collections::BTreeSet<_>>();
    std::fs::create_dir_all(r.dir.join("person")).unwrap();
    let before = top();
    let mut bad: Vec<String> = vec![];
    for name in ["films/fiml.pounce", "no/such/folder/film.pounce", "films/new.txt", "films/film", "films/dangling.pounce", ""] {
        let f = if name.is_empty() { String::new() } else { s(&film(name)).to_string() };
        let mut ways: Vec<(String, Said)> = vec![];
        for (t, a) in [("project_get", json!({})), ("marker", json!({"op": "list"})), timeline(), ("project", json!({"op": "save"}))] {
            ways.push((format!("call {t}"), pounce(&r, &["call", t, &a.to_string(), "-p", &f], b"")));
        }
        ways.push(("run".into(), pounce(&r, &["run", "-p", &f], lines(&[timeline(), mark("A")]).as_bytes())));
        ways.push(("run of nothing".into(), pounce(&r, &["run", "-p", &f], b"")));
        ways.push(("shot".into(), pounce(&r, &["shot", "shots", "-p", &f], b"")));
        ways.push(("mcp".into(), pounce(&r, &["mcp", "-p", &f], b"")));
        for (w, x) in ways {
            if x.code == 0 || !x.out.is_empty() {
                bad.push(format!("{w} -p {name:?}: exit {}, {:?}", x.code, x.out.chars().take(60).collect::<String>()))
            }
            if films(&r) != was || top() != before {
                bad.push(format!("{w} -p {name:?}: something was made"));
                for f in films(&r).keys().filter(|f| !was.contains_key(*f)) {
                    let _ = std::fs::remove_file(f);
                }
                let _ = std::fs::remove_dir_all(film("no"));
                let _ = std::fs::remove_dir_all(film("shots"));
            }
            if !name.is_empty() && !name.contains("dangling") && !(x.err.contains("--new") && x.err.contains("is not there")) {
                bad.push(format!("{w} -p {name:?}: exit {}: {}", x.code, x.err.trim()))
            }
        }
    }
    // what is near is named
    let x = pounce(&r, &["call", "project_get", "-p", s(&film("films/fiml.pounce"))], b"");
    if !x.err.contains("film.pounce") {
        bad.push(format!("near: {}", x.err))
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// It is made by saying so, once; everything after that is as with any film.
#[test]
fn a_film_is_made_by_saying_so() {
    let r = Rig::new("cli-new");
    let a = r.dir.join("films/a.pounce");
    let x = pounce(&r, &["run", "-p", s(&a), "--new"], lines(&[timeline(), mark("A")]).as_bytes());
    assert!(x.code == 0 && marks(&a) == ["A"], "{} {}", x.out, x.err);
    // not twice, and not over a film
    for f in [&a, &r.film] {
        let was = bytes(f);
        let x = pounce(&r, &["run", "--new", "-p", s(f)], lines(&[timeline(), mark("B")]).as_bytes());
        assert!(x.code != 0 && bytes(f) == was && x.err.contains("exists") && !x.err.contains("--new"), "{}", x.err);
    }
    let x = call(&r, &a, mark("B").0, mark("B").1);
    assert!(x.code == 0 && marks(&a) == ["A", "B"], "{}", x.err);
    // in a call, in a folder that comes with it, without an ending; also when nothing is done in it
    let b = r.dir.join("new folder/b");
    let x = pounce(&r, &["call", "project_settings", r#"{"op":"set","values":{"rate":"50"}}"#, "--new", "-p", s(&b)], b"");
    assert!(x.code == 0 && b.with_extension("pounce").is_file() && !b.exists(), "{}", x.err);
    let c = r.dir.join("films/c.pounce");
    let x = pounce(&r, &["run", "-p", s(&c), "--new"], b"");
    assert!(x.code == 0 && c.is_file(), "{}", x.err);
    // or by the command, without -p
    let d = r.dir.join("films/d.pounce");
    let x = pounce(&r, &["call", "project", &json!({"op": "new", "path": d}).to_string()], b"");
    assert!(x.code == 0 && d.is_file(), "{}", x.err);
    let e = r.dir.join("films/e.pounce");
    let x = pounce(&r, &["run"], lines(&[project(json!({"op": "new", "path": e})), timeline(), mark("E"), project(json!({"op": "save"}))]).as_bytes());
    assert!(x.code == 0 && marks(&e) == ["E"], "{}", x.err);
}
/// Arguments that mean nothing are refused before anything is done.
#[test]
fn arguments_that_are_not_understood_do_nothing() {
    let r = Rig::new("cli-args");
    let ops = r.dir.join("ops.jsonl");
    std::fs::write(&ops, lines(&[mark("A")])).unwrap();
    let was = films(&r);
    let f = s(&r.film);
    let m = mark("A").1.to_string();
    let mut bad = vec![];
    for (args, word) in [
        (vec!["run", "-p", f, s(&ops)], "ops.jsonl"),
        (vec!["run", s(&ops)], "ops.jsonl"),
        (vec!["call", "marker", &m, "more", "-p", f], "more"),
        (vec!["call", "marker", &m, "-p"], "-p takes a film"),
        (vec!["call", "marker", &m, "-p", f, "-p", f], "twice"),
        (vec!["call", "project_get", "--new"], "none is named"),
        (vec!["run", "--new"], "none is named"),
        (vec!["call", "-p", f], "tool"),
        (vec!["call", "nope", "-p", f], "unknown tool"),
        (vec!["shot", "a.png", "b.png", "-p", f], "b.png"),
        (vec!["shot", "a.png", "--new", "-p", f], "--new"),
        (vec!["call", "marker", "@ops.json", "-p", f], "JSON"),
    ] {
        let x = pounce(&r, &args, lines(&[mark("B")]).as_bytes());
        if x.code == 0 || x.code > 100 || !x.err.contains(word) || films(&r) != was {
            bad.push(format!("{args:?}: exit {}, written {}: {}", x.code, films(&r) != was, x.err.trim()));
        }
        let _ = std::fs::remove_dir_all(r.film.with_file_name(".film.pounce.saves"));
        for (f, b) in &was {
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, b).unwrap()
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
// ------------------------------------------------------------------ beside them
/// A line that fails costs that line, whatever is wrong with it; what the others did is in the film, and that is said.
#[test]
fn a_line_that_fails_costs_that_line() {
    let mut bad = vec![];
    let wrong: [(&str, &[u8]); 5] = [
        ("an error", b"{\"tool\":\"marker\",\"args\":{\"op\":\"remove\",\"id\":99}}\n"),
        ("no JSON", b"{\"tool\":\n"),
        ("no tool", b"{\"args\":{}}\n"),
        ("no UTF-8", b"{\"tool\":\"marker\",\"args\":{\"op\":\"add\",\"at\":\"1\",\"name\":\"\xff\xfe\"}}\n"),
        ("NUL", b"\0\n"),
    ];
    for (n, w) in wrong {
        let r = Rig::new(&format!("cli-line-{}", n.replace(' ', "-")));
        let mut text = lines(&[mark("A")]).into_bytes();
        text.extend_from_slice(w);
        // (the last one without its end)
        text.extend_from_slice(lines(&[mark("B")]).trim_end().as_bytes());
        let x = pounce(&r, &["run", "-p", s(&r.film)], &text);
        if x.code != 1 || marks(&r.film) != ["A", "B"] || !x.out.contains("\"error\"") || !x.err.contains("1 operation") || !x.err.contains("saved") {
            bad.push(format!("{n}: exit {}, {:?}, {}", x.code, marks(&r.film), x.err.trim()))
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// Nobody reads the answers any more: what was asked for is done all the same and is in the film.
#[test]
fn answers_that_nobody_reads_cost_no_work() {
    let r = Rig::new("cli-pipe");
    for (both, args, stdin, name) in [
        (false, vec!["run".to_string(), "-p".into(), s(&r.film).into()], lines(&[mark("A"), ("nope", json!({})), mark("B"), mark("C")]), "C"),
        (true, vec!["run".to_string(), "-p".into(), s(&r.film).into()], lines(&[mark("E"), ("nope", json!({})), mark("F")]), "F"),
        (false, vec!["call".into(), "marker".into(), mark("D").1.to_string(), "-p".into(), s(&r.film).into()], String::new(), "D"),
    ] {
        let mut p = program(&r).args(&args).spawn().unwrap();
        drop(p.stdout.take());
        // (of the errors neither: | head 2>&1)
        if both {
            drop(p.stderr.take())
        }
        p.stdin.as_mut().unwrap().write_all(stdin.as_bytes()).unwrap();
        let x = over(p);
        assert!(marks(&r.film).contains(&name.to_string()), "{args:?}: {:?} exit {} {}", marks(&r.film), x.code, x.err);
        // (a reader that has gone is no error by itself: `pounce call ... | head`; a line that failed is)
        assert!(x.code == i32::from(name != "D") && !x.err.contains("panicked"), "exit {} {}", x.code, x.err);
    }
    assert_eq!(marks(&r.film), ["A", "B", "C", "D", "E", "F"]);
    // no input at all
    let was = films(&r);
    let mut c = Command::new("/bin/sh");
    c.args(["-c", "exec \"$0\" \"$@\" <&-", env!("CARGO_BIN_EXE_pounce"), "run", "-p", s(&r.film)]);
    sealed(&mut c, &r);
    let x = over(c.spawn().unwrap());
    assert!(x.code == 0 && films(&r) == was, "{} {}", x.code, x.err);
}
/// Through a link the film is written and the link stays; hard links are not separated.
#[test]
fn links_stay_what_they_are() {
    let r = Rig::new("cli-links");
    let link = r.dir.join("link.pounce");
    std::os::unix::fs::symlink(&r.film, &link).unwrap();
    let x = run(&r, &link, &[mark("A")]);
    assert!(x.code == 0 && marks(&r.film) == ["A"] && std::fs::read_link(&link).unwrap() == r.film, "{}", x.err);
    let second = r.dir.join("films/second.pounce");
    std::fs::hard_link(&r.film, &second).unwrap();
    let was = bytes(&r.film);
    for how in ["run", "call"] {
        let name = format!("B-{how}");
        let x = if how == "run" { run(&r, &r.film, &[mark(&name)]) } else { call(&r, &r.film, "marker", mark(&name).1) };
        assert!(x.err.contains("hard links") && bytes(&r.film) == was && bytes(&second) == was, "{}", x.err);
        told(&r, &x, &name).unwrap();
    }
    // a look is none of it
    let x = call(&r, &r.film, "project_get", json!({}));
    assert!(x.code == 0 && bytes(&r.film) == was, "{}", x.err);
}
/// The film is open in another process, or was changed, renamed or thrown away meanwhile: nothing is written over, nothing is lost.
#[test]
fn a_film_that_is_not_to_be_written_is_not() {
    let r = Rig::new("cli-held");
    let mut lin = r.session("lin");
    r.open(&mut lin);
    let was = bytes(&r.film);
    let x = call(&r, &r.film, "project_get", json!({}));
    assert!(x.code == 0 && x.err.contains("open in"), "{} {}", x.code, x.err);
    for how in ["run", "call"] {
        let name = format!("held-{how}");
        let x = if how == "run" { run(&r, &r.film, &[mark(&name)]) } else { call(&r, &r.film, "marker", mark(&name).1) };
        assert!(bytes(&r.film) == was && x.err.contains("is open in"), "{}", x.err);
        told(&r, &x, &name).unwrap();
    }
    lin.end("client gone");
    // while a run has it
    let begin = |name: &str| {
        let mut p = program(&r).args(["run", "-p", s(&r.film)]).spawn().unwrap();
        p.stdin.as_mut().unwrap().write_all(lines(&[mark(name)]).as_bytes()).unwrap();
        let mut b = [0u8; 1];
        p.stdout.as_mut().unwrap().read_exact(&mut b).unwrap();
        p
    };
    let p = begin("changed");
    let mut v: Value = serde_json::from_slice(&was).unwrap();
    v["name"] = json!("changed by somebody");
    let there = serde_json::to_vec_pretty(&v).unwrap();
    std::fs::write(&r.film, &there).unwrap();
    let x = over(p);
    assert!(bytes(&r.film) == there && x.err.contains("changed on disk"), "{}", x.err);
    told(&r, &x, "changed").unwrap();
    // another film was put in its place
    let g = other(&r, "g");
    std::fs::write(&r.film, &was).unwrap();
    let p = begin("swapped");
    std::fs::copy(&g, &r.film).unwrap();
    let x = over(p);
    assert!(bytes(&r.film) == bytes(&g) && x.err.contains("is another project now"), "{}", x.err);
    told(&r, &x, "swapped").unwrap();
    std::fs::write(&r.film, &was).unwrap();
    let p = begin("renamed");
    let new = r.dir.join("films/renamed.pounce");
    std::fs::rename(&r.film, &new).unwrap();
    let x = over(p);
    assert!(x.code == 0 && !r.film.exists() && marks(&new) == ["renamed"], "{}", x.err);
    std::fs::rename(&new, &r.film).unwrap();
    // also when the script has saved it there itself before
    let mut p = begin("renamed again");
    std::fs::rename(&r.film, &new).unwrap();
    p.stdin.as_mut().unwrap().write_all(lines(&[project(json!({"op": "save"})), mark("later")]).as_bytes()).unwrap();
    let x = over(p);
    assert!(x.code == 0 && !r.film.exists() && marks(&new) == ["later", "renamed", "renamed again"], "{:?} {}", marks(&new), x.err);
    std::fs::rename(&new, &r.film).unwrap();
    let p = begin("deleted");
    std::fs::remove_file(&r.film).unwrap();
    let x = over(p);
    assert!(!r.film.exists(), "{}", x.err);
    told(&r, &x, "deleted").unwrap();
}
/// Two at once: each edit is in the film, or kept and said.
#[test]
fn two_runs_at_once_lose_nothing() {
    let r = Rig::new("cli-two");
    for round in 0..4 {
        let begin = |name: &str| {
            let mut p = program(&r).args(["run", "-p", s(&r.film)]).spawn().unwrap();
            p.stdin.as_mut().unwrap().write_all(lines(&[mark(name)]).as_bytes()).unwrap();
            let mut b = [0u8; 1];
            p.stdout.as_mut().unwrap().read_exact(&mut b).unwrap();
            p
        };
        let (a, b) = (format!("a-{round}"), format!("b-{round}"));
        let (p, q) = (begin(&a), begin(&b));
        let all = match round {
            // the first one ends first, the second one, both in one moment
            0 => { let x = over(p); vec![(a, x), (b, over(q))] }
            1 => { let x = over(q); vec![(b, x), (a, over(p))] }
            _ => std::thread::scope(|t| {
                let (x, y) = (t.spawn(|| over(p)), t.spawn(|| over(q)));
                vec![(a, x.join().unwrap()), (b, y.join().unwrap())]
            }),
        };
        let has = marks(&r.film);
        let mut saved = 0;
        for (n, x) in &all {
            if has.contains(n) {
                assert!(x.code == 0, "{n}: {}", x.err);
                saved += 1
            } else {
                told(&r, x, n).unwrap_or_else(|e| panic!("round {round} {n}: {e}"))
            }
        }
        assert!(saved == 1, "round {round}: {has:?}");
    }
}
/// A job that still runs when the input ends is waited for, and is in the film; one that fails is said. 
#[test]
fn a_job_is_waited_for() {
    let r = Rig::new("cli-job");
    let wav = r.dir.join("x.wav");
    let x = run(&r, &r.film, &[rendered(&wav), mark("A")]);
    assert!(x.code == 0 && std::fs::metadata(&wav).is_ok_and(|m| m.len() > 1_000_000) && marks(&r.film) == ["A"], "{}", x.err);
    let queue = |f: &Path| serde_json::from_slice::<Value>(&bytes(f)).unwrap()["queue"].as_array().map_or(0, |q| q.len());
    assert_eq!(queue(&r.film), 1);
    // the film is another one by then: the job was of the first
    let (g, y) = (other(&r, "g"), r.dir.join("y.wav"));
    let (was, gs) = (bytes(&r.film), bytes(&g));
    let x = run(&r, &r.film, &[rendered(&y), project(json!({"op": "open", "path": g})), mark("G")]);
    assert!(bytes(&g) == gs && bytes(&r.film) == was, "{}", x.err);
    assert!(std::fs::metadata(&y).is_ok_and(|m| m.len() > 1_000_000), "a job of a project that was left is cut off: {}", x.err);
    told(&r, &x, "G").unwrap();
    assert!(x.err.contains(&format!("{} was left", r.film.display())), "the job is in no film, and that is said: {}", x.err);
}
/// Asked to end in the middle: the film is as it was, what was done is kept.
#[test]
fn a_run_that_is_ended_keeps_its_work() {
    let r = Rig::new("cli-term");
    let was = bytes(&r.film);
    let mut p = program(&r).args(["run", "-p", s(&r.film)]).spawn().unwrap();
    p.stdin.as_mut().unwrap().write_all(lines(&[mark("A")]).as_bytes()).unwrap();
    let mut b = [0u8; 1];
    p.stdout.as_mut().unwrap().read_exact(&mut b).unwrap();
    Command::new("/bin/kill").arg("-TERM").arg(p.id().to_string()).status().unwrap();
    let out = p.wait().unwrap();
    assert!(out.code() == Some(128 + 15) && bytes(&r.film) == was, "{out:?}");
    assert!(kept(&r).values().any(|m| m == &["A"]), "{:?}", kept(&r));
}
/// A server with a film: it is open in it and let go of at the end, and made only when that is said.
#[test]
fn a_server_opens_its_film() {
    let r = Rig::new("cli-mcp");
    let n = r.dir.join("films/n.pounce");
    for (args, f) in [(vec!["-p", s(&r.film)], &r.film), (vec!["--new", "-p", s(&n)], &n)] {
        let mut m = client::Session::with(&r.home, "lin", &args);
        let o = m.call("project_get", json!({"fields": ["project"]}));
        assert_eq!(o["project"]["path"], json!(f), "{o}");
        // it is this session's: nobody else writes it meanwhile
        let x = call(&r, f, "project_settings", json!({"op": "set", "values": {"rate": "50"}}));
        assert!(x.code != 0 && x.err.contains("is open in pounce mcp"), "{}", x.err);
        if *f == n {
            m.call("timeline", timeline().1);
        }
        m.marks(0, 1, "lin");
        m.call("project", json!({"op": "save"}));
        m.end("client gone");
        assert_eq!(marks(f), ["lin-0"]);
        assert!(!films(&r).keys().any(|f| s(f).ends_with(".lock")), "{:?}", films(&r).keys());
    }
}
/// Pictures of the interface of a film change nothing of it, whatever the script does.
#[test]
fn a_shot_changes_nothing() {
    let r = Rig::new("cli-shot");
    let script = r.dir.join("script.txt");
    std::fs::write(&script, "key m\nkey m\n").unwrap();
    let was = films(&r);
    let x = pounce(&r, &["shot", "edit.png", "--page", "edit", "--script", s(&script), "-p", s(&r.film)], b"");
    assert!(x.code == 0 && r.dir.join("edit.png").is_file(), "{}", x.err);
    assert!(films(&r) == was, "{:?}", films(&r).keys());
}
// ------------------------------------------------------------------ without a film
/// Without -p nothing is written but by the calls, and that is no error; what was edited is kept and said, what was only looked at or rendered is not.
#[test]
fn without_a_film_nothing_is_lost_in_silence() {
    let r = Rig::new("cli-none");
    let (g, h) = (other(&r, "g"), other(&r, "h"));
    let open = |f: &Path| project(json!({"op": "open", "path": f}));
    let mut bad: Vec<String> = vec![];
    let wav = |n: &str| r.dir.join(format!("{n}.wav"));
    let waits = ("render", json!({"op": "add", "path": r.dir.join("later.wav"), "start": false, "settings": {"kind": "audio_only", "audio": "pcm24"}}));
    // (name, what is called, what is kept of it, saved in g)
    let cases: Vec<(&str, Vec<(&str, Value)>, usize, bool)> = vec![
        ("made and left", vec![timeline(), mark("made and left")], 1, false),
        ("edited", vec![open(&g), mark("edited")], 1, false),
        ("edited and left", vec![open(&g), mark("edited and left"), open(&h)], 1, false),
        ("edited twice", vec![open(&g), mark("edited twice"), open(&h), mark("edited twice")], 2, false),
        ("looked at", vec![open(&g), ("marker", json!({"op": "list"}))], 0, false),
        ("rendered", vec![open(&g), rendered(&wav("a"))], 0, false),
        ("rendered and edited", vec![open(&g), rendered(&wav("b")), mark("rendered and edited")], 1, false),
        ("queued", vec![open(&g), waits], 1, false),
        ("closed", vec![open(&g), mark("closed"), project(json!({"op": "close", "discard": true}))], 0, false),
        ("saved", vec![open(&g), mark("saved"), project(json!({"op": "save"}))], 0, true),
        ("nothing", vec![], 0, false),
    ];
    for (n, ops, k, save) in &cases {
        let (was, before) = (films(&r), kept(&r));
        let x = pounce(&r, &["run"], lines(ops).as_bytes());
        let mut no = |t: String| bad.push(format!("{n}: {t}\n    {}", x.err.trim().replace('\n', "\n    ")));
        if x.code != 0 {
            no(format!("exit {}", x.code))
        }
        if (films(&r) != was) != *save {
            no("films were written, or not".into())
        }
        let new: Vec<PathBuf> = kept(&r).into_keys().filter(|f| !before.contains_key(f)).collect();
        if new.len() != *k || new.iter().any(|f| !x.err.contains(&format!("kept in {}", s(f)))) || x.err.contains("kept in") != (*k > 0) {
            no(format!("kept: {new:?}"))
        }
        for f in &new {
            if *n != "queued" && marks(f) != [n.to_string()] {
                no(format!("{:?} is kept", marks(f)))
            }
            std::fs::remove_file(f).unwrap()
        }
    }
    assert!(wav("a").is_file() && wav("b").is_file());
    // a call is no other than a run, and what is said is the way to it
    let x = pounce(&r, &["call", "timeline", &timeline().1.to_string()], b"");
    let f = kept(&r).into_keys().next().unwrap_or_default();
    if x.code != 0 || !x.err.contains(&format!("kept in {}: project(op=recover, path)", s(&f))) {
        bad.push(format!("call: {}", x.err))
    }
    let n = r.dir.join("films/n.pounce");
    let x = pounce(&r, &["run"], lines(&[project(json!({"op": "recover", "path": f})), mark("R"), project(json!({"op": "save_as", "path": n}))]).as_bytes());
    if x.code != 0 || marks(&n) != ["R"] || !kept(&r).is_empty() {
        bad.push(format!("recovered: {:?} {:?} {}", marks(&n), kept(&r), x.err))
    }
    // a line that fails is one, and what the others did is kept
    let x = pounce(&r, &["run"], lines(&[open(&g), mark("F"), ("nope", json!({}))]).as_bytes());
    if x.code != 1 || !x.err.contains("1 operation") {
        bad.push(format!("failed: {}", x.err))
    }
    if let Err(e) = told(&r, &x, "F") {
        bad.push(format!("failed: {e}"))
    }
    // what cannot be kept is an error
    for f in kept(&r).into_keys() {
        std::fs::remove_file(f).unwrap()
    }
    use std::os::unix::fs::PermissionsExt;
    let d = r.home.join("Autosave");
    std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o555)).unwrap();
    let x = pounce(&r, &["run"], lines(&[open(&g), mark("X")]).as_bytes());
    std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
    if x.code != 1 || !x.err.contains("could not be kept") {
        bad.push(format!("not kept: exit {} {}", x.code, x.err))
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// A session that takes its time keeps its work by itself meanwhile: what was only rendered is not left as unsaved work, what was edited is, and what was
/// taken up from somebody.
#[test]
fn a_long_session_leaves_no_work_that_is_none() {
    for what in ["rendered", "edited", "taken up"] {
        let r = Rig::new(&format!("cli-long-{}", what.replace(' ', "-")));
        let g = other(&r, "g");
        let from = if what == "taken up" { json!({"op": "recover", "path": left(&r, &g, "lin", "L")}) } else { json!({"op": "open", "path": g}) };
        let mut ops = vec![project(from), rendered(&r.dir.join("x.wav"))];
        if what == "edited" {
            ops.push(mark("A"))
        }
        let before = kept(&r);
        let mut p = program(&r).arg("run").spawn().unwrap();
        p.stdin.as_mut().unwrap().write_all(lines(&ops).as_bytes()).unwrap();
        let t = std::time::Instant::now();
        while kept(&r).keys().eq(before.keys()) {
            assert!(t.elapsed().as_secs() < 60, "{what}: a session that takes its time keeps its work");
            std::thread::sleep(client::ms(50));
        }
        let x = over(p);
        assert!(x.code == 0 && r.dir.join("x.wav").is_file(), "{}", x.err);
        let k = kept(&r);
        match what {
            "rendered" => assert!(k.is_empty() && !x.err.contains("kept in"), "{k:?} {}", x.err),
            _ => {
                let name = if what == "edited" { "A" } else { "L" };
                assert!(k.values().any(|m| m == &[name]) && k.iter().any(|f| f.1 == &[name] && x.err.contains(s(f.0))), "{what}: {k:?} {}", x.err)
            }
        }
    }
}
// ------------------------------------------------------------------ H13
/// What is done here is done by the person at this Mac: that is said once for all in the help, and by what cannot be taken back.
#[test]
fn what_the_command_line_does_is_said() {
    let r = Rig::new("cli-said");
    let x = pounce(&r, &["help"], b"");
    assert!(x.out.contains("counts as done by the person at this Mac") && x.out.contains("agents use pounce mcp"), "{}", x.out);
    // work of somebody is thrown away: whose it was, and where it is
    let k = left(&r, &r.film, "lin", "L");
    let x = call(&r, &r.film, "marker", json!({"op": "list"}));
    assert!(x.code == 0 && x.err.contains("in no file"), "an open film says what is not in it: {}", x.err);
    let x = pounce(&r, &["call", "project", &json!({"op": "forget", "path": k}).to_string()], b"");
    assert!(x.code == 0 && x.out.contains("agent:lin") && x.out.contains("kept_in") && x.out.contains("\"edits\""), "{} {}", x.out, x.err);
    // a file that is replaced
    let cut = r.dir.join("cut.edl");
    std::fs::write(&cut, "somebody's").unwrap();
    let a = json!({"op": "export", "format": "edl", "path": cut, "overwrite": true});
    let x = call(&r, &r.film, "interchange", a.clone());
    assert!(x.code == 0 && x.out.contains(&format!("{} was replaced", cut.display())) && x.out.contains("command line"), "{} {}", x.out, x.err);
    // one that this session made is not
    let b = json!({"op": "export", "format": "edl", "path": r.dir.join("mine.edl"), "overwrite": true});
    let x = run(&r, &r.film, &[("interchange", b.clone()), ("interchange", b)]);
    assert!(x.code == 0 && !x.out.contains("was replaced"), "{}", x.out);
    // a film that another process has
    let mut mo = r.session("mo");
    r.open(&mut mo);
    let x = call(&r, &r.film, "project", json!({"op": "take_over"}));
    assert!(x.code == 0 && x.out.contains("taken_over_from") && x.out.contains("pounce mcp") && x.out.contains("was taken over"), "{} {}", x.out, x.err);
    // and the documents say it
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for d in ["docs/research/mcp-spec.md", "docs/qa/limits.md"] {
        let t = std::fs::read_to_string(root.join(d)).unwrap();
        assert!(t.contains("counts as done by the person at this Mac"), "{d}");
    }
}
