//! Pictures put in line and spread out, the gapless storyline and what is connected to it, multicam clips taken apart at their gaps and made of a
//! timeline, scripts and switcher recordings brought in: each is one call of `pn-commands`.
use super::acts;
use crate::session::Session;
use pn_base::Id;
use pn_model::*;
use pn_ui::i18n::Entry;
use pn_ui::prelude::{CmdPhase, Ui, tr, trf};
use serde_json::json;
use std::collections::HashSet;

pub const STRINGS: &[Entry] = &[
    ("menu.align", "Align", "对齐"),
    ("arrange.no_picture", "Choose a clip with a picture", "请选择带画面的片段"),
    ("arrange.three", "Choose three or more clips with pictures", "请选择三个或更多带画面的片段"),
    ("arrange.frame", "the frame", "画面"),
    ("arrange.safe", "the safe area", "安全框"),
    ("arrange.to", "{what} · to {to}", "{what} · 对齐{to}"),
    ("arrange.no_timeline", "No timeline is open", "没有打开的时间线"),
    ("arrange.angles", "A multicam timeline has angles side by side, not one storyline", "多机位时间线的机位并列，没有单一主线"),
    ("arrange.off_storyline", "Choose clips that are not on V1", "请选择不在 V1 上的片段"),
    ("arrange.no_multicam", "Choose a multicam clip, or open a multicam timeline", "请选择多机位片段，或打开多机位时间线"),
    ("arrange.is_multicam", "This timeline is a multicam timeline already", "此时间线已是多机位时间线"),
    ("arrange.no_originals", "No camera originals are linked to this multicam clip", "此多机位片段没有关联机内原素材"),
];
const ALIGN: [(&str, &str); 6] = [("layer.alignLeft", "left"), ("layer.alignCenter", "center"), ("layer.alignRight", "right"), ("layer.alignTop", "top"), ("layer.alignMiddle", "middle"), ("layer.alignBottom", "bottom")];
const SPREAD: [(&str, &str); 2] = [("layer.distributeX", "x"), ("layer.distributeY", "y")];
const OWN: [&str; 8] = ["clip.connect", "timeline.gapless", "multicam.splitGaps", "multicam.fromTimeline", "transcript.alignScript", "media.importSwitcher", "multicam.linkOriginals", "multicam.originals"];

