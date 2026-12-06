//! Transition ids of Pounce ↔ the names other applications use.
use pn_model::*;

pub(crate) const DISSOLVE: &str = "cross_dissolve";
pub(crate) const AUDIO_FADE: &str = "audio_fade";
/// Names of other applications that mean exactly one of ours. The English names of the schema table count as well.
const SYNONYMS: [(&str, &[&str]); 12] = [
    (DISSOLVE, &["smpte dissolve", "dissolve", "cross fade", "crossfade", "fade"]),
    ("dip_to_color", &["dip to color dissolve", "dip to black", "dip to white", "fade in fade out dissolve", "fade to color"]),
    ("wipe", &["edge wipe"]),
    ("push", &["push slide"]),
    ("barn_door", &["barn doors", "center"]),
    ("clock_wipe", &["clock", "radial wipe"]),
    ("morph_cut", &["morph cut", "flow"]),
    ("bands", &["band wipe", "venetian blind wipe", "venetian blinds", "blinds"]),
    ("x_wipe", &["x"]),
    ("spiral_wipe", &["spiral"]),
    ("page_turn", &["page curl", "page peel"]),
    ("cube", &["cube spin"]),
];
/// Irises that other applications have as transitions of their own: "Star", "Arrow Iris", "Iris Diamond".
const SHAPES: [&str; 12] =
    ["rectangle", "diamond", "triangle", "star", "heart", "oval", "square", "pentagon", "hexagon", "cross", "arrow", "eye"];
fn iris_shape(n: &str) -> Option<&'static str> {
    let w: Vec<&str> = n.split(' ').filter(|w| !matches!(*w, "iris" | "shape")).collect();
    match w[..] {
        [x] if n.contains("iris") || matches!(x, "star" | "heart") => SHAPES.iter().find(|s| **s == x).copied(),
        ["box"] => Some("rectangle"),
        _ => None,
    }
}
/// Kinds of ours that others have as transitions of their own: name, kind, parameter, its choice.
const CHOICES: [(&str, &str, &str, &str); 4] = [
    ("band", "bands", "pattern", "bands"),
    ("checker", "bands", "pattern", "checkers"),
    ("checkerboard", "bands", "pattern", "checkers"),
    ("checker wipe", "bands", "pattern", "checkers"),
];
/// Transitions that come with Final Cut and do what one of ours does: (kind, parameter, choice), name, identifier. Not every one of theirs: where the
/// picture between would be another one, a cross dissolve is the more honest stand-in. The identifiers are those of the effect registry of
/// https://github.com/DareDev256/fcp-mcp-server (fcpxml/writer.py), whose tests hold them against the Filters.bundle of Final Cut 12.4; the one of the
/// cross dissolve is the one that Final Cut writes in our own samples.
const FINAL_CUT: [((&str, &str, &str), &str, &str); 9] = [
    ((DISSOLVE, "", ""), "Cross Dissolve", "FxPlug:4731E73A-8DAC-4113-9A30-AE85B1761265"),
    (("dip_to_color", "", ""), "Fade To Color", "FxPlug:F779C565-486D-4633-8035-0374B4DB8F5C"),
    (("wipe", "", ""), "Wipe", "FxPlug:857E2FBA-98DB-411B-A88C-CE6ABC1F65D8"),
    (("slide", "", ""), "Slide", "FxPlug:6AAB0D54-FCD8-4EBD-A62D-D352A5ED1648"),
    (("bands", "pattern", "bands"), "Band", "FxPlug:8AD995CC-8DD6-4652-A3D2-B1468DCC6203"),
    (("bands", "pattern", "checkers"), "Checker", "FxPlug:BD9D0933-6EB1-4E58-A8E7-3B49B552ED0C"),
    (("barn_door", "", ""), "Center", "FxPlug:539C8A29-BBED-4670-B774-338109A7DB68"),
    (("clock_wipe", "", ""), "Clock", "FxPlug:B2C3F87B-2A21-4E13-8173-46ED4FEBC57A"),
    (("iris", "shape", "star"), "Star", "FxPlug:F92E8AA4-FEB7-4746-B049-287D956E1716"),
];
fn with_choice(kind: &str, param: &str, choice: &str) -> Transition {
    let mut t = Transition { kind: kind.into(), ..Default::default() };
    if let Some(s) = schemas::transition(kind) {
        let i = s.def(param).and_then(|d| d.choices.iter().position(|c| *c == choice));
        if let Some(i) = i {
            let _ = t.params.set(s, param, [i as f32, 0.0, 0.0, 0.0], None);
        }
    }
    t
}
fn choice(t: &Transition, param: &str) -> Option<&'static str> {
    let s = schemas::transition(&t.kind)?;
    let d = s.def(param)?;
    d.choices.get(t.params.value(s, param, pn_base::Time::ZERO)[0] as usize).copied()
}
/// Name and identifier of Final Cut's transition that does the same.
pub(crate) fn final_cut(t: &Transition) -> Option<(&'static str, &'static str)> {
    let fits = |(kind, param, c): (&str, &str, &str)| t.kind == kind && (param.is_empty() || choice(t, param) == Some(c));
    FINAL_CUT.iter().find(|f| fits(f.0)).map(|f| (f.1, f.2))
}
/// Ours for a transition of Final Cut, whatever it is called in the language of that Mac.
pub(crate) fn from_final_cut(uid: &str) -> Option<Transition> {
    FINAL_CUT.iter().find(|f| f.2 == uid).map(|f| with_choice(f.0.0, f.0.1, f.0.2))
}
/// What to use instead when only the kind of a transition is known.
const LIKE: [(&str, &str); 7] = [
    ("gradient image", "matte_wipe"),
    ("wipe", "wipe"),
    ("iris", "iris"),
    ("dip", "dip_to_color"),
    ("push", "push"),
    ("slide", "slide"),
    ("dissolve", DISSOLVE),
];

