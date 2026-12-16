//! Han characters on the paper of lists and of contact sheets take the forms of the language that they are for, as those of a book do: given by
//! `language` (the window gives its own), else Japanese ones where the words have kana and Korean ones where they have Hangul, else Chinese ones.
//! The PDF is read without the code that wrote it: the fonts that its pages name, and their letters.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::json;

/// Two recordings whose names are of Han characters alone, both in a timeline of such a name.
fn kit(name: &str) -> Kit {
    let k = empty(name);
    let r = FrameRate::new(25, 1);
    let mut p = Project { name: "Film".into(), ..Default::default() };
    let mut ids = vec![];
    for n in ["直骨", "骨董"] {
        let v = VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: 500, duration: r.from_frame(500), ..Default::default() };
        let info = MediaInfo { video: vec![v], duration: r.from_frame(500), ..Default::default() };
        ids.push(p.add_media(MediaItem { name: format!("{n}.mov"), path: format!("/Users/somebody/{n}.mov"), info, offline: true, ..Default::default() }));
    }
    k.app.engine.doc.reset(p);
    k.ok("timeline", json!({"op": "create", "name": "直骨 骨董", "rate": "25", "size": [64, 64]}));
    for id in ids {
        k.ok("place", json!({"source": {"media": format!("media:{id}"), "in": "0f", "duration": "25f", "audio": false}, "mode": "append"}));
    }
    k
}
/// The families of the fonts of Chinese, Japanese and Korean that a PDF embeds (FontName of its descriptors, without the six letters of the part;
/// Latin letters beside them are in Helvetica).
fn families(b: &[u8]) -> Vec<String> {
    let s = String::from_utf8_lossy(b);
    let cjk = ["HiraginoSans", "STHeitiSC", "AppleSDGothicNeo", "ArialUnicodeMS"];
    let mut out: Vec<String> = s.split("/FontName /").skip(1).filter_map(|x| x.split_whitespace().next()?.split_once('+').map(|n| n.1.split('-').next().unwrap_or("").to_string())).filter(|f| cjk.contains(&f.as_str())).collect();
    out.sort();
    out.dedup();
    out
}
#[test]
fn lists_and_frame_sheets_take_the_forms_of_their_language() {
    let k = kit("paper-han");
    for (language, family) in [(Some("ja"), "HiraginoSans"), (Some("ko"), "AppleSDGothicNeo"), (Some("zh"), "STHeitiSC"), (Some("en"), "STHeitiSC"), (Some("de"), "STHeitiSC"), (None, "STHeitiSC")] {
        let with = |mut a: serde_json::Value| {
            if let Some(l) = language {
                a["language"] = json!(l)
            }
            a
        };
        let list = k.dir.join(format!("media-{}.pdf", language.unwrap_or("none")));
        k.ok("report", with(json!({"op": "write", "list": "media", "path": list})));
        let sheet = k.dir.join(format!("sheet-{}.pdf", language.unwrap_or("none")));
        k.ok("frame_save", with(json!({"op": "lightbox", "filter": "all", "path": sheet, "width": 256})));
        for f in [list, sheet] {
            let b = std::fs::read(&f).unwrap();
            let said = pn_interchange::report::pdf::text_of(&b).concat();
            assert!(said.contains("直骨") && said.contains("骨董"), "{}: {said}", f.display());
            assert_eq!(families(&b), [family], "{} {language:?}", f.display());
        }
    }
    // headings in Chinese of zh alone
    let list = k.dir.join("ja-headings.pdf");
    k.ok("report", json!({"op": "write", "list": "media", "path": list, "language": "ja"}));
    assert!(!pn_interchange::report::pdf::text_of(&std::fs::read(&list).unwrap()).concat().contains("名称"));
    // a language that is no language of the window
    assert!(k.no("report", json!({"op": "write", "list": "media", "path": k.dir.join("x.pdf"), "language": "it"})).contains("language"));
}
