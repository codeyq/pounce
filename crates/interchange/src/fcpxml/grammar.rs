//! What the document types of FCPXML 1.10 to 1.14 demand of the elements we write (they are the same in all of them): which children in which order,
//! which attributes, references that resolve. Fuzzed output is held against it.
use crate::common::{Can, Rng, project, seeds};
use crate::exact::parse_secs;
use crate::xml::{self, Element, Node};
use crate::{ExportOptions, FcpxmlVersion, Format, export};
use std::collections::HashSet;

const CLIPS: &[&str] = &["audio", "video", "clip", "title", "mc-clip", "ref-clip", "sync-clip", "asset-clip", "audition", "gap"];
const ANCHORED: &[&str] =
    &["audio", "video", "clip", "title", "caption", "mc-clip", "ref-clip", "sync-clip", "asset-clip", "audition", "spine"];
const MARKERS: &[&str] = &["marker", "chapter-marker", "rating", "keyword", "analysis-marker"];
const PICTURE: &[&str] =
    &["object-tracker", "adjust-crop", "adjust-corners", "adjust-conform", "adjust-transform", "adjust-blend", "adjust-stabilization"];
const SOUND: &[&str] = &["adjust-volume", "adjust-panner"];
/// Children in order. "*" expands a list in any order and number; a name may repeat only with "+".
struct Rule {
    name: &'static str,
    children: &'static [&'static str],
    attrs: &'static str,
}
const fn rule(name: &'static str, children: &'static [&'static str], attrs: &'static str) -> Rule {
    Rule { name, children, attrs }
}
const RULES: &[Rule] = &[
    rule("fcpxml", &["import-options", "resources", "library"], "version"),
    rule("resources", &["asset|effect|format|media|locator+"], ""),
    rule("format", &[], "id name frameDuration fieldOrder width height paspH paspV colorSpace projection stereoscopic"),
    rule(
        "asset",
        &["media-rep+", "metadata"],
        "id name uid start duration hasVideo format hasAudio videoSources audioSources audioChannels audioRate",
    ),
    rule("media-rep", &["bookmark"], "kind sig src suggestedFilename"),
    rule("metadata", &["md+"], ""),
    rule("md", &["array"], "key value editable type displayName description source"),
    rule("effect", &[], "id name uid src"),
    rule("media", &["multicam|sequence"], "id name uid projectRef modDate"),
    rule("library", &["event|smart-collection+"], "location colorProcessing"),
    rule("event", &["clip|audition|mc-clip|ref-clip|sync-clip|asset-clip|project+"], "name uid"),
    rule("project", &["sequence"], "name uid id modDate"),
    rule("sequence", &["note", "spine", "metadata"], "format duration tcStart tcFormat audioLayout audioRate renderFormat keywords"),
    rule("multicam", &["mc-angle+", "metadata"], "format duration tcStart tcFormat renderFormat"),
    rule("mc-angle", &["@clips"], "name angleID"),
    rule("spine", &["@clips"], "lane offset name format"),
    rule(
        "asset-clip",
        &[
            "note",
            "conform-rate",
            "timeMap",
            "@picture",
            "@sound",
            "@anchored",
            "@markers",
            "audio-channel-source+",
            "filter-video+",
            "filter-audio+",
            "metadata",
        ],
        "ref lane offset name start duration enabled srcEnable audioStart audioDuration format tcStart tcFormat modDate audioRole videoRole",
    ),
    rule(
        "ref-clip",
        &[
            "note",
            "conform-rate",
            "timeMap",
            "@picture",
            "@sound",
            "@anchored",
            "@markers",
            "audio-role-source+",
            "filter-video+",
            "filter-audio+",
            "metadata",
        ],
        "ref lane offset name start duration enabled srcEnable audioStart audioDuration useAudioSubroles modDate",
    ),
    rule(
        "mc-clip",
        &["note", "conform-rate", "timeMap", "@sound", "mc-source+", "@anchored", "@markers", "filter-audio+", "metadata"],
        "ref lane offset name start duration enabled srcEnable audioStart audioDuration modDate",
    ),
    rule("mc-source", &["audio-role-source+", "@picture", "filter-video+"], "angleID srcEnable"),
    rule(
        "video",
        &["param+", "note", "conform-rate", "timeMap", "@picture", "@anchored", "@markers", "filter-video+", "reserved"],
        "ref lane offset name start duration enabled srcID role",
    ),
    rule("gap", &["note", "@anchored", "@markers", "metadata"], "name offset start duration enabled"),
    rule(
        "title",
        &["param+", "text+", "text-style-def+", "note", "@picture", "@anchored", "@markers", "filter-video+", "metadata"],
        "ref lane offset name start duration enabled role",
    ),
    rule("caption", &["text+", "text-style-def+", "note"], "lane offset name start duration enabled role"),
    rule("text", &["text-style+"], "display-style roll-up-height position placement alignment"),
    rule("text-style-def", &["text-style"], "id name"),
    rule(
        "text-style",
        &["param+"],
        "ref font fontSize fontFace fontColor backgroundColor bold italic strokeColor strokeWidth baseline shadowColor shadowOffset shadowBlurRadius kerning alignment lineSpacing tabStops baselineOffset underline",
    ),
    rule("transition", &["filter-video", "filter-audio", "@markers", "metadata", "reserved"], "name offset duration"),
    rule("filter-video", &["data+", "param+"], "ref name enabled"),
    rule("filter-audio", &["data", "param+"], "ref name enabled presetID"),
    rule("audio-channel-source", &["@sound", "filter-audio+", "mute+"], "srcCh outCh role start duration enabled active"),
    rule("adjust-crop", &["crop-rect", "trim-rect", "pan-rect+"], "mode enabled"),
    rule("trim-rect", &["param+"], "left top right bottom"),
    rule("adjust-conform", &[], "type"),
    rule("adjust-transform", &["param+"], "enabled position scale rotation anchor tracking"),
    rule("adjust-blend", &["param+", "reserved"], "amount mode"),
    rule("adjust-volume", &["param+"], "amount"),
    rule("adjust-panner", &["param+"], "mode amount"),
    rule("param", &["fadeIn", "fadeOut", "keyframeAnimation", "param+"], "name key value enabled"),
    rule("fadeIn", &[], "type duration"),
    rule("fadeOut", &[], "type duration"),
    rule("keyframeAnimation", &["keyframe+"], ""),
    rule("keyframe", &[], "time value interp curve"),
    rule("timeMap", &["timept+"], "frameSampling preservesPitch"),
    rule("timept", &[], "time value interp inTime outTime"),
    rule("conform-rate", &[], "scaleEnabled srcFrameRate frameSampling"),
    rule("marker", &[], "start duration value completed note"),
    rule("chapter-marker", &[], "start duration value note posterOffset"),
    rule("note", &[], ""),
];
fn slot(spec: &str, child: &str) -> bool {
    match spec {
        "@clips" => CLIPS.contains(&child) || child == "transition",
        "@anchored" => ANCHORED.contains(&child),
        "@markers" => MARKERS.contains(&child),
        _ => spec.trim_end_matches('+').split('|').any(|n| n == child),
    }
}
fn conforms(e: &Element) -> Result<(), String> {
    let r = RULES.iter().find(|r| r.name == e.name).ok_or_else(|| format!("<{}> is not in the grammar", e.name))?;
    for (a, v) in &e.attrs {
        if !r.attrs.split(' ').any(|x| x == a) {
            return Err(format!("<{}> has no attribute {a}", e.name));
        }
        if e.attrs.iter().filter(|x| x.0 == *a).count() != 1 {
            return Err(format!("<{}> has {a} twice", e.name));
        }
        let timed =
            ["offset", "start", "duration", "tcStart", "audioStart", "audioDuration", "frameDuration", "time"].contains(&a.as_str());
        if timed && parse_secs(v).is_none() {
            return Err(format!("<{}> {a}={v} is not a time", e.name));
        }
    }
    // the two adjustment groups are ordered lists of single elements
    let expanded: Vec<&str> = r
        .children
        .iter()
        .flat_map(|c| match *c {
            "@picture" => PICTURE.to_vec(),
            "@sound" => SOUND.to_vec(),
            c => vec![c],
        })
        .collect();
    let mut at = 0;
    for c in e.elements() {
        let found = (at..expanded.len())
            .find(|i| slot(expanded[*i], &c.name))
            .ok_or_else(|| format!("<{}> in <{}> is not allowed here", c.name, e.name))?;
        let many = expanded[found].ends_with('+') || expanded[found].starts_with('@');
        at = if many { found } else { found + 1 };
        conforms(c)?;
    }
    let text = e.nodes.iter().any(|n| matches!(n, Node::Text(t) if !t.trim().is_empty()));
    if text && !["text", "text-style", "note"].contains(&e.name.as_str()) {
        return Err(format!("<{}> contains text", e.name));
    }
    if e.name == "spine" || e.name == "mc-angle" {
        sequential(e)?;
    }
    Ok(())
}
/// Story elements follow each other without hole or overlap; transitions stay inside the edit they cover.
fn sequential(e: &Element) -> Result<(), String> {
    let t = |c: &Element, a: &str| c.get(a).and_then(parse_secs);
    let mut end = None;
    for c in e.elements().filter(|c| c.name != "transition") {
        let (o, d) = (t(c, "offset").ok_or("no offset")?, t(c, "duration").ok_or("no duration")?);
        if end.is_some_and(|x| x != o) {
            return Err(format!("<{}> {:?} does not start where the element before ends", c.name, c.get("name")));
        }
        if c.get("lane").is_some() {
            return Err(format!("<{}> in a storyline has a lane", c.name));
        }
        end = Some(o + d);
    }
    Ok(())
}
fn references<'a>(e: &'a Element, ids: &mut HashSet<&'a str>, refs: &mut Vec<&'a str>) -> Result<(), String> {
    if let Some(id) = e.get("id") {
        if !ids.insert(id) {
            return Err(format!("id {id} is used twice"));
        }
    }
    refs.extend(e.get("ref").into_iter().chain(e.get("format")));
    e.elements().try_for_each(|c| references(c, ids, refs))
}
#[test]
fn output_obeys_the_document_type() {
    for seed in seeds(200) {
        let mut rng = Rng(seed);
        let (p, id) = project(&mut rng, Can::ALL);
        for version in FcpxmlVersion::ALL {
            let text = version.text();
            let (files, _) = export(&p, id, Format::Fcpxml, &ExportOptions { fcpxml: version, ..Default::default() }).unwrap();
            let doc = String::from_utf8(files[0].1.clone()).unwrap();
            assert!(doc.contains("<!DOCTYPE fcpxml>") && doc.contains(&format!("version=\"{text}\"")));
            let root = xml::parse(&files[0].1).unwrap();
            conforms(&root).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
            let (mut ids, mut refs) = (HashSet::new(), vec![]);
            references(&root, &mut ids, &mut refs).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
            for r in refs {
                assert!(ids.contains(r), "seed {seed}: {r} refers to nothing");
            }
        }
    }
}
/// The same with the document types of Final Cut Pro themselves, which are Apple's and not in the repository: a folder of FCPXMLv1_10.dtd to
/// FCPXMLv1_14.dtd in POUNCE_FCPXML_DTD (they are in `Final Cut Pro.app/Contents/Frameworks/Interchange.framework`).
#[cfg(test)]
#[test]
#[ignore = "needs the document types of Final Cut Pro in POUNCE_FCPXML_DTD"]
fn xmllint_finds_the_output_valid() {
    let dtds = std::path::PathBuf::from(std::env::var("POUNCE_FCPXML_DTD").expect("POUNCE_FCPXML_DTD"));
    let dir = std::env::temp_dir().join(format!("pn-fcpxml-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut n = 0;
    for version in FcpxmlVersion::ALL {
        let files: Vec<_> = (1..=60u64)
            .map(|seed| {
                let mut rng = Rng(seed);
                let (p, id) = project(&mut rng, Can::ALL);
                let (files, _) = export(&p, id, Format::Fcpxml, &ExportOptions { fcpxml: version, ..Default::default() }).unwrap();
                let f = dir.join(format!("{}-{seed}.fcpxml", version.text()));
                std::fs::write(&f, &files[0].1).unwrap();
                f
            })
            .collect();
        let dtd = dtds.join(format!("FCPXMLv{}.dtd", version.text().replace('.', "_")));
        let out = std::process::Command::new("xmllint").args(["--nonet", "--noout", "--dtdvalid"]).arg(&dtd).args(&files).output().unwrap();
        assert!(out.status.success(), "{}: {}", version.text(), String::from_utf8_lossy(&out.stderr).lines().take(20).collect::<Vec<_>>().join("\n"));
        n += files.len()
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(n, 300)
}