fn plain(name: &str) -> String {
    name.trim().to_lowercase().replace(['_', '-', '.'], " ").split_whitespace().collect::<Vec<_>>().join(" ")
}
/// Known to the renderer, or one of the two ids the model promises.
pub(crate) fn exists(kind: &str) -> bool {
    kind == DISSOLVE || kind == AUDIO_FADE || schemas::transition(kind).is_some()
}
pub(crate) fn is_dissolve(kind: &str) -> bool {
    kind == DISSOLVE
}
pub(crate) fn is_wipe(kind: &str) -> bool {
    kind == "wipe"
}
/// The transition for another application's name, and whether it is the same one. Length and place are the caller's.
pub(crate) fn from_name(name: &str, audio: bool) -> (Transition, bool) {
    let n = plain(name);
    if audio {
        let known = ["fade", "dissolve", "constant power", "constant gain", "equal power", "equal gain"].iter().any(|w| n.contains(w));
        return (Transition { kind: AUDIO_FADE.into(), ..Default::default() }, known);
    }
    let own = schemas::TRANSITIONS.iter().find(|s| plain(s.id) == n || plain(s.en) == n).map(|s| s.id);
    if let Some(c) = CHOICES.iter().find(|c| c.0 == n) {
        return (with_choice(c.1, c.2, c.3), true);
    }
    let shape = iris_shape(&n);
    let same = own
        .or(shape.map(|_| "iris"))
        .or_else(|| SYNONYMS.iter().find(|s| s.1.contains(&n.as_str())).map(|s| s.0))
        .filter(|k| exists(k) && *k != AUDIO_FADE);
    let kind = same.or_else(|| LIKE.iter().find(|l| n.contains(l.0)).map(|l| l.1).filter(|k| exists(k))).unwrap_or(DISSOLVE);
    let mut t = Transition { kind: kind.into(), ..Default::default() };
    if let Some(x) = shape.filter(|_| kind == "iris") {
        t = with_choice("iris", "shape", x);
    }
    if n == "dip to white" {
        if let Some(s) = schemas::transition(kind) {
            let _ = t.params.set(s, "color", [1.0; 4], None);
        }
    }
    (t, same.is_some())
}
/// Name shown by other applications.
pub(crate) fn display_name(kind: &str) -> String {
    match kind {
        DISSOLVE => "Cross Dissolve".into(),
        AUDIO_FADE => "Cross Fade".into(),
        _ => schemas::transition(kind).map_or_else(|| kind.replace('_', " "), |s| s.en.replace("Colour", "Color")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        for (n, kind, same) in [
            ("SMPTE_Dissolve", DISSOLVE, true),
            ("Cross Dissolve", DISSOLVE, true),
            ("Dip To Color Dissolve", "dip_to_color", true),
            ("Edge Wipe", "wipe", true),
            ("EDGE WIPE", "wipe", true),
            ("Push Slide", "push", true),
            ("Film Dissolve", "film_dissolve", true),
            ("IRIS", "iris", true),
            ("Iris Diamond", "iris", true),
            ("Arrow Iris", "iris", true),
            ("Heart", "iris", true),
            ("Iris Cloud", "iris", false),
            ("Non-Additive Dissolve", "non_additive_dissolve", true),
            ("Smooth Cut", "morph_cut", true),
            ("Venetian Blind Wipe", "bands", true),
            ("Star Field", DISSOLVE, false),
            ("Fade To Color", "dip_to_color", true),
            ("Band", "bands", true),
            ("Checker", "bands", true),
            ("Center", "barn_door", true),
            ("Clock", "clock_wipe", true),
            ("Star", "iris", true),
            ("Slide", "slide", true),
            ("Gradient Image", "matte_wipe", false),
            ("", DISSOLVE, false),
        ] {
            let (t, s) = from_name(n, false);
            assert_eq!((t.kind.as_str(), s), (kind, same), "{n}");
        }
        for s in schemas::TRANSITIONS.iter().filter(|s| s.id != AUDIO_FADE) {
            assert_eq!((from_name(s.id, false).0.kind.as_str(), from_name(&display_name(s.id), false).0.kind.as_str()), (s.id, s.id));
        }
        // what is written as one of Final Cut's is read as the same one again, by its identifier and by its name
        for ((kind, param, c), name, uid) in FINAL_CUT {
            let t = from_final_cut(uid).unwrap();
            assert_eq!((t.kind.as_str(), final_cut(&t)), (kind, Some((name, uid))));
            assert!(param.is_empty() || choice(&t, param) == Some(c), "{name}");
            let (n, same) = from_name(name, false);
            assert_eq!((n.kind.as_str(), final_cut(&n), same), (kind, Some((name, uid)), true));
        }
        for kind in ["whip_pan", "morph_cut", "iris", "bands", "push", "matte_wipe", AUDIO_FADE] {
            assert_eq!(final_cut(&Transition { kind: kind.into(), ..Default::default() }), None, "{kind}");
        }
        assert_eq!(display_name("dip_to_color"), "Dip to Color", "as others write it");
        let eye = from_name("Eye Iris", false).0;
        assert_eq!(eye.params.to_view(schemas::transition("iris").unwrap(), None)["shape"], "eye");
        let white = from_name("Dip to White", false).0;
        assert_eq!(white.params.value(schemas::transition("dip_to_color").unwrap(), "color", pn_base::Time::ZERO), [1.0; 4]);
        assert_eq!((from_name("Cross Fade 0DB", true).1, from_name("Star Wipe", true).1), (true, false));
    }
}
