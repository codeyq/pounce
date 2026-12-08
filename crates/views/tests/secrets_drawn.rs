//! Where the window draws what is for the eyes of the person alone (a recovery code, the code of the page, the passphrase of SRT, the token of the endpoint
//! of agents, a password, the code that a device shows), and that each of those places is marked (`Node::secret`: `TextField::secret`,
//! `Question::secret`, `bars::secret_pair`), so that it is masked wherever the window is read from outside of it, and that every write to the pasteboard
//! goes through the window's `Plat`, which keeps a secret off it by any hand but the person's.
//!
//! How it catches a new one: a secret reaches the window only through a door, and the doors are read in the sources of views and ui (outside their tests):
//! a field of an answer under the name of a secret (`["recovery"]`, `["token"]`, `["passphrase"]`, `["password"]`, `["code"]`, …), a value held under such a
//! name (`.token`, `.passphrase`, `.password`, `.recovery`), the statuses of remote monitoring and SRT (`live.status()`: code and passphrase), the token of
//! the endpoint of agents (`.http()`), a text field named for a password, a code, a key or a token, and every mark itself. Each line of a door is in the
//! inventory below, with its mark, or with why nothing secret is drawn there. A new line through a door that is not in the inventory fails, and so does an
//! entry whose place or mark is gone. What it cannot see: a secret under a name that is none of these (whoever adds one adds its name to `DOORS`).
use std::path::{Path, PathBuf};

