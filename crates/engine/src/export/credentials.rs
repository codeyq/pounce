//! What an AI did to a film (ai-provenance), as its content credentials say it: what is noted with clips (`pn_model::by_ai`), and networks that their settings ask for.
//! Nothing of a name, a place or a file is in it: what was done, by which program, and when it is seen or heard.
use super::*;
use pn_demux::credentials::{Did, Wanted};
use pn_model::by_ai;

/// More places of one thing are not listed: it is said of the film.
const PLACES: usize = 400;

/// Networks that settings ask for, and what of.
fn asked(e: &Effect) -> Option<(&'static str, &'static str)> {
    match e.kind.as_str() {
        "voice_isolation" => Some(("macOS (sound isolation)", "voice")),
        k => pn_render::networks::by_effect(k, &e.params).map(|_| ("Pounce (noise and detail networks)", "detail")),
    }
}
fn nets<'a>(grades: impl Iterator<Item = &'a Arc<Grade>>, fx: impl Iterator<Item = &'a Effect>) -> Vec<(&'static str, &'static str)> {
    let cleaned = grades.flat_map(|g| &g.nodes).any(|n| n.enabled && pn_render::networks::by_node(n).is_some());
    cleaned.then_some(("Pounce (noise and detail networks)", "detail")).into_iter().chain(fx.filter(|e| e.enabled).filter_map(asked)).collect()
}
/// What else is known of a clip or a timeline where it is in the film: networks that its settings ask for, frames and sizes that the system's processors
/// make.
fn more(p: &Project, of: by_ai::Of, add: &mut dyn FnMut(&str, &str)) {
    match of {
        by_ai::Of::Clip(c) => {
            let group = p.groups.iter().find(|g| c.group != 0 && g.id == c.group);
            let grades = c.own_grade().into_iter().chain(group.into_iter().flat_map(|g| g.pre.iter().chain(&g.post)));
            for (who, what) in nets(grades, c.fx.iter().chain(&c.afx).chain(group.into_iter().flat_map(|g| &g.fx))) {
                add(who, what)
            }
            // a model that changed how old a face looks (`face_age`)
            if let Some(who) = aged(p, &c.fx).or_else(|| group.and_then(|g| aged(p, &g.fx))) {
                add(&who, "age")
            }
            if let Some(who) = styled(p, c.fx.iter().chain(group.into_iter().flat_map(|g| &g.fx))) {
                add(&who, "style")
            }
            // frames that the system's processors make (`pn_render::fx::ml`): between frames where the clip is not at its own speed, larger where it is enlarged
            let v = pn_model::schemas::clip_video();
            let slow = c.speed != 1.0 || !c.remap.is_empty();
            if c.retime == RetimeMode::Ml && slow && c.kind == ClipKind::Media {
                add("macOS (frame interpolation)", "frames")
            }
            if c.video.i(v, pn_model::schemas::cv::UPSCALE, Time::ZERO) > 0 && c.video.i(v, pn_model::schemas::cv::UPSCALE_BY, Time::ZERO) == 1 {
                add("macOS (super resolution)", "size")
            }
        }
        // by networks that the settings of tracks, busses and the timeline ask for
        by_ai::Of::Timeline(seq, on) => {
            let fx = on.iter().flat_map(|t| t.fx.iter().chain(&t.afx)).chain(seq.buses.iter().filter(|b| !b.muted).flat_map(|b| &b.afx)).chain(&seq.master_fx).chain(&seq.fx);
            for (who, what) in nets(seq.grade.iter(), fx) {
                add(who, what)
            }
            if let Some(who) = styled(p, on.iter().flat_map(|t| &t.fx).chain(&seq.fx)) {
                add(&who, "style")
            }
        }
    }
}
/// Words of burn-ins that stand for names (`crate::burnin::TOKENS`): of the timeline, the project, the clip and of what was written of the take.
const NAMES: [&str; 9] = ["timeline", "project", "clip", "scene", "shot", "take", "reel", "camera", "note"];
/// Whether a film of this timeline draws names: burn-ins of the project, of its clips or of the job have a word for one.
fn draws_names(p: &Project, seq: &Sequence, job: Option<&ExportSettings>) -> bool {
    fn of(b: &pn_model::burns::Burn) -> impl Iterator<Item = &str> {
        pn_model::burns::TEXTS.iter().filter_map(|k| b.get(*k)).map(String::as_str)
    }
    let mut texts: Vec<&str> = of(&p.burn).collect();
    seq.tracks().flat_map(|t| &t.clips).for_each(|c| texts.extend(of(&c.burn)));
    if let Some(s) = job {
        texts.extend([&s.burn_top_left, &s.burn_top, &s.burn_top_right, &s.burn_bottom_left, &s.burn_bottom, &s.burn_bottom_right, &s.watermark].map(String::as_str))
    }
    texts.iter().any(|t| NAMES.iter().any(|n| t.contains(&format!("{{{n}}}"))))
}
/// What an AI did to what a range of a timeline shows and plays, in its time (`pn_model::by_ai::read`), with what networks that settings ask for made.
/// A name that an agent gave is text of the film where the film draws names.
pub fn by_ai(p: &Project, seq: &Sequence, span: (Time, Time)) -> Vec<(String, String, Vec<(Time, Time)>)> {
    of_job(p, seq, span, &Default::default(), None)
}
/// The same, of a movie of a job: with what an AI chose of the job's own settings, which counts for all of the film (`RenderJob::by_ai`), and the
/// burn-ins of the job (`settings`) where they draw names.
pub fn of_job(p: &Project, seq: &Sequence, (a, b): (Time, Time), job: &by_ai::ByAi, settings: Option<&ExportSettings>) -> Vec<(String, String, Vec<(Time, Time)>)> {
    let mut all = by_ai::read(p, seq, (a, b), &mut |of, add| more(p, of, add));
    all.extend(job.iter().flat_map(|(who, what)| what.iter().map(|w| (who.clone(), w.clone(), vec![(a, b)]))));
    let names = all.iter().any(|x| x.1 == "names") && draws_names(p, seq, settings);
    let mut out: BTreeMap<(String, String), Vec<(Time, Time)>> = BTreeMap::new();
    for (who, what, v) in all {
        let what = match what.as_str() {
            "names" if names => "text".to_string(),
            "names" => continue,
            _ => what,
        };
        out.entry((who, what)).or_default().extend(v)
    }
    out.into_iter()
        .map(|((who, what), mut v)| {
            v.sort_unstable();
            v.dedup();
            let mut o: Vec<(Time, Time)> = vec![];
            for (x, y) in v {
                match o.last_mut().filter(|l| x <= l.1) {
                    Some(l) => l.1 = l.1.max(y),
                    None => o.push((x, y)),
                }
            }
            (who, what, o)
        })
        .collect()
}
/// How an action is called there, and the source type of what came of it (C2PA 2.5, Table 4; the digital source types of IPTC,
/// cv.iptc.org/newscodes/digitalsourcetype: "algorithmicallyEnhanced", minor changes; "trainedAlgorithmicMedia", made by a trained model;
/// "compositeWithTrainedAlgorithmicMedia", of which a part was made by one).
const ACTIONS: [(&str, &str, &str, &str); 17] = [
    ("cut", "c2pa.edited", "Chosen, placed and cut", ENHANCED),
    ("speed", "c2pa.changedSpeed", "Speed", ENHANCED),
    ("picture", "c2pa.edited", "Place, size and movement of the picture", ENHANCED),
    ("colour", "c2pa.adjustedColor", "Colour", ENHANCED),
    ("effects", "c2pa.filtered", "Effects", ENHANCED),
    ("text", "c2pa.addedText", "Text", ENHANCED),
    ("sound", "c2pa.edited", "Sound", ENHANCED),
    ("detail", "c2pa.enhanced", "Noise and detail", ENHANCED),
    ("voice", "c2pa.enhanced", "Voice without its surroundings", ENHANCED),
    ("frames", "c2pa.enhanced", "Frames between frames", ENHANCED),
    ("size", "c2pa.resized", "Pictures enlarged", ENHANCED),
    // (aud-voice-tools, fx-face-age: what a model made of a person)
    ("speech", "c2pa.created", "Speech made from text by a voice of a model", "trainedAlgorithmicMedia"),
    ("voice_converted", "c2pa.edited", "A voice turned into another one by a model", "compositeWithTrainedAlgorithmicMedia"),
    ("style", "c2pa.edited", "Pictures in a style that a model makes", "compositeWithTrainedAlgorithmicMedia"),
    // (ai-gen-media, ai-gen-extend: what a provider made)
    ("generated", "c2pa.created", "Made from words by a model", "trainedAlgorithmicMedia"),
    ("extended", "c2pa.edited", "Frames or sound beyond the recording, made by a model", "compositeWithTrainedAlgorithmicMedia"),
    ("age", "c2pa.edited", "The apparent age of real faces changed by a model", "compositeWithTrainedAlgorithmicMedia"),
];
const ENHANCED: &str = "algorithmicallyEnhanced";
/// Who changes the apparent age of faces in a clip that has the effect for it: the network that the project uses for it.
fn aged(p: &Project, fx: &[Effect]) -> Option<String> {
    fx.iter().any(|e| e.enabled && e.kind == "face_age").then(|| format!("{} (network of face age)", p.networks.get("face_age").map_or("no network", |n| n.name.as_str())))
}
/// Whose style pictures have that have the effect for it.
fn styled<'a>(p: &Project, mut fx: impl Iterator<Item = &'a Effect>) -> Option<String> {
    fx.any(|e| e.enabled && e.kind == "style_transfer").then(|| format!("{} (style transfer)", p.networks.get("style").map_or("no model", |n| n.name.as_str())))
}
/// The credentials of a movie of this job. None: they are off.
pub(super) fn wanted(p: &Project, seq: &Sequence, span: (Time, Time), s: &ExportSettings, film: &dyn Fn(Time) -> Time) -> Option<Wanted> {
    s.credentials.then(|| Wanted {
        version: env!("CARGO_PKG_VERSION").into(),
        name: s.credentials_name.trim().into(),
        did: of_job(p, seq, span, &s.by_ai, Some(s))
            .into_iter()
            .map(|(by, what, v)| {
                let (_, action, says, source) = ACTIONS.into_iter().find(|a| a.0 == what).unwrap_or(("", "c2pa.edited", "", ENHANCED));
                let places = v.iter().map(|(x, y)| (film(*x).secs(), film(*y).secs())).collect();
                Did { action: action.into(), by, source: source.into(), what: says.into(), spans: if v.len() > PLACES { vec![] } else { places } }
            })
            .collect(),
    })
}
