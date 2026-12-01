//! From lanes and roles to tracks.
use super::*;

/// Number at the end of a role: "dialogue.dialogue-2" is the second track.
pub(super) fn role_number(role: &str) -> Option<usize> {
    role.rsplit_once('-')?.1.parse::<usize>().ok().filter(|n| (1..=64).contains(n)).map(|n| n - 1)
}
/// Detached sound is linked with the picture it was detached from: the same source over the same time.
pub(super) fn relink(places: &mut [Place]) {
    let key = |c: &Clip| (c.media, c.sequence, c.start, c.dur, c.src_in);
    let pictures: HashMap<_, Id> =
        places.iter().filter(|p| p.half && p.kind == Kind::Picture).map(|p| (key(&p.clip), p.clip.link)).collect();
    for p in places.iter_mut().filter(|p| p.half && p.kind == Kind::Sound) {
        if let Some(l) = pictures.get(&key(&p.clip)) {
            p.clip.link = *l;
        }
    }
}
pub(super) fn tracks(mut places: Vec<Place>) -> Draft {
    relink(&mut places);
    let mut d = Draft::default();
    let lanes: BTreeSet<i64> = places.iter().filter(|p| p.kind == Kind::Picture).map(|p| p.lane).collect();
    let (low, high) = (lanes.first().copied().unwrap_or(0).min(0), lanes.last().copied().unwrap_or(0));
    // empty lanes are kept, as long as there are not absurdly many
    let dense: Vec<i64> = if high - low < 64 { (low..=high).collect() } else { lanes.into_iter().collect() };
    let mut video: BTreeMap<i64, TrackDraft> = dense.iter().map(|l| (*l, TrackDraft::new(TrackKind::Video, ""))).collect();
    let mut subs: BTreeMap<(i64, String), TrackDraft> = BTreeMap::new();
    let mut sound: Vec<Sound> = vec![];
    // the storyline first, then by distance from it
    places.sort_by_key(|p| p.lane.abs());
    for p in places {
        match p.kind {
            Kind::Picture => add(video.entry(p.lane).or_default(), p),
            Kind::Caption => {
                let name = p.role.split('?').next().unwrap_or("").to_string();
                let t = subs
                    .entry((p.lane, p.role.clone()))
                    .or_insert_with(|| TrackDraft::new(TrackKind::Subtitle, if name.eq_ignore_ascii_case("itt") { "" } else { &name }));
                add(t, p);
            }
            Kind::Sound => Sound::place(&mut sound, p),
        }
    }
    d.video = video.into_values().collect();
    d.audio = sound.into_iter().map(|s| s.track).collect();
    d.subs = subs.into_values().collect();
    d
}
/// A sound track that is being filled, with what is taken of it.
struct Sound {
    track: TrackDraft,
    taken: BTreeMap<Time, Time>,
}
impl Sound {
    fn new() -> Sound {
        Sound { track: TrackDraft::new(TrackKind::Audio, ""), taken: BTreeMap::new() }
    }
    fn free(&self, a: Time, b: Time) -> bool {
        self.taken.range(..b).next_back().is_none_or(|(_, end)| *end <= a)
    }
    /// The track the role or lane asks for, or the next one that has room.
    fn place(list: &mut Vec<Sound>, p: Place) {
        let wish = role_number(&p.role).unwrap_or(if p.lane < 0 { (-p.lane - 1) as usize } else { p.lane as usize }).min(255);
        let (a, b) = (p.clip.start, p.clip.end());
        let n = (wish..256).find(|n| list.get(*n).is_none_or(|s| s.free(a, b))).unwrap_or(255);
        while list.len() <= n {
            list.push(Sound::new());
        }
        let s = &mut list[n];
        if s.track.track.name.is_empty() && s.track.clips.is_empty() {
            s.track.track.name = match p.role.split('.').next().unwrap_or("").to_lowercase().as_str() {
                "music" => "Music".into(),
                "effects" => "Effects".into(),
                _ => String::new(),
            };
        }
        s.taken.insert(a, b);
        add(&mut s.track, p);
    }
}
pub(super) fn add(t: &mut TrackDraft, p: Place) {
    t.clips.push(p.clip);
    t.cuts.extend(p.cuts);
}
