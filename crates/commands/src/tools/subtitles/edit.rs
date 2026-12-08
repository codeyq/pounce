//! Editing captions: text, times, parts, style, files.
use super::*;

pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    match a.op() {
        "set" => set(app, a, &seq),
        "split" => split(app, a, &seq),
        "merge" => merge(app, a, &seq),
        "shift" => shift(app, a, &seq),
        "snap" => snap(app, a, &seq),
        "clip_style" => clip_style(app, a, &seq),
        "style" => style(app, a, &seq),
        _ => language(app, a, &seq),
    }
}
pub(super) fn find(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let q = a.need("query")?;
    let mut v = vec![];
    for t in tracks(a, &seq)? {
        v.extend(
            t.clips
                .iter()
                .filter(|c| {
                    !search::Index::new(pn_speech::text::tokens(&breaks::unbroken(text_of(c))).iter().map(|s| s.as_str()))
                        .find(q, false)
                        .is_empty()
                })
                .map(|c| c.id),
        )
    }
    Ok(json!({"query": q, "count": v.len(), "subtitles": named(&seq, &v)}).into())
}
fn set(app: &App, a: &Args, seq: &SequenceRef) -> Result<Out> {
    ensure!(a.get("clips").is_some() || a.get("clip").is_some(), "clips: which subtitles");
    let v = captions_of(app, a, seq)?;
    let text = a.str("text").map(String::from);
    let (start, end) = (a.time("start", app, seq)?, a.time("end", app, seq)?);
    ensure!(text.is_some() || start.is_some() || end.is_some(), "give text, start or end");
    ensure!(v.len() == 1 || start.is_none() && end.is_none(), "start and end belong to one subtitle; shift moves several");
    let near = |t: Time| seq.rate.from_frame(seq.rate.to_frame_round(t)).max(Time::ZERO);
    let (_, info) = app.mutate(a, "Subtitles", |p| {
        for (t, c) in &v {
            let k = p.clip_mut(seq.id, *c)?;
            if let Some(x) = &text {
                set_text(k, x)
            }
            let (x, y) = (start.map_or(k.start, near), end.map_or(k.end(), near));
            ensure!(y > x, "the end must be behind the start");
            // word times and keyframes stay where they are said
            k.key_origin += x - k.start;
            (k.start, k.dur) = (x, y - x);
            settle(p.track_mut(seq.id, *t)?, seq)?
        }
        Ok(())
    })?;
    Ok(with(
        info,
        json!({"subtitles": named(&app.project().seq(seq.id).cloned().unwrap_or(seq.clone()), &v.iter().map(|x| x.1).collect::<Vec<_>>())}),
    )
    .into())
}
/// Where a text is best divided near a share of it, or at a character: byte offset.
fn divide(text: &str, at: usize) -> Result<(String, String)> {
    let i = text.char_indices().nth(at).map_or(text.len(), |x| x.0);
    let (a, b) = (text[..i].trim().to_string(), text[i..].trim().to_string());
    ensure!(!a.is_empty() && !b.is_empty(), "there is nothing on one side of that place");
    Ok((a, b))
}
fn split(app: &App, a: &Args, seq: &SequenceRef) -> Result<Out> {
    let v = captions_of(app, a, seq)?;
    let [(tid, id)] = v[..] else { bail!("one subtitle at a time") };
    let c = seq.clip(id).context("clip")?.clone();
    let text = text_of(&c).to_string();
    let chars: Vec<char> = text.chars().collect();
    let given = a.time("at", app, seq)?;
    let index = match a.i64("index") {
        Some(i) => Some(usize::try_from(i).ok().filter(|i| (1..chars.len()).contains(i)).with_context(|| format!("index: {i} leaves nothing on one side, the text has {} characters: 1 to {}", chars.len(), chars.len().saturating_sub(1)))?),
        None => None,
    };
    // the place in the text: given, or in front of the word that is said at the time, or the same share of it
    let spans = pn_model::transcript::caption_spans(&text, &c.words);
    let share = |t: Time| ((t - c.start).secs() / c.dur.secs()).clamp(0.0, 1.0);
    let t = match given {
        Some(t) => t,
        None if index.is_some() => Time::ZERO,
        None => {
            let t = app.playhead(seq);
            if t > c.start && t < c.end() { t } else { c.start + c.dur / 2 }
        }
    };
    let cut = match index {
        Some(i) => i,
        None => {
            ensure!(
                t > c.start && t < c.end(),
                "at: {} is outside of the subtitle ({} to {})",
                tc(seq, t),
                tc(seq, c.start),
                tc(seq, c.end())
            );
            match c.words.iter().position(|w| w.t >= c.local_time(t)).filter(|i| *i > 0) {
                Some(w) => text[..spans[w].start].chars().count(),
                None => {
                    // the best place to break near the share
                    let want = share(t) * chars.len() as f64;
                    let cost = |i: usize| {
                        let (x, y): (String, String) = (chars[..i].iter().collect(), chars[i..].iter().collect());
                        let (x, y) = (x.trim_end(), y.trim_start());
                        if x.is_empty() || y.is_empty() {
                            return f64::INFINITY;
                        }
                        let word = x.chars().last().zip(y.chars().next()).is_some_and(|(p, q)| {
                            p.is_alphanumeric() && q.is_alphanumeric() && !chars[i - 1].is_whitespace() && !chars[i].is_whitespace()
                        });
                        let wide = pn_speech::text::solid(chars[i - 1]) || pn_speech::text::solid(chars[i]);
                        if word && !wide {
                            return f64::INFINITY;
                        }
                        let last = x.rsplit(char::is_whitespace).next().unwrap_or("");
                        let next = y.split(char::is_whitespace).next().unwrap_or("");
                        let line = chars[i - 1] == '\n' || chars[i] == '\n';
                        (i as f64 - want).abs() + if line { -4.0 } else { breaks::break_cost(last, next) as f64 }
                    };
                    (1..chars.len())
                        .min_by(|x, y| cost(*x).total_cmp(&cost(*y)))
                        .filter(|i| cost(*i).is_finite())
                        .context("the text is one word")?
                }
            }
        }
    };
    let (one, two) = divide(&text, cut)?;
    // the moment: given, when the word is said, or by the length of the text
    let at = match given {
        Some(t) => t,
        None => {
            let byte = text.char_indices().nth(cut).map_or(text.len(), |x| x.0);
            match spans.iter().position(|s| s.start >= byte).filter(|i| *i > 0) {
                Some(i) => c.start + (c.words[i].t - c.key_origin),
                None => {
                    c.start
                        + Time(mul_div(c.dur.0, pn_speech::text::key(&one).len() as i64, pn_speech::text::key(&text).len().max(1) as i64))
                }
            }
        }
    };
    let fd = seq.rate.frame_dur();
    ensure!(c.dur >= fd * 2, "a subtitle of one frame cannot be divided");
    let at = seq.rate.from_frame(seq.rate.to_frame_round(at)).clamp(c.start + fd, c.end() - fd);
    let local = c.local_time(at);
    let r = rules_for(a, seq.track(tid).context("track")?)?(&text);
    let fit = |t: String| r.fit(&breaks::unbroken(&t), None).unwrap_or(t);
    let (new, info) = app.mutate(a, "Split subtitle", |p| {
        let new = p.new_id();
        let t = p.track_mut(seq.id, tid)?;
        let i = t.index_of(id).context("clip")?;
        let mut right = Clip { id: new, link: 0, start: at, dur: c.end() - at, key_origin: local, head: None, ..(*t.clips[i]).clone() };
        right.words.retain(|w| w.t + w.dur / 2 >= local);
        set_text(&mut right, &fit(two.clone()));
        let left = Arc::make_mut(&mut t.clips[i]);
        left.dur = at - left.start;
        left.words.retain(|w| w.t + w.dur / 2 < local);
        left.tail = None;
        set_text(left, &fit(one.clone()));
        t.clips.insert(i + 1, Arc::new(right));
        // effects of the copy are its own
        Ok(new)
    })?;
    let s = app.project().seq(seq.id).cloned().unwrap_or(seq.clone());
    Ok(with(info, json!({"subtitles": named(&s, &[id, new])})).into())
}
fn merge(app: &App, a: &Args, seq: &SequenceRef) -> Result<Out> {
    let v = captions_of(app, a, seq)?;
    ensure!(a.get("clips").is_some() && v.len() > 1, "clips: two or more subtitles of one track");
    ensure!(v.iter().all(|x| x.0 == v[0].0), "clips: they are on different tracks");
    let t = seq.track(v[0].0).context("track")?.clone();
    let mut at: Vec<usize> = v.iter().filter_map(|x| t.index_of(x.1)).collect();
    at.sort_unstable();
    ensure!(at.windows(2).all(|w| w[1] == w[0] + 1), "clips: there are others between them");
    let parts: Vec<ClipRef> = at.iter().map(|i| t.clips[*i].clone()).collect();
    let (first, last) = (parts[0].clone(), parts[parts.len() - 1].clone());
    let text = breaks::unbroken(&parts.iter().map(|c| text_of(c)).collect::<Vec<_>>().join("\n"));
    let r = rules_for(a, &t)?(&text);
    let fitted = r.fit(&text, None);
    let fits = fitted.is_some();
    // too long for the rules: one line per part
    let text = fitted.unwrap_or_else(|| parts.iter().map(|c| breaks::unbroken(text_of(c))).collect::<Vec<_>>().join("\n"));
    let words: Vec<CaptionWord> = parts
        .iter()
        .flat_map(|c| c.words.iter().map(|w| CaptionWord { t: w.t - c.key_origin + c.start - first.start + first.key_origin, ..w.clone() }))
        .collect();
    let (_, info) = app.mutate(a, "Merge subtitles", |p| {
        let t = p.track_mut(seq.id, v[0].0)?;
        t.clips.retain(|c| c.id == first.id || !parts.iter().any(|x| x.id == c.id));
        let i = t.index_of(first.id).context("clip")?;
        let k = Arc::make_mut(&mut t.clips[i]);
        k.dur = last.end() - k.start;
        k.words = words;
        k.tail = last.tail.clone();
        set_text(k, &text);
        // characters of the others keep their looks too
        let runs = merged_runs(&parts, &text);
        if !runs.is_empty() {
            k.runs = runs
        }
        Ok(())
    })?;
    let s = app.project().seq(seq.id).cloned().unwrap_or(seq.clone());
    let mut o = with(info, json!({"subtitles": named(&s, &[first.id])}));
    if !fits {
        o["warnings"] = json!([format!("the text is longer than {} lines of {} characters", r.max_lines, r.max_chars)])
    }
    Ok(o.into())
}
/// Looks of the characters of several texts in the text that was made of them (which only differs in its breaks).
fn merged_runs(parts: &[ClipRef], text: &str) -> Vec<TextRun> {
    let solid = |t: &str| t.chars().enumerate().filter(|c| !c.1.is_whitespace()).map(|c| c.0 as u32).collect::<Vec<u32>>();
    let to = solid(text);
    let all: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    let (mut out, mut done, mut seen) = (vec![], 0usize, vec![]);
    for c in parts {
        let from = solid(text_of(c));
        seen.extend(text_of(c).chars().filter(|c| !c.is_whitespace()));
        for r in &c.runs {
            let inside: Vec<u32> =
                from.iter().enumerate().filter(|(_, i)| (r.from..r.to).contains(i)).filter_map(|(n, _)| to.get(done + n).copied()).collect();
            if let (Some(a), Some(b)) = (inside.first(), inside.last()) {
                out.push(TextRun { from: *a, to: b + 1, ..r.clone() })
            }
        }
        done += from.len();
    }
    // a text that was changed beyond its breaks keeps what the first part had
    if seen == all { pn_model::rich::normal(&out, text.chars().count() as u32) } else { vec![] }
}
fn shift(app: &App, a: &Args, seq: &SequenceRef) -> Result<Out> {
    needs_names(a, seq)?;
    let mut v = captions_of(app, a, seq)?;
    let by = a.dur("by", seq.rate)?.context("missing 'by' (seconds or frames, negative is earlier)")?;
    let by = if by.0 < 0 { -seq.rate.from_frame(seq.rate.to_frame_round(-by)) } else { seq.rate.from_frame(seq.rate.to_frame_round(by)) };
    ensure!(by.0 != 0, "by: that is less than half a frame");
    if a.bool("ripple") == Some(true) {
        let on: Vec<Id> = v.iter().map(|x| x.0).collect();
        for t in seq.subs.iter().filter(|t| on.contains(&t.id)) {
            let from = t.clips.iter().position(|c| v.iter().any(|x| x.1 == c.id)).unwrap_or(0);
            v.extend(t.clips[from..].iter().map(|c| (t.id, c.id)))
        }
    }
    // the other language comes along
    let others: Vec<(Id, Id)> = v.iter().filter_map(|x| seq.clip(x.1).map(|c| (x.0, c))).flat_map(|(t, c)| twins(&seq, t, c)).collect();
    v.extend(others);
    v.sort_unstable();
    v.dedup();
    let (_, info) = app.mutate(a, "Shift subtitles", |p| {
        for (_, c) in &v {
            p.clip_mut(seq.id, *c)?.start += by
        }
        let mut ts: Vec<Id> = v.iter().map(|x| x.0).collect();
        ts.dedup();
        ts.into_iter().try_for_each(|t| settle(p.track_mut(seq.id, t)?, seq))
    })?;
    Ok(with(info, json!({"count": v.len()})).into())
}
fn snap(app: &App, a: &Args, seq: &SequenceRef) -> Result<Out> {
    needs_names(a, seq)?;
    ensure!(matches!(a.str("to"), None | Some("edits" | "speech")), "to: edits or speech, not '{}'", a.str("to").unwrap_or(""));
    let v = captions_of(app, a, seq)?;
    let within = a.f64("within").unwrap_or(0.3);
    ensure!((0.0..=10.0).contains(&within), "within: 0 to 10 seconds");
    let within = Time::from_secs(within);
    let to_speech = a.str("to").unwrap_or("edits") == "speech";
    let fd = seq.rate.frame_dur();
    let edges = cuts(seq);
    let p = app.project();
    let w = if to_speech { timeline::said(&p, seq, true) } else { vec![] };
    ensure!(!to_speech || !w.is_empty(), "nobody says anything in '{}': its audible clips have no transcript", seq.name);
    let near = |t: Time| edges.iter().copied().filter(|c| (*c - t).abs() <= within).min_by_key(|c| (*c - t).abs());
    let mut next: Vec<(Id, Id, Time, Time)> = vec![];
    for (t, id) in &v {
        let c = seq.clip(*id).context("clip")?;
        let (a, b) = if to_speech {
            let (i, j) =
                (w.partition_point(|x| x.end <= c.start - Time::SECOND * 2), w.partition_point(|x| x.start < c.end() + Time::SECOND * 2));
            let hit = search::Index::of(&w[i..j.max(i)]).closest(&breaks::unbroken(text_of(c))).filter(|h| h.score >= 0.55);
            match hit {
                Some(h) => {
                    let x = &w[i..j][h.words];
                    (
                        seq.rate.from_frame(seq.rate.to_frame(x[0].start)),
                        seq.rate.from_frame(seq.rate.to_frame(x[x.len() - 1].end - Time(1)) + 1),
                    )
                }
                None => continue,
            }
        } else {
            (near(c.start).unwrap_or(c.start), near(c.end()).unwrap_or(c.end()))
        };
        if b > a && (a, b) != (c.start, c.end()) {
            next.push((*t, *id, a, b.max(a + fd)))
        }
    }
    // neighbours make room for each other: a start wins over the end before it
    let (_, info) = app.mutate(a, "Snap subtitles", |p| {
        for (_, id, x, y) in &next {
            let k = p.clip_mut(seq.id, *id)?;
            k.key_origin += *x - k.start;
            (k.start, k.dur) = (*x, *y - *x)
        }
        let mut ts: Vec<Id> = next.iter().map(|x| x.0).collect();
        ts.dedup();
        for t in ts {
            let t = p.track_mut(seq.id, t)?;
            t.clips.sort_by_key(|c| c.start);
            for i in 1..t.clips.len() {
                let s = t.clips[i].start;
                if t.clips[i - 1].end() > s && s > t.clips[i - 1].start {
                    let k = Arc::make_mut(&mut t.clips[i - 1]);
                    k.dur = s - k.start
                }
            }
            settle(t, seq)?
        }
        Ok(())
    })?;
    Ok(with(info, json!({"count": next.len(), "of": v.len()})).into())
}
fn clip_style(app: &App, a: &Args, seq: &SequenceRef) -> Result<Out> {
    let v = captions_of(app, a, seq)?;
    ensure!(a.get("clips").is_some() || a.get("clip").is_some(), "clips: which subtitles (style is for the whole track)");
    let region = region(a, seq)?;
    let values = a.get("values").filter(|v| v.as_object().is_none_or(|v| !v.is_empty())).cloned();
    let reset = a.bool("reset") == Some(true);
    ensure!(values.is_some() || region.is_some() || reset, "give values, region, or reset=true");
    let (_, info) = app.mutate(a, "Subtitle style", |p| {
        for (_, c) in &v {
            let k = p.clip_mut(seq.id, *c)?;
            if reset {
                let text = text_of(k).to_string();
                k.gen_params = ParamSet::default();
                k.gen_params.set_text("text", &text)
            }
            for x in region.iter().chain(&values) {
                ensure!(x.get("text").is_none(), "values: the text is set with op=set");
                put_all(&mut k.gen_params, x)?
            }
        }
        Ok(())
    })?;
    Ok(with(info, json!({"count": v.len()})).into())
}
/// Place of a named region inside of the safe area, as values.
fn region(a: &Args, seq: &Sequence) -> Result<Option<Value>> {
    let Some(r) = a.str("region") else { return Ok(None) };
    ensure!(REGIONS.contains(&r), "region: one of {}", REGIONS.join(", "));
    let s = pn_render::titles::title_safe(seq.width.max(1) as f32 / seq.height.max(1) as f32);
    let (v, h) = r.split_once('_').unwrap_or((r, "center"));
    let x = match h {
        "left" => s[0] + 0.01,
        "right" => s[2] - 0.01,
        _ => 0.5,
    };
    let (y, valign) = match v {
        "top" => (s[1] + 0.02, "top"),
        "middle" => ((s[1] + s[3]) * 0.5, "middle"),
        _ => (s[3] - 0.02, "bottom"),
    };
    Ok(Some(json!({"position": [x, y], "align": if h == "center" { "center" } else { h }, "valign": valign})))
}
fn style(app: &App, a: &Args, seq: &SequenceRef) -> Result<Out> {
    let v = styled_tracks(a, seq)?;
    let own = match a.str("preset") {
        Some(n) => crate::tools::library::own_of("caption", n)?,
        None => None,
    };
    let look: Option<Value> = match a.str("preset").filter(|_| own.is_none()) {
        Some(n) => Some(serde_json::from_str(LOOKS.iter().find(|l| l.0 == n).with_context(|| format!("preset: there is no '{n}'; there are {}, and own:<n> of library", LOOKS.map(|l| l.0).join(", ")))?.1)?),
        None => None,
    };
    let region = region(a, seq)?;
    let values = a.get("values").filter(|v| v.as_object().is_none_or(|v| !v.is_empty())).cloned();
    ensure!(look.is_some() || own.is_some() || values.is_some() || region.is_some(), "give values, preset or region");
    let (_, info) = app.mutate(a, "Subtitles", |p| {
        for t in &v {
            let s = &mut p.track_mut(seq.id, t.id)?.style;
            own.iter().try_for_each(|o| super::wear(s, &o.values))?;
            look.iter().chain(&region).chain(&values).try_for_each(|x| put_all(s, x))?
        }
        // two languages stay on each other, unless somebody says where they are
        if region.is_none() && values.as_ref().is_none_or(|v| v.get("position").is_none()) {
            super::make::restack(p, seq.id, &v.iter().map(|t| t.id).collect::<Vec<_>>())?
        }
        Ok(())
    })?;
    Ok(info.into())
}
fn language(app: &App, a: &Args, seq: &SequenceRef) -> Result<Out> {
    let v = named_tracks(a, seq)?;
    let l = a.need("language")?;
    let l = if l.is_empty() {
        String::new()
    } else {
        pn_speech::Language::find(l).with_context(|| format!("language: '{l}' is not known"))?.id
    };
    let (_, info) = app.mutate(a, "Subtitle language", |p| {
        v.iter().try_for_each(|t| {
            p.track_mut(seq.id, t.id)?.language = l.clone();
            Ok(())
        })
    })?;
    Ok(info.into())
}

