//! People, plates and screens that are covered in a film, and what a render shows of their clips that nobody has looked at (`pn_model::looked`): said before it begins, and when it is done. Files of
//! single clips have handles only as far as somebody looked.
use crate::export::{ExportSettings, Kind, Mode, individual};
use crate::job::{Finding, Level};
use pn_base::*;
use pn_model::looked::{self, Unseen};
use pn_model::*;

fn named(l: &[&Unseen]) -> (String, Vec<String>) {
    let mut names: Vec<String> = vec![];
    l.iter().filter(|u| !u.name.is_empty()).for_each(|u| if !names.contains(&u.name) { names.push(u.name.clone()) });
    let mut s = l.iter().take(6).map(|u| format!("clip:{} '{}'", u.clip, u.name)).collect::<Vec<_>>().join(", ");
    if l.len() > 6 {
        s += &format!(" and {} more", l.len() - 6)
    }
    names.truncate(10);
    (s, names)
}
/// What is to be said of a render of these frames.
pub fn findings(p: &Project, s: &Sequence, set: &ExportSettings, range: (i64, i64)) -> Vec<Finding> {
    let mut out = vec![];
    if set.kind == Kind::AudioOnly {
        return out;
    }
    let (from, to) = (s.rate.from_frame(range.0), s.rate.from_frame(range.1));
    let mut say = |level: Level, l: &[&Unseen], count: i64, text: &dyn Fn(&str) -> String| {
        if l.is_empty() {
            return;
        }
        let (who, names) = named(l);
        let mut f = Finding::new("covers", level, text(&who));
        (f.names, f.count) = (names, count.max(0) as usize);
        f.at = l.iter().take(50).map(|u| u.from.secs()).collect();
        out.push(f)
    };
    let all = looked::all_unseen(p, s, from, to);
    let ids = |l: &[&Unseen]| l.iter().take(20).map(|u| format!("\"clip:{}\"", u.clip)).collect::<Vec<_>>().join(", ");
    // (what is asked for by itself is faces; a timeline inside of this one is named)
    let more = |l: &[&Unseen]| {
        let kinds: Vec<&str> = looked::KINDS.into_iter().filter(|k| l.iter().any(|u| u.kinds.contains(k))).collect();
        let inside = l.iter().find(|u| u.inside != 0).map_or(String::new(), |u| format!(", timeline: \"timeline:{}\"", u.inside));
        if kinds == looked::KINDS[..1] { inside } else { format!(", kinds: {kinds:?}{inside}") }
    };
    let (old, new): (Vec<&Unseen>, Vec<&Unseen>) = all.iter().partition(|u| u.unknown);
    let frames: i64 = new.iter().map(|u| u.frames).sum();
    say(Level::Error, &new, frames, &|w| format!("{w}: {frames} frames of what is shown now nobody has looked at, and somebody may be seen there. privacy(op=find, clips: [{}]{}) and op=apply cover whoever is", ids(&new), more(&new)));
    say(Level::Warning, &old, 0, &|w| format!("{w}: covered by a version of Pounce that did not write down what was looked at: privacy(op=check, clips: [{}]{}) looks at every picture", ids(&old), more(&old)));
    let seen: Vec<(Unseen, usize)> = looked::each(p, s, from, to).into_iter().filter(|x| looked::covered(x.1))
        .map(|(q, c, _)| (Unseen { clip: c.id, name: c.name.clone(), inside: if q.id == s.id { 0 } else { q.id }, frames: 0, from: c.start, to: c.end(), kinds: vec![], covered: true, unknown: false }, looked::open(c).len())).collect();
    // (the picture without its grade is the recording)
    if set.bypass_grades {
        let bare: Vec<&Unseen> = seen.iter().map(|x| &x.0).collect();
        say(Level::Warning, &bare, 1, &|w| format!("{w}: rendered without grades, and so without covers: what they hide is seen. bypass_grades=false covers it"));
        return out;
    }
    let open: Vec<&Unseen> = seen.iter().filter(|x| x.1 > 0).map(|x| &x.0).collect();
    let n: usize = seen.iter().map(|x| x.1).sum();
    say(Level::Error, &open, n as i64, &|w| format!("{w}: {n} covers hide nothing: they are switched off, or the picture goes past them, and whoever they are there for is seen. Switch them on, or take out those that are not wanted: privacy(op=list), grade_node(op=remove)"));
    if set.mode == Mode::Individual {
        let parts = individual::parts(p, s, range, set, "");
        // (a file at the rate of its recording has the frames between those that the timeline shows)
        let between: Vec<Unseen> = parts.iter().filter(|q| !all.iter().any(|u| u.clip == q.clip)).filter_map(|q| Some(Unseen { from: s.clip(q.clip)?.start, ..looked::unseen(p, &q.seq, q.clip)? })).collect();
        let n: i64 = between.iter().map(|u| u.frames).sum();
        say(Level::Warning, &between.iter().collect::<Vec<_>>(), 0, &|w| format!("{w}: its file has {n} frames of the recording between those that the timeline shows, which nobody has looked at: look at the file, or render in the rate of the timeline (source_size=false)"));
        let short: Vec<(Unseen, i64)> = parts.iter().filter(|q| q.less != (0, 0)).filter_map(|q| {
            let c = s.clip(q.clip)?;
            Some((Unseen { clip: c.id, name: c.name.clone(), inside: 0, frames: 0, from: c.start, to: c.end(), kinds: vec![], covered: true, unknown: false }, q.less.0 + q.less.1))
        }).collect();
        let n: i64 = short.iter().map(|x| x.1).sum();
        say(Level::Warning, &short.iter().map(|x| &x.0).collect::<Vec<_>>(), -1, &|w| format!("{w}: nobody has looked at what lies before and behind it: {n} frames of handles are left out of its file. Make the clip longer, cover it again and trim it back to have them"));
    }
    out
}
