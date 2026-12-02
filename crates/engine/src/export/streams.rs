//! The sound of a render as several streams: the mix, and every audio track, bus or role by itself.
use super::*;

/// A stream: its name, and the timeline that sounds like it.
#[derive(Default)]
pub(super) struct Stems(Vec<(StreamLabel, ProjectRef, SequenceRef)>);
impl Stems {
    pub fn of(p: &ProjectRef, seq: &SequenceRef, s: &ExportSettings) -> Stems {
        let mut v = vec![];
        let (says, _) = languages(&s.audio_languages);
        let of = |name: &str, own: &str| says.iter().find(|l| l.0.eq_ignore_ascii_case(name)).map_or(own.to_string(), |l| l.1.clone());
        if s.audio_tracks.main() {
            v.push((StreamLabel { name: String::new(), language: of("", "") }, p.clone(), seq.clone()));
        }
        for (name, own, what) in parts(seq, s.audio_tracks) {
            // everything of the mix but the others: the main fader and its effects belong to the mix. (Others are soloed away, not muted: a
            // track that ducks under them or has their sidechain does what it does in the mix.)
            let mut one = (**seq).clone();
            match &what {
                What::Bus(b) => alone::solo(&mut one, alone::Of::Bus(*b)),
                What::Tracks(t) => alone::solo_all(&mut one, t),
                What::Role(r) => {
                    one = pn_model::roles::only(p, seq, std::slice::from_ref(r));
                    (one.master, one.master_muted) = (ParamSet::default(), false);
                    one.master_fx.clear();
                }
            }
            let one = Arc::new(one);
            let mut proj = (**p).clone();
            proj.sequences.insert(one.id, one.clone());
            let language = of(&name, &own);
            v.push((StreamLabel { name, language }, Arc::new(proj), one));
        }
        Stems(v)
    }
    pub fn labels(&self) -> Vec<StreamLabel> {
        self.0.iter().map(|x| x.0.clone()).collect()
    }
    /// Their mixes. Loudness normalisation is for the mix; tracks stay as they are mixed.
    pub fn open(
        &self,
        mix: impl Fn(&ProjectRef, &SequenceRef, &ExportSettings) -> Result<Box<dyn MixSource>>,
        s: &ExportSettings,
    ) -> Result<Vec<Box<dyn MixSource>>> {
        let plain = ExportSettings { loudness_lufs: None, ..s.clone() };
        self.0.iter().map(|(l, p, q)| mix(p, q, if l.name.is_empty() { s } else { &plain })).collect()
    }
}
enum What {
    Tracks(Vec<Id>),
    Bus(Id),
    /// What its clips are for; `roles::OTHER`: for nothing that is said.
    Role(String),
}
/// The streams beside the mix: name, language of its own, what is in it. Names are given once.
fn parts(seq: &Sequence, how: Streams) -> Vec<(String, String, What)> {
    let solo = seq.audio.iter().any(|t| t.solo);
    let heard: Vec<(usize, &Track)> = seq.audio.iter().enumerate().map(|(k, t)| (k, &**t)).filter(|(_, t)| !t.muted && (!solo || t.solo) && !t.clips.is_empty()).collect();
    let mut v = match how {
        Streams::Main => vec![],
        Streams::Tracks | Streams::MainAndTracks => heard.iter().map(|(k, t)| (if t.name.is_empty() { format!("A{}", k + 1) } else { t.name.clone() }, t.language.clone(), What::Tracks(vec![t.id]))).collect(),
        Streams::Buses | Streams::MainAndBuses => {
            let solo = seq.buses.iter().any(|b| b.solo);
            let one = |b: &pn_model::mixing::BusRef| (if b.name.is_empty() { seq.bus_label(b.id) } else { b.name.clone() }, String::new(), What::Bus(b.id));
            seq.buses.iter().filter(|b| !b.muted && (!solo || b.solo)).map(one).collect()
        }
        Streams::Roles | Streams::MainAndRoles => {
            use pn_model::roles;
            let tracks = || heard.iter().map(|(_, t)| *t);
            let other = tracks().any(|t| t.clips.iter().any(|c| c.enabled && roles::of(t, c).is_empty()));
            let some = |r: &str| tracks().any(|t| t.clips.iter().any(|c| c.enabled && roles::same(roles::of(t, c), r)));
            let used = roles::used_on(tracks()).into_iter().map(|x| x.0).filter(|r| some(r));
            used.chain(other.then(|| roles::OTHER.to_string())).map(|r| (r.clone(), String::new(), What::Role(r))).collect()
        }
    };
    let mut taken = std::collections::HashSet::new();
    for x in &mut v {
        let name = x.0.clone();
        let mut k = 2;
        while !taken.insert(x.0.to_lowercase()) {
            x.0 = format!("{name} {k}");
            k += 1;
        }
    }
    v
}
/// What a text says about languages: (name of a stream, language), "" is the main one; and what of it is none.
fn languages(text: &str) -> (Vec<(String, String)>, Vec<String>) {
    let (mut v, mut bad) = (vec![], vec![]);
    for x in text.split(',').map(str::trim).filter(|x| !x.is_empty()) {
        let (name, l) = x.rsplit_once('=').map_or(("", x), |(n, l)| (n.trim(), l.trim()));
        // BCP 47, or the three letters of ISO 639-2
        let ok = !l.is_empty() && l.split('-').enumerate().all(|(i, p)| p.bytes().all(|b| b.is_ascii_alphanumeric()) && if i == 0 { (2..=3).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphabetic()) } else { (1..=8).contains(&p.len()) });
        if ok { v.push((name.to_string(), l.to_string())) } else { bad.push(x.to_string()) }
    }
    (v, bad)
}
/// What is wrong with the streams that are asked for.
pub fn problems(s: &ExportSettings, seq: &Sequence) -> Vec<String> {
    let mut out = vec![];
    let names: Vec<String> = parts(seq, s.audio_tracks).into_iter().map(|x| x.0).collect();
    if matches!(s.audio_tracks, Streams::Buses | Streams::MainAndBuses) && names.is_empty() {
        out.push("there is no bus that is heard; choose audio_tracks main, tracks or roles".into());
    }
    let (says, bad) = languages(&s.audio_languages);
    out.extend(bad.iter().map(|b| format!("audio_languages: '{b}' names no language; write zh, en-US or eng, and NAME=zh for a stream by its name")));
    for (name, _) in says.iter().filter(|x| !x.0.is_empty() && !names.iter().any(|n| n.eq_ignore_ascii_case(&x.0))) {
        let there = if names.is_empty() { "the main one alone".to_string() } else { names.join(", ") };
        out.push(format!("audio_languages: no stream is called '{name}'; there are {there}"));
    }
    out
}
/// The sounds of a file with these settings, one after another: their names (empty: the mix), and the timelines that sound like them.
pub fn sounds(p: &ProjectRef, seq: &SequenceRef, s: &ExportSettings) -> Vec<(String, ProjectRef, SequenceRef)> {
    Stems::of(p, seq, s).0.into_iter().map(|x| (x.0.name, x.1, x.2)).collect()
}
impl Exporter {
    /// A file for every stream: "name.wav" for the mix, "name - A1.wav" for the tracks.
    pub(super) fn stem_files(
        &self,
        p: &ProjectRef,
        seq: &SequenceRef,
        range: (i64, i64),
        s: &ExportSettings,
        path: &std::path::Path,
        ctl: &Ctl,
        rep: &Report,
        agreed: &Agreed,
    ) -> Result<(u64, PathBuf)> {
        let stems = Stems::of(p, seq, s);
        ensure!(!stems.0.is_empty(), "there is no audio track with sound to write");
        let n = range.1 - range.0;
        let (mut size, mut at) = (0, path.to_path_buf());
        let total = n * stems.0.len() as i64;
        for (k, (label, proj, one)) in stems.0.iter().enumerate() {
            let to = stem_path(path, &label.name);
            let set = ExportSettings { audio_tracks: Streams::Main, loudness_lufs: if label.name.is_empty() { s.loudness_lufs } else { None }, ..s.clone() };
            rep.base(n * k as i64, total);
            let (bytes, wrote) = self.audio(proj, one, range, &set, &to, ctl, rep, &agreed.part(&to, Kind::AudioOnly, range))?;
            if wrote != to {
                rep.warn(&[format!("{} could not be used; saved as {}", to.display(), wrote.display())]);
            }
            size += bytes;
            if k == 0 {
                at = wrote;
            }
        }
        rep.base(0, total);
        Ok((size, at))
    }
}
/// File of a stream.
pub fn stem_path(path: &std::path::Path, name: &str) -> PathBuf {
    if name.is_empty() {
        return path.into();
    }
    let s = path.to_string_lossy();
    let clean: String = name.chars().map(|c| if matches!(c, '/' | ':' | '\\' | '\0') || c.is_control() { '_' } else { c }).collect();
    path.with_file_name(format!("{} - {clean}.{}", file_stem(&s), file_ext(&s)))
}
