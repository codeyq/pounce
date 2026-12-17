//! Folders that a program is held to: one gate where something comes into a project, whichever field or parameter it is (mcp-permissions).
use pn_base::*;
use pn_model::fence::{FILES, Fence, WORDS, check, within};
use pn_model::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Folders of a project: they are files as well, and count from its file (`places::folder`).
const FOLDERS: &[&str] = &["media", "proxies", "stills", "renders", "cache", "shots"];
/// Texts that name something inside of the project or of Pounce (an id, a kind, a space, a codec), or come from a file that was read. The gate is on them
/// too: text that looks like a path is held to the folders. What is in `WORDS` is let through.
const NAMES: &[&str] = &[
    // the key that a project is locked with
    "sealed",
    // what a recording says of itself
    "codec", "profile", "projection", "fourcc", "role", "container", "reel", "camera", "log_transfer", "color_space", "color_reason", "timecode", "start_tc", "meta", "fields",
    // names inside of an OpenColorIO configuration, and of deliverables
    "ocio_display", "ocio_view", "ocio_looks", "display", "view", "looks", "correction", "target",
    // ids, kinds and choices
    "id", "kind", "format", "uuid", "uid", "of", "space", "param", "fx", "generator", "shared", "method", "preset", "query", "working", "output", "drt", "gamut_limit", "broadcast_safe", "white", "sdr_to_hdr", "hdr_to_sdr", "lut_input", "lut_output", "color_space_override", "default_grade", "version", "color",
    "layout", "raw", "hash", "state", "ui", "vars", "source", "text", "link", "matches", "input", "track", "object", "field", "choices", "unit", "font", "group", "key", "value", "keys",
    // a job of photos: how large (long, short …), how it is sharpened, where its watermark stands; the watermark is words or a picture by its path, as on renders
    "within", "sharpen", "watermark_position", "watermark", "border", "border_shape",
    // a network by its id and the checksum of its numbers
    "networks", "sha256",
    // a record of consent: the day, the voice by the id of its package, who wrote it down
    "when", "voice", "written_by",
    // trees of their own, in which every text is looked at by how it looks
    "recipes", "made", "def",
    // whom a cover is for, as the list of faces names them ("person:1, plate:2"): it is compared and parted, never opened
    "hides",
    // functions, and what is never in a file of a project
    "marked", "definition",
    "used", "other", "actor", "now", "opening", "host", "left_out", "kept", "new", "unknown", "from", "to", "session", "volume", "who", "was", "film", "maybe", "file", "base",
];
fn src(name: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(name)).unwrap()
}
/// Every text of the model is a file, or words, or a name of something inside: whoever adds one says which. And every text among the parameters.
#[test]
fn every_text_is_a_file_or_words() {
    let known = |n: &str| FILES.contains(&n) || WORDS.contains(&n) || FOLDERS.contains(&n) || NAMES.contains(&n);
    let mut open = vec![];
    let mut n = 0;
    // what a project is made of
    for f in ["model.rs", "records.rs", "comp.rs", "rich.rs", "story.rs", "transcript.rs", "seen.rs", "mixing.rs", "own_spaces.rs", "camera_rules.rs", "vector.rs", "params.rs", "plugins.rs", "found_light.rs"] {
        let text = src(f);
        let mut at = text.as_str();
        while let Some(i) = at.find("pub ") {
            at = &at[i + 4..];
            let Some((name, rest)) = at.split_once(':') else { break };
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
                continue;
            }
            // the type: up to a comma outside of brackets, or the end of the line
            let (mut depth, mut ty) = (0, String::new());
            for c in rest.chars() {
                match c {
                    '<' | '(' | '[' => depth += 1,
                    '>' | ')' | ']' => depth -= 1,
                    ',' | '}' | '\n' | ';' | '=' if depth <= 0 => break,
                    _ => {}
                }
                ty.push(c);
            }
            let textual = ["String", "str>", "PathBuf", "Value"].iter().any(|t| ty.contains(t)) && !ty.contains("'static");
            if textual {
                n += 1;
                if !known(name) {
                    open.push(format!("{f}: {name}: {}: is it a file (fence::FILES), words that people write (fence::WORDS), or a name (this test)?", ty.trim()));
                }
            }
        }
    }
    assert!(n > 60, "{n}");
    // parameters
    let mut p = 0;
    for f in ["schemas.rs", "schemas_audio.rs", "schemas_fx.rs", "schemas_job.rs", "schemas_mix.rs", "schemas_title.rs", "comp_kinds.rs", "comp_more.rs"] {
        let text = src(f);
        for (i, _) in text.match_indices("txt(\"") {
            let id = text[i + 5..].split('"').next().unwrap();
            p += 1;
            let names = ["in_space", "out_space", "node_space", "color_space", "duck_source", "gate_key", "comp_key", "media", "audio_of", "grade_version", "watermark", "path_points", "audio_languages", "layer", "curve", "edits", "roles", "stamps", "map", "hooks", "spots"];
            if !FILES.contains(&id) && !WORDS.contains(&id) && !NAMES.contains(&id) && !names.contains(&id) {
                open.push(format!("{f}: the parameter {id}: is it a file?"));
            }
        }
        // nothing makes a text parameter in another way
        assert!(text.matches(", Str, ").count() <= 1, "{f}: text parameters are made with txt()");
    }
    assert!(p > 20, "{p}");
    assert!(open.is_empty(), "{}", open.join("\n"));
    // the same name is not both
    assert!(FILES.iter().all(|f| !WORDS.contains(f)));
}
fn film() -> Project {
    let mut p = Project { uuid: new_uuid(), path: "/in/film.pounce".into(), ..Default::default() };
    let m = p.add_media(MediaItem { name: "a".into(), path: "/in/a.mov".into(), ..Default::default() });
    let c = Clip { id: 900, media: m, dur: Time::SECOND, ..Default::default() };
    p.add_sequence(Sequence { name: "T".into(), rate: FrameRate::new(25, 1), video: vec![Arc::new(Track { id: 901, clips: vec![Arc::new(c)], ..Default::default() })], ..Default::default() });
    p
}
fn held<R>(f: impl FnOnce() -> R) -> R {
    within(Some(Arc::new(Fence::new(&[PathBuf::from("/in")], &[PathBuf::from("/own")], "Nobody."))), f)
}
/// Whatever it stands in: media, proxies, LUTs, effects, jobs, folders, a text of a newer version; not what people write, and not what was there.
#[test]
fn what_is_named_lies_in_the_folders() {
    let before = film();
    let no = |what: &str, f: &dyn Fn(&mut Project, &str)| {
        for bad in ["/out/x.cube", "/in/../out/x.cube", "../out/x.cube", "~/x.cube"] {
            let mut p = before.clone();
            f(&mut p, bad);
            assert!(check(&before, &p).is_ok(), "nobody is held: {what}");
            let e = held(|| check(&before, &p)).err().unwrap_or_else(|| panic!("{what} {bad} came in")).to_string();
            assert!(e.contains("none of the folders") && e.contains("/in") && e.contains("Nobody."), "{e}");
            // what is there already stays
            let mut q = p.clone();
            q.notes = "changed".into();
            held(|| check(&p, &q)).unwrap_or_else(|e| panic!("{what}: {e}"));
        }
        for good in ["/in/x.cube", "/in/deep/x.cube", "/own/x.cube"] {
            let mut p = before.clone();
            f(&mut p, good);
            held(|| check(&before, &p)).unwrap_or_else(|e| panic!("{what} {good}: {e}"));
        }
    };
    let sid = before.active_sequence;
    no("a medium", &|p, s| _ = p.add_media(MediaItem { path: s.into(), ..Default::default() }));
    no("another file of a medium", &|p, s| p.media_mut(1).unwrap().path = s.into());
    no("a proxy", &|p, s| p.media_mut(1).unwrap().proxy_path = s.into());
    no("the LUT of a medium", &|p, s| p.media_mut(1).unwrap().pipeline.lut = s.into());
    no("the look of a medium", &|p, s| p.media_mut(1).unwrap().pipeline.look = s.into());
    no("a LUT effect", &|p, s| {
        let mut e = Effect::new(77, "lut");
        e.params.set_text("path", s);
        p.clip_mut(sid, 900).unwrap().fx.push(e)
    });
    no("a response", &|p, s| {
        let mut e = Effect::new(77, "convolution");
        e.params.set_text("ir", s);
        p.clip_mut(sid, 900).unwrap().afx.push(e)
    });
    // an effect that nobody has thought of yet
    no("a parameter of tomorrow", &|p, s| {
        let mut e = Effect::new(77, "gaussian_blur");
        e.params.set_text("picture_of_tomorrow", s);
        p.clip_mut(sid, 900).unwrap().fx.push(e)
    });
    no("the LUT of a node", &|p, s| {
        let mut g = Grade::default();
        g.nodes.push(Node { id: 5, lut: s.into(), ..Default::default() });
        p.clip_mut(sid, 900).unwrap().grade = Some(Arc::new(g))
    });
    for id in ["location", "cover", "watermark"] {
        no(id, &move |p, s| p.draft.params.set_text(id, s));
    }
    no("a folder for LUTs", &|p, s| p.lut_dirs.push(s.into()));
    no("the rule of a camera", &|p, s| p.camera_rules.push(CameraRule { matches: "x".into(), pipeline: ColorPipeline { lut: s.into(), ..Default::default() } }));
    no("the folder of proxies", &|p, s| p.folders.proxies = s.into());
    no("a still", &|p, s| p.stills.push(Still { id: 9, image_path: s.into(), ..Default::default() }));
    // where people write
    for f in [&(|p: &mut Project, s: &str| p.notes = s.into()) as &dyn Fn(&mut Project, &str), &|p, s| _ = p.vars.insert("x".into(), s.into()), &|p, s| p.clip_mut(sid, 900).unwrap().name = s.into()] {
        let mut p = before.clone();
        f(&mut p, "/out/x");
        held(|| check(&before, &p)).unwrap();
    }
}
/// A link in the folder leads where it leads.
#[test]
fn links_lead_out() {
    let dir = std::env::temp_dir().join(format!("pn-fence-{}", std::process::id())).join("real");
    let (inside, outside) = (dir.join("in"), dir.join("out"));
    for d in [&inside.join("deep"), &outside] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(outside.join("x.cube"), "x").unwrap();
    std::os::unix::fs::symlink(&outside, inside.join("way")).ok();
    std::os::unix::fs::symlink(outside.join("x.cube"), inside.join("one.cube")).ok();
    let before = film();
    let f = Some(Arc::new(Fence::new(&[inside.clone()], &[], "")));
    for (n, good) in [("way/x.cube", false), ("one.cube", false), ("two.cube", true), ("way/../two.cube", false), ("deep/../two.cube", true), ("WAY/x.cube", false)] {
        let mut p = before.clone();
        p.media_mut(1).unwrap().pipeline.lut = inside.join(n).to_string_lossy().into_owned();
        assert_eq!(within(f.clone(), || check(&before, &p)).is_ok(), good, "{n}");
    }
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}
/// An edit of a document, a gesture, a rehearsal on a draft: the same gate; undo and redo go where the project was.
#[test]
fn the_gate_is_in_every_edit() {
    let doc = Document::new(film());
    let bad = |p: &mut Project| {
        p.media_mut(1).unwrap().proxy_path = "/out/x.mov".into();
        Ok(())
    };
    held(|| {
        assert!(doc.edit("x", "", bad).is_err());
        doc.gesture_begin("x");
        assert!(doc.gesture(bad).is_err());
        doc.gesture_cancel();
    });
    assert_eq!(doc.snapshot().media[&1].proxy_path, "");
    // a person's edit, which a program takes back and does again
    doc.edit("x", "", bad).unwrap();
    held(|| {
        assert!(doc.undo() && doc.snapshot().media[&1].proxy_path.is_empty());
        assert!(doc.redo() && doc.snapshot().media[&1].proxy_path == "/out/x.mov");
        doc.edit("y", "", |p| {
            p.notes = "y".into();
            Ok(())
        })
        .unwrap();
    });
}
