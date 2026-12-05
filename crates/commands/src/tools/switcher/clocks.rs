//! The recordings of a switcher on one clock. A switcher begins and ends all of its recordings together, and gives them one timecode: then that is their clock. Where it is not (the
//! inputs kept the timecode of their cameras, the clock begins again with every part, there is none), the parts of an input follow one another in the order of their numbers, and
//! what the recordings heard says where the inputs lie against each other; where they have no sound they began together. What was assumed is said.
use super::super::sync::{clock_times, code, heard, length};
use super::*;

pub(super) struct Laid {
    /// Where every file of every input begins.
    pub at: Vec<Vec<Time>>,
    /// timecode, sound or start.
    pub how: &'static str,
    /// The time of the day at the beginning, by the timecode of every input that has one.
    pub begins: Vec<Time>,
    pub said: Vec<String>,
}
/// How much the end of a part may run on over the beginning of the next one.
fn runs_on(len: Time) -> Time {
    Time::SECOND.min(len / 2)
}
pub(super) fn lay(app: &App, inputs: &[Input], items: &[Vec<Arc<MediaItem>>]) -> Laid {
    let codes: Vec<Option<_>> = items.iter().flatten().map(|m| code(m)).collect();
    let (day, _) = clock_times(&codes.iter().flatten().collect::<Vec<_>>());
    let mut day = day.into_iter();
    let mut codes = codes.iter().map(|c| c.as_ref().and_then(|_| day.next()));
    let codes: Vec<Vec<Option<Time>>> = items.iter().map(|v| v.iter().map(|_| codes.next().flatten()).collect()).collect();
    let len: Vec<Vec<Time>> = items.iter().map(|v| v.iter().map(|m| length(m)).collect()).collect();
    let frame = items.iter().flatten().filter_map(|m| m.info.video.first()).map(|v| v.rate.frame_dur()).max().unwrap_or(Time::SECOND / 25);
    // inputs whose own timecode puts their parts one after the other
    let ordered = |i: usize| {
        let mut v: Vec<(Time, Time)> = codes[i].iter().zip(&len[i]).filter_map(|(c, l)| Some(((*c)?, *l))).collect();
        v.sort();
        v.len() == len[i].len() && v.windows(2).all(|w| w[1].0 + runs_on(w[0].1) >= w[0].0 + w[0].1)
    };
    let rows: Vec<bool> = (0..items.len()).map(ordered).collect();
    let first = |i: usize| codes[i].iter().flatten().min().copied().filter(|_| rows[i]);
    // the input that the others are laid beside: of pictures the one with the most
    let total = |i: usize| len[i].iter().fold(Time::ZERO, |a, b| a + *b);
    let Some(r) = (0..items.len()).max_by_key(|i| (rows[*i], !inputs[*i].sound && !inputs[*i].program, total(*i), std::cmp::Reverse(*i))) else {
        return Laid { at: vec![], how: "start", begins: vec![], said: vec![] };
    };
    let agrees = |i: usize| first(i).zip(first(r)).is_some_and(|(a, b)| (a - b).abs() * 2 <= frame * 3);
    let begins = |at: &[Vec<Time>]| (0..items.len()).filter_map(|i| Some(codes[i][0]? - at[i][0])).collect::<Vec<Time>>();
    if (0..items.len()).all(agrees) {
        let zero = (0..items.len()).filter_map(first).min().unwrap_or_default();
        let at: Vec<Vec<Time>> = codes.iter().map(|v| v.iter().map(|c| c.unwrap_or(zero) - zero).collect()).collect();
        return Laid { begins: begins(&at), at, how: "timecode", said: vec![] };
    }
    // the parts of each, from the beginning of the first: by its timecode, as those of another input that has as many, else one behind the other. (Parts that are as long in every
    // input were begun together.)
    let like = (0..items.len()).find(|i| rows[*i] && items[*i].len() > 1);
    let bare: Vec<usize> = (0..items.len()).filter(|i| !rows[*i]).collect();
    let even = |k: usize| {
        let v: Vec<Time> = bare.iter().filter_map(|i| len[*i].get(k).copied()).collect();
        v.len() == bare.len() && v.iter().max().zip(v.iter().min()).is_some_and(|(a, b)| *a - *b < Time::SECOND / 2)
    };
    let together = bare.iter().map(|i| items[*i].len()).collect::<std::collections::HashSet<_>>().len() == 1 && bare.first().is_some_and(|i| (0..items[*i].len()).all(even));
    let mut part = |i: usize| -> Vec<Time> {
        if let Some(a) = first(i) {
            return codes[i].iter().map(|c| c.unwrap_or(a) - a).collect();
        }
        if let Some(l) = like.filter(|l| items[*l].len() == items[i].len()) {
            let a = first(l).unwrap_or_default();
            return codes[l].iter().map(|c| c.unwrap_or(a) - a).collect();
        }
        let longest = |k: usize| if together { bare.iter().filter_map(|i| len[*i].get(k).copied()).max().unwrap_or_default() } else { len[i][k] };
        let next = |t: &mut Time, k: usize| {
            let at = *t;
            *t += frames_up(longest(k), frame);
            Some(at)
        };
        (0..items[i].len()).scan(Time::ZERO, next).collect()
    };
    let parts: Vec<Vec<Time>> = (0..items.len()).map(&mut part).collect();
    // and each input beside the first one
    let (mut said, mut by_sound, mut apart, mut guessed) = (vec![], false, vec![], vec![]);
    let mut start: Vec<Time> = vec![];
    for i in 0..items.len() {
        let name = || inputs[i].name.clone();
        let d = first(i).zip(first(r)).map(|(a, b)| a - b);
        if i == r || agrees(i) {
            start.push(d.filter(|_| i != r).unwrap_or_default());
            continue;
        }
        let end = |j: usize, from: Time| from + parts[j].last().copied().unwrap_or_default() + len[j].last().copied().unwrap_or_default();
        // by what both heard: near where the timecode says, if they ran at once then, else as begun together
        let listen = |guess: Time, reach: Time| {
            let near = |q: usize, k: usize| (parts[r][q] + len[r][q]).min(guess + parts[i][k] + len[i][k]) - parts[r][q].max(guess + parts[i][k]);
            let (q, k) = (0..items[r].len()).flat_map(|q| (0..items[i].len()).map(move |k| (q, k))).max_by_key(|(q, k)| near(*q, *k))?;
            let x = heard(app, &items[r][q], &items[i][k], guess + parts[i][k] - parts[r][q], reach, None).filter(|x| x.alone)?;
            Some(parts[r][q] + x.at - parts[i][k])
        };
        let at_once = d.filter(|d| end(i, *d) > Time::ZERO && *d < end(r, Time::ZERO));
        let found = at_once.and_then(|d| listen(d, Time::SECOND * 5)).or_else(|| listen(Time::ZERO, Time::SECOND * 60));
        if let Some(t) = found {
            by_sound = true;
            if d.is_some_and(|d| (d - t).abs() > frame) {
                apart.push(name())
            }
            // (what is nearer than the sound is exact to lies where the timecode, or the beginning, says)
            let exact = [d, Some(Time::ZERO)].into_iter().flatten().find(|x| (*x - t).abs() * 2 < frame);
            start.push(exact.unwrap_or(t));
            continue;
        }
        match at_once {
            // it ran until the others ended: it was begun later, or earlier
            Some(d) if (end(i, d) - end(r, Time::ZERO)).abs() <= Time::SECOND => start.push(d),
            // as long as the others, but not at their time: its clock is another one
            Some(d) if (total(i) - total(r)).abs() > Time::SECOND / 5 => {
                guessed.push(name());
                start.push(d)
            }
            _ => {
                if d.is_some() {
                    apart.push(name())
                }
                start.push(Time::ZERO)
            }
        }
    }
    let (apart, guessed, other) = (apart.join(", "), guessed.join(", "), &inputs[r].name);
    if !apart.is_empty() && by_sound {
        said.push(format!("{} have another clock than {}: they lie by what they heard. multicam(op=set, angle, shift) moves one", apart, other));
    } else if !apart.is_empty() {
        said.push(format!("{} have another clock than {}: they lie as if all were begun together. multicam(op=set, angle, shift) moves one", apart, other));
    }
    if !guessed.is_empty() {
        said.push(format!("{} lie by their timecode, other than {} from beginning to end, and nothing says whether it is right. multicam(op=set, angle, shift) moves one", guessed, other));
    }
    if (0..items.len()).any(|i| items[i].len() > 1 && !rows[i]) {
        said.push("recordings in parts whose timecode does not tell their order follow one another in the order of their numbers".into())
    }
    let zero = start.iter().min().copied().unwrap_or_default();
    let at: Vec<Vec<Time>> = parts.iter().zip(&start).map(|(v, s)| v.iter().map(|t| *t + *s - zero).collect()).collect();
    Laid { begins: begins(&at), at, how: if by_sound { "sound" } else { "start" }, said }
}
/// Up to a whole frame where less than half of one is missing (sound is as long as it is, pictures come in frames).
fn frames_up(t: Time, frame: Time) -> Time {
    let n = Time((t.0 + frame.0 / 2) / frame.0 * frame.0);
    if (n - t).abs() < frame / 4 { n } else { t }
}