// ------------------------------------------------------------------ files
pub(super) fn import(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let path = abs_path(a.need("path")?);
    let bytes = pn_base::bounded::read(&path, pn_base::bounded::DOCUMENT).with_context(|| path.display().to_string())?;
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let format = ix::Format::detect(&ext, &bytes).filter(|f| f.info().class == ix::Class::Subtitles).unwrap_or(ix::Format::Srt);
    let o = ix::ImportOptions { encoding: a.str("encoding").map(super::super::interchange::encoding).transpose()?, ..Default::default() };
    let (list, notes) = ix::subtitle::parse(&bytes, format, &o)?;
    let read = if super::super::interchange::plain(format) { Some(super::super::interchange::read_as(&ix::read_as(&bytes, o.encoding)?)) } else { None };
    let off = Time::from_secs(a.f64("offset").unwrap_or(0.0));
    let track = a.track("track", &seq)?;
    if !list.left.is_empty() {
        let (n, some) = (list.left.len(), list.left.iter().take(20).cloned().collect::<Vec<_>>().join("; "));
        crate::value::warn(format!("{n} of {} cues are not taken: {some}{}", n + list.cues.len(), if n > 20 { "; …" } else { "" }));
    }
    // one that is far behind everything makes the timeline that long
    let hour = Time::from_secs(3600.0);
    let near = list.cues.iter().map(|c| c.end + off).filter(|e| *e <= seq.duration() + hour).max().unwrap_or_default();
    let end = seq.duration().max(near);
    let far: Vec<String> = list.cues.iter().filter(|c| c.start + off > end + hour).map(|c| format!("'{}' at {}", c.text.chars().take(40).collect::<String>(), (c.start + off).clock())).collect();
    if !far.is_empty() {
        let what = if far.len() == 1 { "one cue is" } else { "some cues are" };
        crate::value::warn(format!("{what} more than an hour behind the rest, which makes the timeline that long: {}", far.iter().take(8).cloned().collect::<Vec<_>>().join(", ")));
    }
    let (ids, info) = app.mutate(a, "Subtitles", |p| {
        let mut ids = vec![];
        for c in &list.cues {
            let (x, y) = ((c.start + off).max(Time::ZERO), c.end + off);
            if y.0 > 0 {
                let id = ed::add_subtitle(p, seq.id, track, x, (y - x).max(seq.rate.frame_dur()), &c.text)?;
                // italic and the like
                let k = p.clip_mut(seq.id, id)?;
                k.gen_params.merge(&c.style);
                k.gen_params.set_text("text", &c.text);
                ids.push(id)
            }
        }
        ensure!(!ids.is_empty(), "no caption lies inside the timeline");
        Ok(ids)
    })?;
    let mut o = with(info, json!({"count": ids.len(), "clips": ids.into_iter().take(50).map(cid).collect::<Vec<_>>()}));
    if let Some(r) = read {
        o["encoding"] = r
    }
    if !notes.is_empty() {
        o["warnings"] = json!(notes.iter().map(|n| n.to_string()).collect::<Vec<_>>())
    }
    Ok(o.into())
}
/// Words of captions that are in no dictionary of their language. Languages without one are told, not passed over.
pub(super) fn spell(app: &App, a: &Args) -> Result<Out> {
    use pn_speech::spell;
    let seq = app.seq(a)?;
    let chosen: Vec<(Id, Id)> = if a.get("clips").is_some() || a.get("clip").is_some() { captions_of(app, a, &seq)? } else { vec![] };
    // (and words that are right in this project)
    let known: Vec<String> = a.strings("known").into_iter().chain(app.project().writing.words.iter().cloned()).collect();
    let given = match a.str("language") {
        Some(l) => Some(pn_speech::Language::find(l).with_context(|| format!("language: '{}' is not known", l.chars().take(40).collect::<String>()))?.id),
        None => None,
    };
    let ts = if chosen.is_empty() { tracks(a, &seq)? } else { seq.subs.iter().filter(|t| chosen.iter().any(|c| c.0 == t.id)).cloned().collect() };
    const MOST: usize = 500;
    let (mut found, mut count, mut read, mut left) = (vec![], 0, 0, vec![]);
    for t in &ts {
        let language = given.clone().unwrap_or_else(|| { let l = language_of(t); if l.is_empty() { "en".into() } else { l } });
        let Some(dict) = spell::dictionary(&language) else {
            left.push(json!({"track": seq.track_label(t.id), "language": language, "why": if pn_speech::language::wide(&language) { "there is no dictionary for languages without spaces between words" } else { "there is no dictionary of this language on this Mac" }}));
            continue;
        };
        for c in t.clips.iter().filter(|c| chosen.is_empty() || chosen.iter().any(|x| x.1 == c.id)) {
            read += 1;
            for m in spell::check(text_of(c), &dict, &known) {
                count += 1;
                if found.len() < MOST {
                    found.push(json!({"clip": cid(c.id), "at": time_json(&seq, c.start), "word": m.word, "chars": [m.from, m.to], "guesses": m.guesses, "text": text_of(c)}))
                }
            }
        }
    }
    ensure!(read > 0 || left.is_empty(), "{}", left.iter().map(|l| format!("{} ({}): {}", l["track"].as_str().unwrap_or(""), l["language"].as_str().unwrap_or(""), l["why"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("; "));
    let mut o = json!({"count": count, "subtitles": read, "found": found});
    if !left.is_empty() {
        o["not_checked"] = json!(left)
    }
    if count > MOST {
        o["more"] = json!(format!("{} more", count - MOST))
    }
    Ok(o.into())
}
/// Who says a caption: whoever speaks the longest while it is shown. The format says it in its own way; one that cannot has the name in the text, as
/// captions from speech may have it already.
fn speaks(p: &Project, said: &[Said], c: &mut ix::subtitle::Cue, format: ix::Format) {
    let mut by: Vec<(String, i64)> = vec![];
    for w in said.iter().filter(|w| w.start < c.end && w.end > c.start) {
        let Some(name) = p.media.get(&w.media).and_then(|m| m.transcript(w.stream)).map(|t| t.speaker_name(w.speaker)).filter(|n| !n.is_empty()) else { continue };
        let d = (w.end.min(c.end) - w.start.max(c.start)).0;
        match by.iter_mut().find(|b| b.0 == name) {
            Some(b) => b.1 += d,
            None => by.push((name, d)),
        }
    }
    let Some((name, _)) = by.into_iter().rev().max_by_key(|b| b.1) else { return };
    let before = format!("{name}: ");
    let own = matches!(format, ix::Format::Vtt | ix::Format::Ass | ix::Format::Text);
    let text = c.text.strip_prefix(&before).unwrap_or(&c.text).to_string();
    if own {
        (c.speaker, c.text) = (name, text)
    } else {
        c.text = before + &text
    }
}
pub(super) fn export(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let path = abs_path(a.need("path")?);
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let found = if ext == "txt" { Some(ix::Format::Text) } else { ix::Format::detect(&ext, b"") };
    let format = found
        .filter(|f| f.info().class == ix::Class::Subtitles)
        .with_context(|| format!("path: '.{ext}' is not a subtitle format (srt, vtt, ttml, itt, imsc, ebutt, ebuttd, ass, sbv, lrc, scc, stl, txt)"))?;
    let mut ts = a.tracks("tracks", &seq)?;
    ts.extend(a.track("track", &seq)?);
    if ts.is_empty() {
        ts = seq.subs.iter().map(|t| t.id).collect()
    }
    let lists: Vec<(TrackRef, ix::subtitle::CueList)> = ts
        .iter()
        .map(|id| {
            seq.subs
                .iter()
                .find(|t| t.id == *id)
                .map(|t| (t.clone(), ix::subtitle::from_track(&seq, t)))
                .with_context(|| "tracks: that is not a subtitle track".to_string())
        })
        .collect::<Result<_>>()?;
    ensure!(!lists.is_empty(), "there is no subtitle track");
    let mut lists = lists;
    if a.str("speakers") == Some("name") {
        let said = timeline::said(&app.project(), &seq, true);
        ensure!(said.iter().any(|w| w.speaker != 0), "speakers: the transcripts of '{}' do not say who speaks; transcribe(op=speakers) tells the voices apart", seq.name);
        lists.iter_mut().for_each(|(_, l)| l.cues.iter_mut().for_each(|c| speaks(&app.project(), &said, c, format)))
    }
    let lists = lists;
    if let Some((t, _)) = lists.iter().enumerate().find(|(i, x)| lists[..*i].iter().any(|y| y.0.id == x.0.id)).map(|x| x.1) {
        bail!("tracks: {} stands there twice", seq.track_label(t.id))
    }
    ensure!(a.bool("merged") != Some(true) || lists.len() > 1, "merged: there is one subtitle track, nothing goes into it with another language");
    let o = |t: &Track| ix::ExportOptions {
        language: if t.language.is_empty() { language_of(t) } else { t.language.clone() },
        ..Default::default()
    };
    let mut files = vec![];
    if a.bool("merged") == Some(true) && lists.len() > 1 {
        // lines of the others below those of the first, where they are shown at the same time
        let (t, mut all) = (lists[0].0.clone(), lists[0].1.clone());
        for (_, l) in &lists[1..] {
            for c in &l.cues {
                let over = |x: &ix::subtitle::Cue| (x.end.min(c.end) - x.start.max(c.start)).0;
                match all.cues.iter_mut().max_by_key(|x| over(x)).filter(|x| over(x) * 2 > (c.end - c.start).0.min((x.end - x.start).0)) {
                    Some(x) => x.text = format!("{}\n{}", x.text, c.text),
                    None => all.cues.push(c.clone()),
                }
            }
        }
        all.cues.sort_by_key(|c| c.start);
        files.push((path, ix::subtitle::write(&all, format, &o(&t))?))
    } else {
        for (t, l) in &lists {
            // one file per language
            let p = if lists.len() == 1 {
                path.clone()
            } else {
                // (two of one language are told apart by their tracks)
                let alone = lists.iter().filter(|x| x.0.language == t.language).count() == 1;
                let tag = if t.language.is_empty() || !alone { seq.track_label(t.id) } else { t.language.clone() };
                let tag = if alone || t.language.is_empty() { tag } else { format!("{tag}.{}", t.language) };
                path.with_file_name(format!(
                    "{}.{tag}.{ext}",
                    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
                ))
            };
            files.push((p, ix::subtitle::write(l, format, &o(t))?))
        }
    }
    for (p, _) in &files {
        crate::files::allowed(app, p, a.bool("overwrite") == Some(true))?
    }
    // (what comes back by them is also of those who wrote them)
    crate::makers::captions_of(&seq, &ts);
    let mut out = vec![];
    for (p, (bytes, notes)) in &files {
        crate::files::put(app, a, p, bytes)?;
        out.push(json!({"path": p, "warnings": notes.iter().map(|n| n.to_string()).collect::<Vec<_>>()}))
    }
    Ok(json!({"files": out}).into())
}
