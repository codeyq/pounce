//! b-mend70: **nothing of a film can name a file that nobody knows of.** Archives, packages, hand-offs, copies and moves find the files of a film by `places`; here the sources of the model are read, and every
//! field of what a film is made of that can hold a file, or something that holds one, is in this list with what was decided about it. A field that is added is red until somebody has.
use pn_base::*;
use pn_model::comp::{Comp, CompNode, NodeState};
use pn_model::places::{Place, list, rename};
use pn_model::story::{Story, Variant};
use pn_model::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// `places` goes there.
const SEEN: &str = "places";
/// Parameters, none of which is a file (`every_text_is_a_file_or_words`, `every_parameter_that_is_a_file_is_a_place` hold it).
const NO_FILE: &str = "no parameter of it is a file";
const FIELDS: &[(&str, &str)] = &[
    ("Bus.afx", SEEN), ("Bus.audio", NO_FILE), ("Bus.feed", NO_FILE), ("Feed.sends", NO_FILE), ("SendTo.params", NO_FILE), ("Vca.params", NO_FILE),
    ("CameraRule.pipeline", SEEN), ("ColorPipeline.look", SEEN), ("ColorPipeline.lut", SEEN),
    ("ColorSettings.defaults", SEEN), ("ColorSettings.feed_lut", SEEN), ("ColorSettings.ocio", SEEN), ("ColorSettings.output_lut", SEEN), ("ColorSettings.scopes_lut", SEEN), ("ColorSettings.viewer_lut", SEEN),
    ("Clip.afx", SEEN), ("Clip.audio", NO_FILE), ("Clip.burn", SEEN), ("Clip.data", SEEN), ("Clip.fx", SEEN), ("Clip.gen_params", NO_FILE), ("Clip.grade", SEEN), ("Clip.head", "a picture of a transition is an item of the pool"),
    ("Clip.others", "what other applications keep: no effect here"), ("Clip.runs", SEEN), ("Clip.tail", "as the head"), ("Clip.trims", NO_FILE), ("Clip.versions", SEEN), ("Clip.video", NO_FILE),
    ("Comp.made", SEEN), ("Comp.nodes", SEEN), ("CompNode.inner", SEEN), ("CompNode.lut", SEEN), ("CompNode.params", SEEN), ("CompNode.runs", SEEN), ("CompNode.versions", SEEN),
    ("NodeState.lut", SEEN), ("NodeState.params", SEEN), ("NodeState.runs", SEEN), ("DataOf.path", SEEN), ("Effect.mask_params", NO_FILE), ("Effect.params", SEEN),
    ("Grade.nodes", SEEN), ("Grade.pipeline", SEEN), ("GradeGroup.fx", SEEN), ("GradeGroup.post", SEEN), ("GradeGroup.pre", SEEN), ("GradeGroup.versions", SEEN), ("GroupVersion.post", SEEN), ("GroupVersion.pre", SEEN),
    ("LutFile.path", "called as the LUT is that it is of"), ("Marker.others", "what other applications keep: no effect here"),
    ("MediaItem.grades", SEEN), ("MediaItem.original", SEEN), ("MediaItem.path", SEEN), ("MediaItem.photo", SEEN), ("MediaItem.pipeline", SEEN), ("MediaItem.proxy_path", SEEN),
    ("Node.lut", SEEN), ("Node.params", SEEN), ("Node.windows", NO_FILE), ("Window.params", NO_FILE), ("OwnSpace.def", "numbers of a colour space"),
    ("Project.burn", SEEN), ("Project.camera_rules", SEEN), ("Project.color", SEEN), ("Project.comps", SEEN), ("Project.draft", SEEN), ("Project.folders", "where it works; shot folders are in places"), ("Project.groups", SEEN),
    ("Project.lut_dirs", SEEN), ("Project.luts", "called as the LUTs are"), ("Project.media", SEEN), ("Project.queue", SEEN), ("Project.sequences", SEEN),
    // each is a whole film: `pn_engine::carry::package::prepare` takes what each names as it takes what the film names, `named::film` finds it again
    ("Project.snapshots", "named::film"), ("Snapshot.state", "named::film"),
    ("Project.spaces", "numbers of colour spaces"), ("Project.stills", SEEN), ("Project.story", SEEN), ("Project.ui", "the window's own: nothing of it is drawn"),
    ("Folders.shots", SEEN), ("RenderJob.params", SEEN), ("RenderJob.photos", SEEN), ("PhotoJob.watermark", SEEN),
    ("Clip.markers", "what other applications keep: no effect here"), ("Sequence.markers", "the same"), ("Sequence.came", "names of files, no places"), ("Came.job", "a step of the history, in no film"),
    ("Sequence.audio", SEEN), ("Sequence.buses", SEEN), ("Sequence.fx", SEEN), ("Sequence.grade", SEEN), ("Sequence.master", NO_FILE), ("Sequence.master_fx", SEEN), ("Sequence.others", "what other applications keep: no effect here"),
    ("Sequence.sizing", NO_FILE), ("Sequence.subs", SEEN), ("Sequence.trims", NO_FILE), ("Sequence.vcas", NO_FILE), ("Sequence.video", SEEN),
    ("Still.grade", SEEN), ("Still.image_path", SEEN), ("Still.sizing", NO_FILE),
    // (a workflow says what is to be done: a file that it names is said by an archive, `fence::besides`)
    ("Story.recipes", "fence::besides"), ("Story.variants", SEEN), ("Variant.laid", SEEN), ("Variant.made", SEEN), ("TextRun.image", SEEN),
    ("Track.afx", SEEN), ("Track.audio", NO_FILE), ("Track.clips", SEEN), ("Track.feed", NO_FILE), ("Track.fx", SEEN), ("Track.others", "what other applications keep: no effect here"), ("Track.style", NO_FILE),
    ("Transition.others", "what other applications keep: no effect here"), ("Transition.params", "a picture is an item of the pool"), ("Trim.params", NO_FILE), ("Trim.sizing", NO_FILE),
];
/// Texts that are no file, whoever they are of, beside those of `fence::WORDS`: ids, kinds, choices, names of things inside of the film, what a recording says of itself.
const NAMES: &[&str] = &[
    "channel", "codec", "layout", "project", "program", "file", "matches", "id", "role", "shared", "generator", "lut_input", "lut_output", "working", "output", "drt", "gamut_limit",
    "white", "sdr_to_hdr", "hdr_to_sdr", "ocio_display", "ocio_view", "ocio_looks", "broadcast_safe", "log_transfer", "uid", "kind", "who", "when", "voice", "written_by", "key", "row",
    "encoding", "fields", "color", "choices", "version", "params", "kept", "container", "reel", "meta", "color_space", "color_reason", "color_space_override", "default_grade", "sha256",
    "fx", "off", "format", "within", "space", "sharpen", "watermark_position", "mark", "uuid", "vars", "networks", "param", "preset", "source", "target", "hash", "method", "font", "profile",
    "fourcc", "projection", "made_of", "film", "en", "zh", "fonts",
];
/// Where it works, which counts from its own file (`places::folder`).
const FOLDERS: &[&str] = &["media", "proxies", "stills", "renders", "cache"];

