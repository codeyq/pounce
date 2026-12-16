//! A track that ducks under nothing: said by the command that makes it so, and not again by the next one.
use pn_model::duck::{self, Why};
use pn_model::*;

/// Why a track ducks under nothing, in words.
fn why(s: &Sequence, w: Why) -> String {
    match w {
        Why::None => "no source was chosen".into(),
        Why::Gone(of) => format!("its source track:{of} is not there any more"),
        Why::Itself => "it is its own source".into(),
        Why::Muted(of) => format!("its source {} is muted", s.track_label(of)),
    }
}
/// Gates and compressors whose key was lost.
fn keys(s: &Sequence, was: Option<&Sequence>, own: pn_base::Id, label: &str, kind: &str, out: &mut Vec<String>) {
    let of = |q: &Sequence| -> Vec<(&'static str, Why)> {
        let (muted, p) = match q.track(own) {
            Some(t) => (t.muted, &t.audio),
            None => match q.bus(own) {
                Some(b) => (b.muted, &b.audio),
                None => return vec![],
            },
        };
        if muted { vec![] } else { duck::key_faults(q, own, p) }
    };
    let old = was.map(of).unwrap_or_default();
    for (k, w) in of(s).into_iter().filter(|x| !old.contains(x)) {
        let what = if k == duck::GATE_KEY { "gate" } else { "compressor" };
        let so = if k == duck::GATE_KEY { "it stays shut" } else { "it does nothing" };
        let why = why(s, w).replace("its source", "its key");
        out.push(format!("the {what} of {label} of '{}' listens to nothing: {why}, {so}; param_set(target={kind}:{label}, values={{\"{k}\": \"own\"}}) lets it listen to its own sound", s.name))
    }
}
/// The second input of a plug-in hears the track that it names, or that is refused.
pub(crate) fn fx_key(p: &Project, sid: pn_base::Id, fx: pn_base::Id) -> pn_base::Result<()> {
    let Some(q) = p.seq(sid) else { return Ok(()) };
    let of = |v: &[Effect]| v.iter().find(|e| e.id == fx).and_then(duck::fx_key);
    if let Some((t, to)) = q.audio.iter().find_map(|t| Some((t, of(&t.afx)?))) {
        let (own, it) = (q.track_label(t.id), q.track_label(to));
        pn_base::ensure!(to != t.id, "sidechain: {own} cannot be its own key; \"own\" is its own sound");
        pn_base::ensure!(!duck::in_a_circle(q, t.id, to), "sidechain: {it} listens to {own} already, at once or over others");
    } else if q.audio.iter().flat_map(|t| &t.clips).any(|c| of(&c.afx).is_some()) || of(&q.master_fx).is_some() {
        pn_base::bail!("sidechain: a plug-in hears another track on a track or on a bus; on a clip or on the main output it has its own sound alone")
    }
    Ok(())
}
pub(crate) fn lost(before: &Project, after: &Project) -> Vec<String> {
    if pn_model::actor() == "person" {
        return vec![];
    }
    let mut out = vec![];
    for (id, s) in after.sequences.changed_pairs(&before.sequences) {
        let was = before.sequences.get(id);
        if was.is_some_and(|w| std::sync::Arc::ptr_eq(w, s)) {
            continue;
        }
        // tracks, and the buses that something goes to
        let fed = |b: pn_base::Id| s.feeds().any(|(_, f)| f.goes_to(b));
        let tracks = s.audio.iter().filter(|t| !t.muted).map(|t| (t.id, s.track_label(t.id), "track", duck::fault(s, t)));
        let buses = s.buses.iter().filter(|b| !b.muted && fed(b.id)).map(|b| (b.id, s.bus_label(b.id), "bus", duck::fault_of(s, b.id, &b.audio)));
        for (own, label, kind, w) in tracks.chain(buses) {
            keys(s, was.map(|w| &**w), own, &label, kind, &mut out);
            let Some(w) = w else { continue };
            let old = was.and_then(|q| match q.track(own) {
                Some(o) if !o.muted => duck::fault(q, o),
                Some(_) => None,
                None => q.bus(own).filter(|b| !b.muted).and_then(|b| duck::fault_of(q, own, &b.audio)),
            });
            if old == Some(w) {
                continue;
            }
            let other = s.audio.iter().find(|x| x.id != own && !x.muted).map_or("A2".into(), |x| s.track_label(x.id));
            out.push(format!("{label} of '{}' ducks under nothing: {}; param_set(target={kind}:{label}, values={{\"duck_source\": \"{other}\"}}) names what it listens to", s.name, why(s, w)))
        }
    }
    out
}