/// The ways in: what a line has.
const DOORS: &[(fn(&str) -> bool, &str)] = &[
    (answer, "a field of an answer under the name of a secret"),
    (held, "a value held under the name of a secret"),
    (|l| l.contains("live.status()"), "the code of the page and the passphrase of SRT"),
    (|l| l.contains(".http()"), "the token of the endpoint of agents"),
    (typed, "a field where a password, a code or a key is typed"),
    (|l| l.contains("[\"does\"]") || l.contains("n.url"), "the address that a hook of the person calls, which is a key"),
    (|l| l.contains(".secret(") || l.contains("secret_pair("), "a mark"),
];
/// Names of secrets.
const NAMES: &[&str] = &["recovery", "token", "passphrase", "password", "secret", "code", "pin"];
fn answer(l: &str) -> bool {
    NAMES.iter().any(|n| l.contains(&format!("[\"{n}\"]")))
}
fn held(l: &str) -> bool {
    // (`code` of the statuses of the page and of a device's pairing; `urls` of SRT, which carry the passphrase; not a call such as `code()`)
    ["token", "passphrase", "password", "recovery", "code", "urls"].iter().any(|n| {
        let k = format!(".{n}");
        l.match_indices(&k).any(|(i, _)| !l[i + k.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_' || c == '('))
    })
}
fn typed(l: &str) -> bool {
    let k = "TextField::new(Caption::keyed(\"";
    l.match_indices(k).any(|(i, _)| {
        let key = l[i + k.len()..].split('"').next().unwrap_or("");
        ["password", "pass", "code", "token", "key", "secret", "phrase", "pin"].iter().any(|n| key.contains(n))
    })
}
/// What a place is.
enum Is {
    /// A secret is drawn, and this mark is in the same file.
    Marked(&'static str),
    /// Nothing secret is drawn here, and why.
    Plain(&'static str),
}
use Is::*;
/// The inventory: a file, a text of its lines, what it is.
const PLACES: &[(&str, &str, Is)] = &[
    // the recovery code of a project locked with the keychain: the question that shows it once (fault 11 of judge 42a)
    ("views/src/verbs/document.rs", r#"o.json["recovery"]"#, Marked("secret: code.clone()")),
    ("views/src/verbs/document.rs", ".secret(&a.secret)", Marked("Question::new(a.key")),
    ("ui/src/widgets/sheet.rs", "n.value(self.body).secret(self.secret)", Marked("pub fn secret(mut self, s: &'a str)")),
    // the recovery code that the person types to open a locked project whose key is not in this keychain (judge 43a's fault 9)
    ("views/src/notes.rs", r#"TextField::new(Caption::keyed("recovery-code""#, Marked(".secret().at(b).show(ui, &mut l.code)")),
    ("views/src/notes.rs", "l.code", Marked(".secret().at(b).show(ui, &mut l.code)")),
    ("views/src/files.rs", r#"args["recovery"]"#, Plain("the recovery code that the person typed, given to project op=open: drawn nowhere")),
    // the code of the page and the passphrase of SRT (Settings › Connections › Remote monitoring and SRT)
    ("views/src/live.rs", "s.app.engine.live.status()", Marked("crate::bars::secret_pair(ui, tr(\"live.code\")")),
    ("views/src/live.rs", r#"secret_pair(ui, tr("live.address").text"#, Marked(r#"u.split("passphrase=")"#)),
    ("views/src/live.rs", "for u in &st.urls", Marked(r#"u.split("passphrase=")"#)),
    ("views/src/live.rs", r#"secret_pair(ui, tr("live.code").text"#, Marked("&st.code, &st.code")),
    ("views/src/bars.rs", "pub fn secret_pair(", Marked("n.value(val).secret(secret)")),
    ("views/src/bars.rs", "n.value(val).secret(secret)", Marked("pub fn secret_pair(")),
    ("views/src/bars.rs", r#"secret_pair(ui, name, val, "")"#, Plain("a pair with nothing secret in it")),
    // the token of the endpoint of agents over HTTP (the panel of agents, Connect, HTTP)
    ("views/src/agent.rs", "x.http()", Marked("n.value(text.clone()).secret(secret)")),
    ("views/src/agent.rs", "n.value(text.clone()).secret(secret)", Marked("let secret = http.as_ref().map(|h| h.1.clone())")),
    ("views/src/agent.rs", "&r.token", Plain("the token of a request that the person allowed: kept in the activity, never drawn")),
    ("views/src/agent.rs", "&u.token", Plain("the token of a request that the person allowed: kept in the activity, never drawn")),
    // the password of a sealed plug-in, typed by the person
    ("views/src/plugs.rs", r#"TextField::new(Caption::keyed("password""#, Marked(".secret().at(b)")),
    ("views/src/plugs.rs", "s.win.plugs.password", Marked(".secret().at(b)")),
    // the code that a device of another machine shows, typed by the person to pair it with their rights
    ("views/src/outside.rs", r#"TextField::new(Caption::keyed("pair-code""#, Marked(".secret().at(field.inset2(10.0, 5.0))")),
    ("views/src/outside.rs", "s.win.outside.code", Marked(".secret().at(field.inset2(10.0, 5.0))")),
    ("views/src/outside.rs", "(self.code", Plain("what is typed in the field of the pairing code, kept and taken back after an agent's hand: drawn only in that field")),
    // the address that a hook of the person calls: whoever has it writes there in their name (agents are told where it is, `hooks::place`)
    ("views/src/outside.rs", r#"h["does"]"#, Marked(r#"secret_line(ui, "does", &name"#)),
    ("views/src/outside.rs", "n.value(text).secret(secret)", Marked("fn secret_line(")),
    ("views/src/outside.rs", r#"TextField::new(Caption::keyed("url", tr("hooks.url")"#, Marked(r#".placeholder("https://").secret()"#)),
    ("views/src/outside.rs", "n.url.trim()", Plain("whether one was typed, and what is given to the command: drawn nowhere")),
    // a provider (held back): the files that it brings, in which some keep a key of their own, and its key, typed by the person
    ("views/src/providers.rs", "n.value(text.clone()).secret(text.clone())", Marked("n.value(text.clone()).secret(text.clone())")),
    ("views/src/providers.rs", r#"TextField::new(Caption::keyed("key", tr("providers.key")"#, Marked(".secret().at(b).show(ui, &mut s.win.providers.key)")),
    // texts that are named so and are no secrets
    ("views/src/viewer/patch.rs", "p.code", Plain("the colour that a display is measured with, as codes of the output")),
    ("views/src/outside.rs", r#"o["code"].as_str()"#, Plain("the text of a script that the person keeps: a program, shown to whoever may read scripts")),
    ("views/src/outside.rs", r#"TextField::new(Caption::keyed("code", tr("script.code")"#, Plain("the text of a script: a program")),
    ("views/src/outside.rs", r#"TextField::new(Caption::keyed("timecode""#, Plain("the time code of a recording")),
    ("views/src/comp_code.rs", r#"TextField::new(Caption::keyed("code", tr("code.title")"#, Plain("the program of a node of a composition")),
    ("views/src/comp_code.rs", r#""pounce.code.review""#, Plain("the name of a thread")),
    ("views/src/agent.rs", "u.code", Plain("the text of a script that an agent asks to run, shown to the person who answers: a program")),
    ("views/src/audio/foley.rs", r#"TextField::new(Caption::keyed("key", tr("foley.key")"#, Plain("the key (note) of a MIDI keyboard")),
    ("views/src/verbs/object.rs", r#"TextField::new(Caption::keyed("keywords""#, Plain("keywords of media")),
    ("views/src/host.rs", r#"o["secret"] = json!(true)"#, Plain("says to an agent that an element has a secret, not what it is")),
    // the toolkit: the field of a password, what is edited in one, and what the pasteboard is told
    ("ui/src/widgets/text_edit.rs", "n.value(val).secret(secret)", Marked("let secret = if self.secret { val.clone() } else { String::new() }")),
    ("ui/src/widgets/text_edit.rs", "n.value(text).secret(if secret { text }", Marked("note_editing(id, hit, text, focused, o.secret)")),
    ("ui/src/widgets/text_edit.rs", "self.plat.secret(&n.secret)", Marked("fn end_editing")),
    ("ui/src/core/mod.rs", "self.plat.secret(&node.secret)", Marked("f(&mut node);")),
];
/// Who may write to the pasteboard: the window's `Plat` (`ui.plat`, `self.plat` inside the toolkit), the platforms themselves, and the pasteboard of the
/// project (`app.set_clipboard`, inside Pounce).
const WRITERS: &[&str] = &["ui.plat", "self.plat", "app", "self.inner"];
const PLATFORMS: &[&str] = &["ui/src/core/platform.rs", "ui/src/shell/plat.rs", "ui/src/core/pasteboard.rs"];

fn sources() -> Vec<(String, String)> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut out = vec![];
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out)
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p)
            }
        }
    }
    for c in ["views", "ui"] {
        let mut files = vec![];
        walk(&crates.join(c).join("src"), &mut files);
        files.sort();
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap();
            // (what the tests of a file do is no place of the window)
            let text = text.split("#[cfg(test)]").next().unwrap_or("").to_string();
            let name = f.strip_prefix(&crates).unwrap().to_string_lossy().replace('\\', "/");
            out.push((name, text))
        }
    }
    out
}
/// Lines of code, without comments and the entries of word tables (`("key", "English", "中文")`: words, no values).
fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let word = |l: &str| l.trim_start().starts_with("(\"") && l.contains("\", \"");
    text.lines().enumerate().map(|(i, l)| (i + 1, l)).filter(move |(_, l)| !l.trim_start().starts_with("//") && !word(l))
}

#[test]
fn every_secret_that_the_window_draws_is_marked_and_listed() {
    let all = sources();
    let mut faults = vec![];
    let mut used = vec![false; PLACES.len()];
    for (name, text) in &all {
        for (n, l) in lines(text) {
            let Some((_, what)) = DOORS.iter().find(|d| d.0(l)) else { continue };
            match PLACES.iter().position(|p| name.ends_with(p.0) && l.contains(p.1)) {
                Some(i) => used[i] = true,
                None => faults.push(format!(
                    "{name}:{n}: {what} enters the window here, and the inventory does not have it: mark it (TextField::secret, Question::secret, bars::secret_pair, Node::secret) and list it, or list why nothing secret is drawn: {}",
                    l.trim()
                )),
            }
        }
    }
    for (i, (file, needle, is)) in PLACES.iter().enumerate() {
        let Some((_, text)) = all.iter().find(|(n, _)| n.ends_with(file)) else {
            faults.push(format!("{file} is gone"));
            continue;
        };
        if !used[i] {
            faults.push(format!("{file}: no door has {needle:?} any more: the place is gone or moved"))
        }
        if let Marked(mark) = is {
            if !text.contains(mark) {
                faults.push(format!("{file}: {needle:?} draws a secret and its mark {mark:?} is gone"))
            }
        }
    }
    assert!(faults.is_empty(), "{} places:\n{}", faults.len(), faults.join("\n"));
}

/// One rule for every Copy: nothing of the window writes to the pasteboard past `Plat`.
#[test]
fn every_write_to_the_pasteboard_goes_through_the_window() {
    let mut faults = vec![];
    for (name, text) in sources() {
        if PLATFORMS.iter().any(|p| name.ends_with(p)) {
            continue;
        }
        for (n, l) in lines(&text) {
            for (i, _) in l.match_indices(".set_clipboard") {
                if !WRITERS.iter().any(|w| l[..i].ends_with(w)) {
                    faults.push(format!("{name}:{n}: {}", l.trim()))
                }
            }
        }
    }
    assert!(faults.is_empty(), "writes to the pasteboard past the window's Plat (which keeps secrets off it by any hand but the person's):\n{}", faults.join("\n"));
}