fn sources(d: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
        if e.is_dir() { sources(&e, out) } else if e.extension().is_some_and(|x| x == "rs") { out.push(e) }
    }
}
/// What stands between a bracket and the one that closes it.
fn within(s: &str) -> &str {
    let mut depth = 0;
    for (i, c) in s.char_indices() {
        match c {
            '{' | '(' | '[' => depth += 1,
            '}' | ')' | ']' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return &s[1..i];
        }
    }
    s
}
fn word(s: &str) -> &str {
    &s[..s.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(s.len())]
}
fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty())
}
/// Fields, without those that are in no file.
fn fields(body: &str) -> Vec<(String, String)> {
    let (mut out, mut depth, mut from) = (vec![], 0, 0);
    let mut parts = vec![];
    for (i, c) in body.char_indices() {
        match c {
            '<' | '{' | '(' | '[' => depth += 1,
            '>' | '}' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&body[from..i]);
                from = i + 1
            }
            _ => {}
        }
    }
    parts.push(&body[from..]);
    for mut p in parts {
        let mut skipped = false;
        loop {
            p = p.trim_start();
            let Some(a) = p.strip_prefix('#') else { break };
            let a = a.trim_start();
            let inner = within(a);
            skipped |= inner.contains("(skip)") || inner.contains("skip,");
            p = &a[inner.len() + 2..]
        }
        let p = p.strip_prefix("pub(crate)").or(p.strip_prefix("pub")).unwrap_or(p).trim_start();
        if let Some((n, t)) = p.split_once(':').filter(|_| !skipped) {
            out.push((n.trim().to_string(), t.trim().to_string()))
        }
    }
    out
}
/// What a film is made of: the types of the model that are read from files.
fn types() -> BTreeMap<String, Vec<(String, String)>> {
    let mut files = vec![];
    sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
    // (what is open, and what was done in it)
    files.retain(|f| !f.components().any(|c| c.as_os_str() == "doc") && !f.ends_with("past.rs"));
    let all: Vec<String> = files.iter().map(|f| std::fs::read_to_string(f).unwrap().split("#[cfg(test)]\nmod tests").next().unwrap().lines().map(|l| l.split("//").next().unwrap()).collect::<Vec<_>>().join("\n")).collect();
    let by_hand: String = all.iter().flat_map(|s| s.match_indices("Deserialize<'de> for ").map(|(i, k)| format!(" {} ", word(&s[i + k.len()..])))).collect();
    let mut out: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for s in &all {
        for kind in ["struct ", "enum "] {
            for (i, k) in s.match_indices(kind) {
                let name = word(&s[i + k.len()..]);
                let before = &s[..i];
                let attributes = &before[before.rfind(['}', ';']).map_or(0, |x| x + 1)..];
                if name.is_empty() || !attributes.contains("Deserialize") && !by_hand.contains(&format!(" {name} ")) {
                    continue;
                }
                let rest = &s[i + k.len() + name.len()..];
                let Some(at) = rest.find(['{', '(', ';']).filter(|x| !rest[*x..].starts_with(';')) else { continue };
                let body = within(&rest[at..]);
                // (of an enum what its variants hold, not what they are called)
                let held: String;
                let body = if kind == "enum " {
                    held = body.match_indices(['(', '{']).map(|(i, _)| within(&body[i..])).collect::<Vec<_>>().join(" ");
                    &held
                } else {
                    body
                };
                let f = if kind == "enum " || rest[at..].starts_with('(') { vec![("0".to_string(), body.to_string())] } else { fields(body) };
                out.entry(name.to_string()).or_default().extend(f)
            }
        }
        // (other names of types)
        for (i, k) in s.match_indices("pub type ") {
            let name = word(&s[i + k.len()..]);
            if let Some((_, t)) = s[i + k.len()..].split_once(';').map(|x| x.0).unwrap_or("").split_once('=') {
                out.entry(name.to_string()).or_default().push(("0".into(), t.trim().to_string()))
            }
        }
    }
    out
}
#[test]
fn every_field_that_can_hold_a_file_is_decided_about() {
    let t = types();
    let (mut film, mut todo) = (BTreeSet::new(), vec!["Project".to_string()]);
    while let Some(n) = todo.pop() {
        if t.contains_key(&n) && film.insert(n.clone()) {
            todo.extend(t[&n].iter().flat_map(|f| words(&f.1)).map(str::to_string))
        }
    }
    assert!(film.len() > 100 && ["Clip", "Grade", "CompNode", "Snapshot", "Variant", "RenderJob", "DataOf"].iter().all(|n| film.contains(*n)), "{film:?}");
    let text = |t: &str| words(t).any(|w| ["String", "str", "PathBuf"].contains(&w));
    let holds = |n: &str, t: &str| text(t) && fence::FILES.contains(&n) || words(t).any(|w| ["Value", "PathBuf", "ParamSet", "Burn", "Folders"].contains(&w)) || ["shots", "watermark"].contains(&n);
    let mut carry: BTreeSet<&String> = film.iter().filter(|n| t[*n].iter().any(|f| holds(&f.0, &f.1))).collect();
    loop {
        let more: Vec<&String> = film.iter().filter(|n| !carry.contains(n) && t[*n].iter().any(|f| words(&f.1).any(|w| carry.iter().any(|c| *c == w)))).collect();
        if more.is_empty() {
            break;
        }
        carry.extend(more)
    }
    let known: BTreeMap<&str, &str> = FIELDS.iter().copied().collect();
    let mut open = vec![];
    let mut found = BTreeSet::new();
    for n in &film {
        for (f, ty) in t[n].iter().filter(|f| f.0 != "0") {
            let name = format!("{n}.{f}");
            if holds(f, ty) || words(ty).any(|w| carry.iter().any(|c| *c == w)) {
                found.insert(name.clone());
                if !known.contains_key(name.as_str()) {
                    open.push(format!("{name}: {ty}: can it hold a file? Then `places` has to go there, else an archive loses it"))
                }
            } else if text(ty) && !fence::WORDS.contains(&f.as_str()) && !NAMES.contains(&f.as_str()) && !(n == "Folders" && FOLDERS.contains(&f.as_str())) {
                open.push(format!("{name}: {ty}: is it a file (fence::FILES, and `places` goes there), words (fence::WORDS), or a name (NAMES)?"))
            }
        }
    }
    let gone: Vec<&str> = known.keys().copied().filter(|k| !found.contains(*k)).collect();
    assert!(open.is_empty() && gone.is_empty(), "{}\nnot there any more: {gone:?}", open.join("\n"));
}
/// What is a film in a film, or a part of one: versions of the nodes of a composition, the nodes that it was made of, what the master of a variant gave it. Each is called as it is called there.
#[test]
fn what_a_film_keeps_of_itself_is_seen() {
    let lut = |n: &str| format!("/OLD/{n}.cube");
    let node = |id: Id, n: &str| CompNode { id, kind: "corrector".into(), lut: lut(n), ..Default::default() };
    let mut p = Project::default();
    let mut read = CompNode { id: 11, kind: "3d.model".into(), ..Default::default() };
    let mut was = NodeState::default();
    was.params.set_text("path", "/OLD/version.obj");
    read.versions.push(Arc::new(was));
    let mut two = node(10, "now");
    two.versions.push(Arc::new(NodeState { lut: lut("version"), runs: vec![TextRun { image: "/OLD/letter.png".into(), ..Default::default() }], ..Default::default() }));
    p.comps.insert(9, Arc::new(Comp { id: 9, nodes: vec![two, read], made: Some(Arc::new(vec![node(12, "made")])), ..Default::default() }));
    let grade = Arc::new(Grade { nodes: vec![Node { id: 21, lut: lut("laid"), ..Default::default() }], ..Default::default() });
    let laid = Sequence { id: 20, grade: Some(grade), ..Default::default() };
    p.story = Arc::new(Story { variants: [(20, Variant { laid: Some(Arc::new(laid)), ..Default::default() })].into(), ..Default::default() });
    p.queue.push(RenderJob { id: 30, photos: Some(PhotoJob { watermark: "/OLD/mark.png".into(), ..Default::default() }), ..Default::default() });
    let all: Vec<(Place, String)> = list(&p).into_keys().collect();
    for (k, s) in [(Place::Lut, lut("now")), (Place::Lut, lut("version")), (Place::Lut, lut("made")), (Place::Lut, lut("laid")), (Place::Picture, "/OLD/letter.png".into()), (Place::Picture, "/OLD/mark.png".into()), (Place::Model, "/OLD/version.obj".into())] {
        assert!(all.contains(&(k, s.clone())), "{s} is not seen: {all:?}")
    }
    rename(&mut p, |_, s| s.strip_prefix("/OLD").map(|r| format!("/NEW{r}")));
    let t = serde_json::to_string(&p).unwrap();
    assert!(!t.contains("/OLD") && t.matches("/NEW").count() == 7, "{t}");
}