fn addr(id: Id) -> String {
    format!("clip:{id}")
}
/// The pictures that are meant, each once.
fn pictures(s: &Session) -> Vec<ClipRef> {
    let mut seen = HashSet::new();
    s.target_video().into_iter().filter(|c| seen.insert(c.id)).collect()
}
/// Clips off the primary storyline.
fn hanging(s: &Session) -> Vec<ClipRef> {
    let Some(q) = s.seq() else { return vec![] };
    // (this is asked on every frame, also with thousands selected: one pass over the timeline, not one for every clip)
    let v1 = q.video.first().map(|t| t.id);
    let meant = s.target_clips();
    let ids: HashSet<Id> = meant.iter().map(|c| c.id).collect();
    let off: HashSet<Id> = q.tracks().filter(|t| Some(t.id) != v1 && t.kind != TrackKind::Subtitle).flat_map(|t| &t.clips).map(|c| c.id).filter(|i| ids.contains(i)).collect();
    meant.into_iter().filter(|c| off.contains(&c.id)).collect()
}
/// The multicam timeline that is meant: of the multicam clip that is the target, or the one that is open.
fn multicam_of(s: &Session) -> Option<SequenceRef> {
    let p = s.app.project();
    if let Some(c) = s.target_clip().filter(|c| c.kind == ClipKind::Multicam) {
        return p.seq(c.sequence).cloned();
    }
    s.seq().filter(|q| q.multicam).cloned()
}
/// Its angle clips that have a camera original: how many, and how many show it.
fn originals(q: &Sequence) -> (usize, usize) {
    let with: Vec<&ClipRef> = q.video.iter().flat_map(|t| &t.clips).filter(|c| c.takes.iter().any(|t| t.note == pn_commands::ORIGINAL)).collect();
    (with.len(), with.iter().filter(|c| c.takes.get(c.take as usize).is_some_and(|t| t.note == pn_commands::ORIGINAL)).count())
}
fn multicam_target(s: &Session) -> Option<serde_json::Value> {
    if let Some(c) = s.target_clip().filter(|c| c.kind == ClipKind::Multicam) {
        return Some(json!({"clip": addr(c.id)}));
    }
    s.seq().filter(|q| q.multicam).map(|q| json!({"timeline": format!("timeline:{}", q.id)}))
}
pub fn update(s: &mut Session, ui: &mut Ui) {
    let v = pictures(s);
    let one = if v.is_empty() { Err(tr("arrange.no_picture").text) } else { Ok(()) };
    for (id, _) in ALIGN {
        ui.cmds.enable(id, one);
    }
    let three = if v.len() >= 3 { Ok(()) } else { Err(tr("arrange.three").text) };
    for (id, _) in SPREAD {
        ui.cmds.enable(id, three);
    }
    let seq = s.seq().cloned();
    let g = match &seq {
        None => Err(tr("arrange.no_timeline").text),
        Some(q) if q.multicam => Err(tr("arrange.angles").text),
        Some(_) => Ok(()),
    };
    ui.cmds.enable("timeline.gapless", g);
    ui.cmds.set_on("timeline.gapless", seq.as_ref().is_some_and(|q| q.gapless));
    let c = if hanging(s).is_empty() { Err(tr("arrange.off_storyline").text) } else { Ok(()) };
    ui.cmds.enable("clip.connect", c);
    let m = if multicam_target(s).is_some() { Ok(()) } else { Err(tr("arrange.no_multicam").text) };
    ui.cmds.enable("multicam.splitGaps", m);
    ui.cmds.enable("multicam.linkOriginals", m.clone());
    let o = multicam_of(s).map(|q| originals(&q));
    ui.cmds.enable("multicam.originals", match o {
        None => m,
        Some((0, _)) => Err(tr("arrange.no_originals").text),
        Some(_) => Ok(()),
    });
    ui.cmds.set_on("multicam.originals", o.is_some_and(|(n, on)| n > 0 && on == n));
    let f = match &seq {
        _ if s.target_clip().is_some_and(|c| c.kind == ClipKind::Compound) => Ok(()),
        None => Err(tr("arrange.no_timeline").text),
        Some(q) if q.multicam => Err(tr("arrange.is_multicam").text),
        Some(_) => Ok(()),
    };
    ui.cmds.enable("multicam.fromTimeline", f);
    ui.cmds.enable("transcript.alignScript", Ok(()));
    ui.cmds.enable("media.importSwitcher", Ok(()));
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    let align = ALIGN.iter().find(|x| x.0 == id).map(|x| x.1);
    let spread = SPREAD.iter().find(|x| x.0 == id).map(|x| x.1);
    if align.is_none() && spread.is_none() && !OWN.contains(&id) {
        return false;
    }
    if !acts(phase) {
        return true;
    }
    let name = ui.cmds.label(id);
    if let Some(anchor) = align {
        let v = pictures(s);
        if v.is_empty() {
            return true;
        }
        // one picture: the frame, or the safe area that the viewer shows; several: the lead stays
        let lead = s.target_clip().filter(|c| v.len() > 1 && v.iter().any(|x| x.id == c.id)).or_else(|| (v.len() > 1).then(|| v[0].clone()));
        let (reference, to) = match &lead {
            Some(c) => (addr(c.id), crate::objects::clip_name(c).to_string()),
            None if s.overlays.safe_on(s.viewer_axis()) => ("safe".to_string(), tr("arrange.safe").text.to_string()),
            None => ("frame".to_string(), tr("arrange.frame").text.to_string()),
        };
        let label = trf("arrange.to", &[("what", &name), ("to", &to)]);
        let clips: Vec<String> = v.iter().map(|c| addr(c.id)).collect();
        s.run(ui, "edit", json!({"op": "align_frame", "clips": clips, "anchor": anchor, "reference": reference, "label": label}));
        return true;
    }
    if let Some(axis) = spread {
        let clips: Vec<String> = pictures(s).iter().map(|c| addr(c.id)).collect();
        s.run(ui, "edit", json!({"op": "distribute_frame", "clips": clips, "axis": axis, "label": name}));
        return true;
    }
    match id {
        "timeline.gapless" => {
            let on = s.seq().is_some_and(|q| q.gapless);
            if let Some(o) = s.run(ui, "timeline", json!({"op": "settings", "values": {"mode": if on { "tracks" } else { "gapless" }}, "label": name})) {
                super::media::told(s, ui, &o.json)
            }
        }
        "clip.connect" => {
            let clips: Vec<String> = hanging(s).iter().map(|c| addr(c.id)).collect();
            s.run(ui, "edit", json!({"op": "connect", "clips": clips, "label": name}));
        }
        "multicam.splitGaps" => {
            if let Some(mut a) = multicam_target(s) {
                a["op"] = json!("split_gaps");
                a["label"] = json!(name);
                s.run(ui, "multicam", a);
            }
        }
        "multicam.fromTimeline" => {
            let a = match s.target_clip().filter(|c| c.kind == ClipKind::Compound) {
                Some(c) => json!({"op": "from_timeline", "clip": addr(c.id), "label": name}),
                None => json!({"op": "from_timeline", "label": name}),
            };
            if let Some(o) = s.run(ui, "multicam", a) {
                super::media::told(s, ui, &o.json)
            }
        }
        "multicam.linkOriginals" => {
            if let Some(q) = multicam_of(s) {
                super::media::ask_originals(s, ui, q.id);
            }
        }
        "multicam.originals" => {
            if let Some(q) = multicam_of(s) {
                let (n, on) = originals(&q);
                s.run(ui, "multicam", json!({"op": "use_originals", "timeline": format!("timeline:{}", q.id), "on": !(n > 0 && on == n), "label": name}));
            }
        }
        "transcript.alignScript" => super::media::ask_script(s, ui),
        _ => super::media::ask_switcher(s, ui),
    }
    true
}
