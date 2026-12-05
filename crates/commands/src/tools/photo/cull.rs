//! The photos that are asked for, by the search of the pool, in an order; of a set only its best one where sets are folded.
use super::*;
use pn_engine::files::natural_cmp;
use std::collections::HashMap;
use std::sync::Arc;

/// Orders of photos. The first is that of the album (of the pool: as they came).
pub const ORDERS: &[&str] = &["album", "taken", "name", "rating", "camera", "lens", "iso", "size"];

/// What albums say of a photo; the search asks it: `edited:yes`, `set:yes`, `album:paris`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Of {
    pub edited: bool,
    /// Photos of the largest set that it is in; 0 = in none.
    pub set: usize,
    /// Names of its albums.
    pub albums: String,
}
/// Something was done to the picture of a photo: by itself or with its set. How camera RAW begins, and that a set was evened, is nothing that a person did.
pub fn edited(p: &Project, c: &Clip) -> bool {
    !settings::touched(p, c).is_empty()
}
/// `Of` of every photo that is in an album.
fn facts(p: &Project) -> HashMap<Id, Of> {
    let all = || albums(p).flat_map(|s| of_album(p, s).into_iter().map(move |c| (s, c)));
    // (a photo is in a set once, in however many albums it is)
    let sets: std::collections::HashSet<(Id, Id)> = all().filter(|x| x.1.group != 0).map(|x| (x.1.group, x.1.media)).collect();
    let mut sizes: HashMap<Id, usize> = HashMap::new();
    sets.into_iter().for_each(|x| *sizes.entry(x.0).or_default() += 1);
    let mut out: HashMap<Id, Of> = HashMap::new();
    for (s, c) in all() {
        let o = out.entry(c.media).or_default();
        o.edited |= edited(p, &c);
        o.set = o.set.max(sizes.get(&c.group).copied().filter(|n| *n > 1).unwrap_or(0));
        if !o.albums.split('\n').any(|a| a == s.name) {
            if !o.albums.is_empty() {
                o.albums.push('\n')
            }
            o.albums.push_str(&s.name)
        }
    }
    out
}
/// What a search asks of albums; nothing is found out for one that does not.
pub struct Facts(HashMap<Id, Of>);
impl Facts {
    pub fn of<'a>(p: &Project, asked: impl IntoIterator<Item = &'a Query>) -> Facts {
        Facts(if asked.into_iter().any(Query::asks_albums) { facts(p) } else { HashMap::new() })
    }
    /// The answers about one item, to be filled up with the others.
    pub fn around(&self, m: Id) -> Around<'_> {
        self.0.get(&m).map_or_else(Around::default, |f| Around { edited: f.edited, set: f.set, albums: &f.albums, ..Default::default() })
    }
}
/// What is looked for, and how it is shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ask {
    /// The search of the pool.
    pub text: String,
    /// One of `ORDERS`; "" = the first.
    pub order: String,
    pub reverse: bool,
}
/// A photo that was found: where it lies in the album that was asked, and how many photos stand behind it.
#[derive(Clone)]
pub struct Found {
    pub media: Arc<MediaItem>,
    pub clip: Option<ClipRef>,
    pub behind: usize,
}
/// The photo of a set that stands for it: the one with most stars of those that were not rejected, else the first.
fn front(set: &[Found]) -> usize {
    let worth = |i: &usize| (set[*i].clip.as_ref().is_none_or(|c| c.enabled), set[*i].media.rating, std::cmp::Reverse(*i));
    (0..set.len()).max_by_key(worth).unwrap_or(0)
}
/// Photos of an album, or of the pool; and how many there are of them all.
pub fn photos(p: &Project, album: Option<&Sequence>, ask: &Ask) -> Result<(Vec<Found>, usize)> {
    ensure!(ask.order.is_empty() || ORDERS.contains(&ask.order.as_str()), "order: '{}' is none of {}", ask.order, ORDERS.join(", "));
    let q = Query::parse(&ask.text);
    let mut all: Vec<(Arc<MediaItem>, Option<ClipRef>)> = match album {
        Some(s) => of_album(p, s).into_iter().filter_map(|c| Some((p.media.get(&c.media)?.clone(), Some(c)))).collect(),
        None => p.media.values().filter(|m| m.info.is_still()).map(|m| (m.clone(), None)).collect(),
    };
    let of = all.len();
    if !q.is_empty() {
        let used = pn_model::use_counts(p);
        let bins = pn_engine::query::bin_paths(p);
        let facts = Facts::of(p, [&q]);
        all.retain(|(m, c)| {
            let flags = c.as_ref().map(|c| p.flags_seen(c));
            let f = facts.around(m.id);
            // in an album it is this photo that is meant, not what another album made of the file
            let edited = c.as_ref().filter(|_| q.asks_albums()).map_or(f.edited, |c| edited(p, c));
            let a = Around { used: used.get(&m.id).copied().unwrap_or(0) as usize, bin: bins.get(&m.bin).map_or("", String::as_str), offline: m.offline, flags: flags.as_deref(), edited, off: c.as_ref().is_some_and(|c| !c.enabled), ..f };
            q.matches(m, &a)
        });
    }
    let says = |m: &MediaItem, k: &str| m.info.meta.get(k).map(|v| v.to_lowercase()).unwrap_or_default();
    let number = |m: &MediaItem, k: &str| says(m, k).parse::<f64>().map_or(i64::MAX, |v| (v * 100.0) as i64);
    match ask.order.as_str() {
        "taken" => {
            all.sort_by(|a, b| natural_cmp(&a.0.name, &b.0.name));
            all.sort_by_cached_key(|x| (says(&x.0, "date").is_empty(), says(&x.0, "date")))
        }
        "name" => all.sort_by(|a, b| natural_cmp(&a.0.name, &b.0.name)),
        "rating" => all.sort_by_key(|x| -x.0.rating),
        "camera" => all.sort_by_cached_key(|x| x.0.info.camera().to_lowercase()),
        "lens" => all.sort_by_cached_key(|x| says(&x.0, "lens")),
        "iso" => all.sort_by_cached_key(|x| number(&x.0, "iso")),
        "size" => all.sort_by_key(|x| std::cmp::Reverse(x.0.info.video.first().map_or(0, |v| v.width as u64 * v.height as u64))),
        _ => {}
    }
    if ask.reverse {
        all.reverse()
    }
    Ok((all.into_iter().map(|(media, clip)| Found { media, clip, behind: 0 }).collect(), of))
}
/// Of every set that is folded only the photo that stands for it, where the first of its photos was found.
pub fn fold(all: Vec<Found>, folded: &dyn Fn(Id) -> bool) -> Vec<Found> {
    let mut out: Vec<Found> = vec![];
    let mut sets: HashMap<Id, (usize, Vec<Found>)> = HashMap::new();
    for f in all {
        match f.clip.as_ref().map(|c| c.group).filter(|g| *g != 0 && folded(*g)) {
            None => out.push(f),
            Some(g) => {
                let (_, set) = sets.entry(g).or_insert_with(|| {
                    out.push(f.clone());
                    (out.len() - 1, vec![])
                });
                set.push(f)
            }
        }
    }
    for (at, set) in sets.into_values() {
        let (i, n) = (front(&set), set.len());
        out[at] = Found { behind: n - 1, ..set[i].clone() }
    }
    out
}
