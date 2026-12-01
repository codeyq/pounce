use super::*;
use pn_engine::query::{Around, Query};
use pn_model::edit as ed;
use pn_model::edit::SourceSpec;

pub(super) fn tool() -> D {
    D { name: "timeline_build", title: "Timeline from media", zh: "由素材建时间线", core: false, ro: false, destr: false, idem: false, ops: &["media", "handles"],
        desc: "Builds timelines in one step. op=media(media | bin | text, order, descending?, gap?, trim_ends?, handles?, transition?, transition_length?, name?, rate?, size?, activate=true) one clip after the other: media: ids in this order, bin: what a bin holds (a smart bin: what it shows), text: the search of the pool. Source marks are used. order: given (default for ids), name (2 before 10), timecode, date, duration, rating, bin (its manual order); descending=true turns it round. gap: empty time between clips. handles: marked ranges are made longer at both ends by this, as far as the media reach. trim_ends: whole sources lose this at both ends, as material for transitions. transition: id of a video transition at every cut (sound: a crossfade), transition_length (default 1 s). rate and size of the first video unless given. ; handles(timeline, handles, gap?, tracks?, name?) every clip of footage of a timeline once more on a new one, one after the other, longer at both ends by handles (frames of the timeline) as far as the media reach, with grade, effects and speed: for effects houses and colour. notes say what could not be as asked.",
        schema: || obj(json!({"media": strs("Media ids in order."), "bin": st("Bin id or name."), "text": st("Search of the pool."), "order": en(ORDERS, "Order of the clips."), "descending": boolean("Turned round."), "gap": dur_s("Empty time between clips."), "handles": dur_s("Longer at both ends by this."), "trim_ends": dur_s("Left out at both ends of whole sources."), "transition": st("Transition id, e.g. cross_dissolve."), "transition_length": dur_s("Default 1 s."), "name": st("Name."), "rate": st("Frame rate."), "size": nums("[width,height]"), "video": boolean("Pictures (default true)."), "audio": boolean("Sound (default true)."), "activate": boolean("Make it the active timeline (default true)."), "tracks": strs("handles: V1, V2..."), "timeline": tl_s()})), run }
}
pub(super) const ORDERS: &[&str] = &["given", "name", "timecode", "date", "duration", "rating", "bin"];
/// The order people expect of names: clip 2 before clip 10.
pub(crate) fn natural(name: &str) -> Vec<(String, u64)> {
    let (mut out, mut word, mut num) = (vec![], String::new(), String::new());
    for c in name.to_lowercase().chars() {
        if c.is_ascii_digit() {
            num.push(c);
            continue;
        }
        if !num.is_empty() {
            out.push((std::mem::take(&mut word), num.parse().unwrap_or(u64::MAX)));
            num.clear();
        }
        word.push(c);
    }
    out.push((word, num.parse().unwrap_or(0)));
    out
}
/// Media ids in an order; items without what it asks for (no timecode, no date) come last.
pub(crate) fn ordered(p: &Project, ids: &[Id], order: &str, descending: bool) -> Vec<Id> {
    let mut l: Vec<&Arc<MediaItem>> = ids.iter().filter_map(|i| p.media.get(i)).collect();
    let tc = |m: &MediaItem| match (m.info.start_tc, m.info.tc_rate.or(m.info.video.first().map(|v| v.rate))) {
        (Some(f), Some(r)) if r.num > 0 => Some(r.from_frame(f).0),
        _ => None,
    };
    let date = |m: &MediaItem| m.info.meta.get("date").cloned().filter(|d| !d.is_empty());
    let last = |x: bool| x as u8;
    macro_rules! by {
        ($key:expr) => {
            l.sort_by(|a, b| {
                let (x, y) = ($key(a), $key(b));
                // what is missing stays last, whichever way round
                last(x.is_none()).cmp(&last(y.is_none())).then(if descending { y.cmp(&x) } else { x.cmp(&y) }).then_with(|| natural(&a.name).cmp(&natural(&b.name))).then(a.id.cmp(&b.id))
            })
        };
    }
    match order {
        "name" => by!(|m: &MediaItem| Some(natural(&m.name))),
        "timecode" => by!(tc),
        "date" => by!(date),
        "duration" => by!(|m: &MediaItem| Some(m.info.duration)),
        "rating" => by!(|m: &MediaItem| Some(m.rating)),
        "bin" => by!(|m: &MediaItem| Some((m.place() * 1e6) as i64)),
        _ if descending => l.reverse(),
        _ => {}
    }
    l.iter().map(|m| m.id).collect()
}
fn chosen(p: &Project, a: &Args) -> Result<Vec<Id>> {
    if a.get("media").is_some() {
        let ids = a.ids("media", "media")?;
        for i in &ids {
            ensure!(p.media.contains_key(i), "no media:{i}");
        }
        return Ok(ids);
    }
    let bin = a.get("bin").map(|v| super::super::media::bin_of(p, v)).transpose()?;
    let smart = bin.and_then(|b| p.bins.iter().find(|x| x.id == b)).filter(|b| !b.query.is_empty()).map(|b| Query::parse(&b.query));
    let text = Query::parse(a.str("text").unwrap_or(""));
    ensure!(bin.is_some() || !text.is_empty(), "op=media needs media (ids), bin or text (a search of the pool)");
    let trash = if text.is_empty() && smart.is_none() { p.trashed_bins() } else { p.quiet_bins() };
    let names = pn_engine::query::bin_paths(p);
    let mut used: std::collections::HashMap<Id, usize> = Default::default();
    p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).for_each(|c| *used.entry(c.media).or_default() += 1);
    let mut v: Vec<&Arc<MediaItem>> = p
        .media
        .values()
        .filter(|m| {
            let around = Around { used: used.get(&m.id).copied().unwrap_or(0), bin: names.get(&m.bin).map_or("", String::as_str), offline: m.offline, ..Default::default() };
            !trash.contains(&m.bin) && text.matches(m, &around) && match &smart {
                Some(q) => q.matches(m, &around),
                None => bin.is_none_or(|b| m.bin == b),
            }
        })
        .collect();
    v.sort_by(|x, y| x.place().total_cmp(&y.place()).then(x.id.cmp(&y.id)));
    ensure!(!v.is_empty(), "no media match");
    Ok(v.iter().map(|m| m.id).collect())
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p0 = app.project();
    let activate = a.bool("activate").unwrap_or(true);
    let done = |app: &App| {
        if activate && a.bool("dry_run") != Some(true) {
            app.engine.playback.set_sequence(app.project().active_sequence)
        }
    };
    let told = |b: &ed::Built| json!({"timeline": format!("timeline:{}", b.seq), "clips": b.clips.iter().map(|c| cid(*c)).collect::<Vec<_>>(), "notes": b.notes});
    if a.op() == "handles" {
        let seq = app.seq(a)?;
        let h = a.dur("handles", seq.rate)?.context("handles is required: \"24f\"")?;
        let gap = a.dur("gap", seq.rate)?.unwrap_or_default();
        let tracks = a.tracks("tracks", &seq)?;
        ensure!(tracks.iter().all(|t| seq.video.iter().any(|v| v.id == *t)), "handles are made of the pictures: name video tracks");
        let (b, info) = app.mutate(a, "Timeline with handles", |p| {
            let b = ed::with_handles(p, seq.id, &tracks, h, gap, a.str("name").unwrap_or(""))?;
            if activate {
                p.active_sequence = b.seq
            }
            Ok(b)
        })?;
        done(app);
        return Ok(with(info, told(&b)).into());
    }
    let mut ids = chosen(&p0, a)?;
    let order = a.str("order").unwrap_or(if a.get("media").is_some() { "given" } else { "bin" });
    ids = ordered(&p0, &ids, order, a.bool("descending") == Some(true));
    let rate = a.str("rate").map(|r| FrameRate::parse(r).with_context(|| format!("bad frame rate '{r}'"))).transpose()?;
    let size = a.get("size").map(super::super::project::size_of).transpose()?;
    let r = rate.unwrap_or(ed::format_of(&p0, &ids).0);
    let len = |k: &str| -> Result<Time> { Ok(a.dur(k, r)?.unwrap_or_default()) };
    let transition = match a.str("transition") {
        Some(k) => Some(Transition { kind: k.into(), dur: a.dur("transition_length", r)?.unwrap_or(Time::SECOND), ..Default::default() }),
        None => None,
    };
    let build = ed::Build { name: a.str("name").unwrap_or("").into(), rate, size, gap: r.snap(len("gap")?), trim_ends: len("trim_ends")?, handles: len("handles")?, transition };
    let (wv, wa) = (a.bool("video").unwrap_or(true), a.bool("audio").unwrap_or(true));
    let items: Vec<SourceSpec> = ids
        .iter()
        .filter_map(|i| p0.media.get(i))
        .filter(|m| wv && m.info.has_video() || wa && m.info.has_audio())
        .map(|m| SourceSpec { media: m.id, src_in: m.mark_in, src_out: m.mark_out, want_video: wv, want_audio: wa, ..Default::default() })
        .collect();
    let left = ids.len() - items.len();
    let (b, info) = app.mutate(a, "Timeline from media", |p| {
        let b = ed::build_sequence(p, &items, &build)?;
        if activate {
            p.active_sequence = b.seq
        }
        Ok(b)
    })?;
    done(app);
    let mut o = with(info, told(&b));
    o["order"] = json!(order);
    o["media"] = json!(items.iter().map(|s| mid(s.media)).collect::<Vec<_>>());
    if left > 0 {
        o["left_out"] = json!(format!("{left} items have no {}", if wv { "sound" } else { "picture" }))
    }
    Ok(o.into())
}
