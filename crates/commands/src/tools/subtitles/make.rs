//! Captions from speech, word times, two languages, rules.
use super::*;

/// Colours for speakers that stay apart on film: white first.
const SPEAKER_COLORS: [[f32; 4]; 6] = [
    [1.0, 1.0, 1.0, 1.0],
    [1.0, 0.86, 0.3, 1.0],
    [0.55, 0.86, 1.0, 1.0],
    [0.67, 0.95, 0.6, 1.0],
    [1.0, 0.66, 0.75, 1.0],
    [0.82, 0.74, 1.0, 1.0],
];

pub(super) fn from_speech(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let mut w = timeline::said(&p, &seq, true);
    ensure!(
        !w.is_empty(),
        "nobody says anything in '{}': its audible clips have no transcript; make them with transcribe(op=create, clips=\"audio\")",
        seq.name
    );
    if a.get("clips").is_some() {
        let ids = ed::expand_linked(&seq, &a.need_clips("clips", app, &seq)?);
        w.retain(|w| ids.contains(&w.clip))
    }
    let (from, to) = crate::there::range(app, a, &seq)?;
    w.retain(|w| from.is_none_or(|t| w.end > t) && to.is_none_or(|t| w.start < t));
    ensure!(!w.is_empty(), "nobody says anything there");
    // the language that says most of it names the track
    let spoken = |w: &Said| p.media.get(&w.media).and_then(|m| m.transcript(w.stream)).map(|t| t.language.clone()).unwrap_or_default();
    let mut count: std::collections::BTreeMap<String, usize> = Default::default();
    w.iter().for_each(|w| *count.entry(spoken(w)).or_default() += 1);
    let language = match a.str("language") {
        Some(l) => pn_speech::Language::find(l).with_context(|| format!("language: '{l}' is not known"))?.id,
        None => count.into_iter().max_by_key(|x| x.1).map(|x| x.0).unwrap_or_default(),
    };
    let rules = rules_of(a, &language, "")?;
    // each language by its own rules
    let mut caps: Vec<Caption> = vec![];
    let cut = cuts(&seq);
    let mut at = 0;
    while at < w.len() {
        let l = spoken(&w[at]);
        let end = (at..w.len()).find(|i| spoken(&w[*i]) != l).unwrap_or(w.len());
        let r = if a.get("language").is_some() || l == language { rules.clone() } else { rules_of(a, &l, "")? };
        let mut part = captions::make(&w[at..end], &cut, seq.rate, &r);
        captions::lead_in(&mut part, seq.rate, &r);
        // what lingers does not run into the next language
        if let (Some(x), Some(y)) = (caps.last_mut(), part.first()) {
            let fd = seq.rate.frame_dur();
            x.end = x.end.min(y.start - seq.rate.from_frame(r.min_gap as i64)).max(x.start + fd).min(y.start.max(x.start + fd))
        }
        caps.append(&mut part);
        at = end
    }
    let how = a.str("speakers").unwrap_or("none");
    let values = a.get("values").cloned();
    let want = a.track("track", &seq)?;
    if let Some(t) = want {
        ensure!(seq.subs.iter().any(|s| s.id == t), "track: that is not a subtitle track")
    }
    let replace = a.bool("replace").unwrap_or(true);
    // names and colours by the transcript a caption's first word is from
    let who = |c: &Caption| -> Option<(u32, String)> {
        let x = w.iter().find(|w| w.start == c.words[0].t && w.speaker == c.speaker)?;
        let t = p.media.get(&x.media)?.transcript(x.stream)?;
        (c.speaker != 0).then(|| (c.speaker, t.speaker_name(c.speaker)))
    };
    let people: Vec<Option<(u32, String)>> = caps.iter().map(who).collect();
    if how == "name" {
        let mut last = None;
        for (c, w) in caps.iter_mut().zip(&people) {
            if let Some((_, n)) = w.as_ref().filter(|_| *w != last) {
                let t = format!("{n}{} {}", if rules.wide { "：" } else { ":" }, breaks::unbroken(&c.text)).replace("： ", "：");
                c.text = rules.fit(&t, None).unwrap_or(t)
            }
            last = w.clone()
        }
    }
    let ((tid, ids, removed), info) = app.mutate(a, "Captions from speech", |p| {
        let s = p.seq(seq.id).context("timeline")?;
        let tid = match want
            .or_else(|| s.subs.iter().find(|t| !t.locked && t.language == language).map(|t| t.id))
            .or_else(|| s.subs.iter().find(|t| !t.locked && t.clips.is_empty()).map(|t| t.id))
        {
            Some(t) => t,
            None => ed::add_track(p, seq.id, TrackKind::Subtitle, None, "")?,
        };
        let clips: Vec<Clip> = caps
            .iter()
            .zip(&people)
            .map(|(c, who)| {
                let mut k = clip_of(p, c);
                if let Some((n, _)) = who.as_ref().filter(|_| how == "color") {
                    put(&mut k.gen_params, "color", &json!(SPEAKER_COLORS[(*n as usize - 1) % SPEAKER_COLORS.len()]))?
                }
                Ok(k)
            })
            .collect::<Result<_>>()?;
        let t = p.track_mut(seq.id, tid)?;
        ensure!(!t.locked, "track {} is locked: unlock it to edit it", seq.track_label(tid));
        let before = t.clips.len();
        let hit = |c: &Clip| clips.iter().any(|k| k.start < c.end() && c.start < k.end());
        if replace {
            t.clips.retain(|c| !hit(c))
        } else if let Some(c) = t.clips.iter().find(|c| hit(c)) {
            bail!("'{}' at {} is in the way; replace=true removes it", c.name, tc(&seq, c.start))
        }
        let removed = before - t.clips.len();
        t.language = language.clone();
        if let Some(v) = &values {
            put_all(&mut t.style, v)?
        }
        let ids: Vec<Id> = clips.iter().map(|c| c.id).collect();
        t.clips.extend(clips.into_iter().map(Arc::new));
        settle(t, &seq)?;
        Ok((tid, ids, removed))
    })?;
    let now = app.project();
    let s = now.seq(seq.id).cloned().unwrap_or(seq);
    let found = match s.track(tid) {
        Some(t) => findings(&s, &caps_of(&s, Some(t)), &cuts(&s), &rules_for(a, t)?, &[]),
        None => vec![],
    };
    let mut o = with(
        info,
        json!({"track": s.track_label(tid), "language": language, "count": ids.len(), "replaced": removed, "subtitles": named(&s, &ids), "rules": rules}),
    );
    if !found.is_empty() {
        o["too_fast_or_too_long"] = json!(found.len());
        o["hint"] = json!("subtitle(op=check) lists what does not keep to the rules")
    }
    Ok(o.into())
}
/// Word times for captions that have none (imported, typed): the words of the timeline that say the same at about the same time.
pub(super) fn words(app: &App, a: &Args) -> Result<Out> {
    needs_names(a, &*app.seq(a)?)?;
    let seq = app.seq(a)?;
    let p = app.project();
    let w = timeline::said(&p, &seq, true);
    ensure!(
        !w.is_empty(),
        "nobody says anything in '{}': its audible clips have no transcript; make them with transcribe(op=create, clips=\"audio\")",
        seq.name
    );
    let mut found: Vec<(Id, Vec<CaptionWord>)> = vec![];
    let mut missing = vec![];
    for (_, c) in captions_of(app, a, &seq)? {
        let k = seq.clip(c).context("clip")?;
        // what is said within two seconds of it
        let (x, y) = (k.start - Time::SECOND * 2, k.end() + Time::SECOND * 2);
        let (i, j) = (w.partition_point(|w| w.end <= x), w.partition_point(|w| w.start < y));
        let near = &w[i..j.max(i)];
        match search::Index::of(near).closest(&breaks::unbroken(text_of(k))).filter(|h| h.score >= 0.55) {
            Some(h) => found.push((
                c,
                near[h.words]
                    .iter()
                    .map(|w| CaptionWord { t: k.local_time(w.start), dur: w.end - w.start, text: w.text.clone() })
                    .collect(),
            )),
            None => missing.push(c),
        }
    }
    let (_, info) = app.mutate(a, "Word times", |p| {
        for (c, w) in &found {
            p.clip_mut(seq.id, *c)?.words = w.clone()
        }
        Ok(())
    })?;
    let mut o = with(info, json!({"count": found.len()}));
    if !missing.is_empty() {
        o["not_found"] = named(&seq, &missing);
        o["warnings"] = json!([format!("{} subtitles say something else than the timeline does there", missing.len())])
    }
    Ok(o.into())
}

// ------------------------------------------------------------------ two languages
pub(super) fn pair(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let first = a.track("track", &seq)?.or(seq.subs.first().map(|t| t.id)).context("there is no subtitle track")?;
    let t = seq.subs.iter().find(|t| t.id == first).cloned().context("track: that is not a subtitle track")?;
    if a.op() == "unpair" {
        let pairs: Vec<(Id, Id)> = t.clips.iter().flat_map(|c| twins(&seq, t.id, c)).collect();
        ensure!(!pairs.is_empty(), "track {} has no pair", seq.track_label(first));
        // what is linked to a clip stays linked to it here, and goes alone there
        let links: std::collections::HashSet<Id> = t.clips.iter().map(|c| c.link).filter(|l| *l != 0).collect();
        let (_, info) = app.mutate(a, "Unpair subtitles", |p| {
            for x in &mut p.seq_mut(seq.id)?.subs {
                if x.clips.iter().any(|c| links.contains(&c.link)) {
                    let x = Arc::make_mut(x);
                    x.style.reset("position");
                    for c in x.clips.iter_mut().filter(|c| links.contains(&c.link)) {
                        if !seq.links_clips(c.link) || pairs.iter().any(|p| p.1 == c.id) {
                            Arc::make_mut(c).link = 0
                        }
                    }
                }
            }
            Ok(())
        })?;
        return Ok(info.into());
    }
    let texts = a.strings("texts");
    let other = a.track("with", &seq)?;
    ensure!(other.is_some() != !texts.is_empty(), "give the other track (with), or its texts, one per subtitle");
    if !texts.is_empty() {
        ensure!(
            texts.len() == t.clips.len(),
            "texts: {} given, track {} has {} subtitles",
            texts.len(),
            seq.track_label(first),
            t.clips.len()
        )
    }
    ensure!(other != Some(first), "with: that is the same track");
    let language = match a.str("language") {
        Some(l) => Some(pn_speech::Language::find(l).with_context(|| format!("language: '{l}' is not known"))?.id),
        None => None,
    };
    let within = Time::from_secs(0.5);
    let ((second, linked, alone), info) = app.mutate(a, "Pair subtitles", |p| {
        let second = match other {
            Some(t) => t,
            None => {
                let id = ed::add_track(p, seq.id, TrackKind::Subtitle, None, "")?;
                let wide = pn_speech::language::looks_wide(&texts.concat());
                let l = language.clone().unwrap_or_else(|| if wide { "zh-Hans".into() } else { "en".into() });
                let r = Rules::of(&l);
                let clips: Vec<Clip> = t
                    .clips
                    .iter()
                    .zip(&texts)
                    .filter(|(_, x)| !x.trim().is_empty())
                    .map(|(c, x)| {
                        let text = if x.contains('\n') { x.clone() } else { r.fit(x, None).unwrap_or_else(|| x.clone()) };
                        clip_of(p, &Caption { start: c.start, end: c.end(), text, ..Default::default() })
                    })
                    .collect();
                let n = p.track_mut(seq.id, id)?;
                n.language = l;
                n.clips = clips.into_iter().map(Arc::new).collect();
                id
            }
        };
        if let (Some(l), Some(x)) = (&language, other) {
            p.track_mut(seq.id, x)?.language = l.clone()
        }
        let s = p.seq(seq.id).cloned().context("timeline")?;
        let b = s.subs.iter().find(|t| t.id == second).cloned().context("with: that is not a subtitle track")?;
        ensure!(!t.locked && !b.locked, "track {} is locked: unlock it to edit it", s.track_label(if t.locked { first } else { second }));
        // those that share most of their time belong together
        let mut pairs: Vec<(Id, Id, Time, Time)> = vec![];
        for c in &t.clips {
            let over = |k: &Clip| (c.end().min(k.end()) - c.start.max(k.start)).0;
            let i = b.lower_bound(c.start);
            let best =
                b.clips[i..].iter().take_while(|k| k.start < c.end()).filter(|k| pairs.iter().all(|x| x.1 != k.id)).max_by_key(|k| over(k));
            if let Some(k) = best.filter(|k| over(k) * 2 > c.dur.0.min(k.dur.0)) {
                pairs.push((c.id, k.id, c.start, c.end()))
            }
        }
        ensure!(!pairs.is_empty(), "no subtitles of the two tracks are shown at the same time");
        for (x, y, from, to) in &pairs {
            // (one that is linked to a clip takes the other one to it)
            let of = |c: Id| seq.clip(c).map_or(0, |c| c.link);
            let link = [of(*x), of(*y)].into_iter().find(|l| seq.links_clips(*l)).unwrap_or_else(|| p.new_id());
            p.clip_mut(seq.id, *x)?.link = link;
            let k = p.clip_mut(seq.id, *y)?;
            k.link = link;
            // the same times, unless somebody timed them differently on purpose
            if (k.start - *from).abs() <= within && (k.end() - *to).abs() <= within {
                (k.start, k.dur) = (*from, *to - *from)
            }
        }
        settle(p.track_mut(seq.id, second)?, &s)?;
        stack(p, seq.id, first, second)?;
        Ok((second, pairs.len(), t.clips.len() + b.clips.len() - 2 * pairs.len()))
    })?;
    let s = app.project().seq(seq.id).cloned().unwrap_or(seq);
    Ok(with(info, json!({"upper": s.track_label(first), "lower": s.track_label(second), "paired": linked, "alone": alone})).into())
}
/// Subtitles in another language by the caller: without texts what is to be translated, with them the other track of a pair, its times those of the first.
/// What the glossary has is translated as it says, or nothing is written.
pub(super) fn translate(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let apple = match a.str("provider").unwrap_or("caller") {
        "caller" => false,
        "apple" => true,
        x => bail!("provider: there is no '{x}'. Pounce sends nothing to a network and runs no other program for this; provider=caller (default) gives the texts to whoever calls, who gives them back translated; provider=apple is the translation of macOS on this Mac"),
    };
    ensure!(!apple || a.get("texts").is_none(), "texts are for provider=caller: provider=apple translates them itself");
    let seq = app.seq(a)?;
    let to = a.need("language")?;
    let to = pn_speech::Language::find(to).with_context(|| format!("language: '{}' is not known", to.chars().take(40).collect::<String>()))?;
    let chosen: Vec<Id> = if a.get("clips").is_some() || a.get("clip").is_some() { captions_of(app, a, &seq)?.into_iter().map(|c| c.1).collect() } else { vec![] };
    // the track: named, that of the subtitles, or the only one that is not in the other language
    let t = match (a.track("track", &seq)?, chosen.first()) {
        (Some(t), _) => seq.subs.iter().find(|x| x.id == t).cloned().context("track: that is not a subtitle track")?,
        (None, Some(c)) => seq.subs.iter().find(|x| x.clips.iter().any(|k| k.id == *c)).cloned().context("clips: that is no subtitle")?,
        (None, None) => {
            let v: Vec<&TrackRef> = seq.subs.iter().filter(|t| !t.clips.is_empty() && language_of(t) != to.id).collect();
            ensure!(seq.subs.iter().any(|t| !t.clips.is_empty()), "there are no subtitles to translate");
            ensure!(!v.is_empty(), "language: the subtitles are in {} already", to.en);
            ensure!(v.len() == 1, "track: which of them? {}", v.iter().map(|t| seq.track_label(t.id)).collect::<Vec<_>>().join(", "));
            v[0].clone()
        }
    };
    ensure!(chosen.iter().all(|c| t.clips.iter().any(|k| k.id == *c)), "clips: they are on several tracks; one is translated at a time");
    let from = language_of(&t);
    ensure!(from != to.id, "language: track {} is in {} already", seq.track_label(t.id), to.en);
    let v: Vec<ClipRef> = t.clips.iter().filter(|c| chosen.is_empty() || chosen.contains(&c.id)).filter(|c| !text_of(c).trim().is_empty()).cloned().collect();
    ensure!(!v.is_empty(), "there are no subtitles to translate");
    let glossary: Vec<(String, String)> = match a.get("glossary") {
        None => vec![],
        Some(g) => g
            .as_object()
            .context("glossary: an object of terms and their translations, e.g. {\"ridge\": \"山脊\"}")?
            .iter()
            .map(|(k, x)| {
                let x = x.as_str().with_context(|| format!("glossary: the translation of '{k}' is a text"))?;
                ensure!(!k.trim().is_empty() && !x.trim().is_empty(), "glossary: a term and its translation are texts with letters");
                Ok((k.trim().to_string(), x.trim().to_string()))
            })
            .collect::<Result<_>>()?,
    };
    let has = |text: &str, term: &str| !term_at(&breaks::unbroken(text).to_lowercase(), &term.to_lowercase()).is_empty();
    // a term that lies in a longer one is meant where it stands by itself
    let said = |c: &Clip| -> Vec<&(String, String)> {
        let at = terms_in(&breaks::unbroken(text_of(c)), &glossary);
        glossary.iter().enumerate().filter(|(k, _)| at.iter().any(|x| x.2 == *k)).map(|x| x.1).collect()
    };
    let r = Rules::of(&to.id);
    let mut own = None;
    if apple {
        use pn_speech::apple::translate as system;
        ensure!(!from.is_empty(), "language: that of the subtitles is not known; track(op=set, language) says it");
        if let Some(why) = system::refusal(system::status(&from, &to.id), &from, &to.id) {
            bail!("{why}")
        }
        if DRY.get() || a.bool("dry_run") == Some(true) {
            return Ok(json!({"dry_run": true, "track": seq.track_label(t.id), "from": from, "to": to.id, "count": v.len()}).into());
        }
        let lines: Vec<String> = v.iter().map(|c| breaks::unbroken(text_of(c))).collect();
        let work = |texts: &[String]| system::translate(&from, &to.id, texts, &|x| (c.progress)(x, "translating"), c.cancelled);
        let mut out = work(&lines)?;
        // a term that came out otherwise: the sentence once more, with a sign in its place that stays what it is, which becomes what the glossary says
        let again: Vec<usize> = (0..v.len()).filter(|n| out[*n].trim().is_empty() || said(&v[*n]).iter().any(|g| !has(&out[*n], &g.1))).collect();
        if !again.is_empty() {
            let marked: Vec<String> = again.iter().map(|n| replaced(&lines[*n], &terms_in(&lines[*n], &glossary))).collect();
            for (n, x) in again.iter().zip(work(&marked)?) {
                let x = glossary.iter().enumerate().fold(x, |x, (k, g)| x.replace(&sign(k), &g.1));
                if said(&v[*n]).iter().all(|g| has(&x, &g.1)) && !x.trim().is_empty() {
                    out[*n] = x
                }
            }
        }
        own = Some(out)
    }
    let Some(texts) = own.or_else(|| a.get("texts").map(|_| a.strings("texts"))) else {
        let items: Vec<Value> = v
            .iter()
            .enumerate()
            .map(|(n, c)| {
                let mut o = json!({"n": n, "clip": cid(c.id), "text": breaks::unbroken(text_of(c)), "seconds": (c.dur.secs() * 100.0).round() / 100.0, "most": (c.dur.secs() * r.max_cps as f64).floor().min((r.max_chars * r.max_lines as f32) as f64)});
                let g = said(c);
                if !g.is_empty() {
                    o["terms"] = json!(g.iter().map(|g| (g.0.clone(), json!(g.1))).collect::<serde_json::Map<_, _>>())
                }
                o
            })
            .collect();
        return Ok(json!({"track": seq.track_label(t.id), "from": from, "to": to.id, "count": items.len(), "rev": app.engine.doc.revision(), "items": items,
            "next": "translate the text of every item and call translate again with the same arguments and texts: one for each, in this order (most: characters that can be read in its time); expect_rev=rev makes sure that nothing changed in between"}).into());
    };
    ensure!(texts.len() == v.len(), "texts: {} given, there are {} subtitles to translate", texts.len(), v.len());
    let empty: Vec<String> = texts.iter().enumerate().filter(|x| x.1.trim().is_empty()).map(|x| x.0.to_string()).collect();
    ensure!(empty.is_empty(), "texts: {} of them {} empty ({})", empty.len(), if empty.len() == 1 { "is" } else { "are" }, empty.join(", "));
    let missing: Vec<String> = v
        .iter()
        .zip(&texts)
        .enumerate()
        .flat_map(|(n, (c, x))| said(c).into_iter().filter(|g| !has(x, &g.1)).map(move |g| format!("{n}: '{}' is '{}'", g.0, g.1)).collect::<Vec<_>>())
        .collect();
    ensure!(missing.is_empty(), "glossary: {} not translated as it says. {}", if missing.len() == 1 { "a term is".to_string() } else { format!("{} terms are", missing.len()) }, missing.iter().take(20).cloned().collect::<Vec<_>>().join("; "));
    // the other track of the pair, where there is one in that language
    let links: std::collections::HashSet<Id> = t.clips.iter().map(|c| c.link).filter(|l| *l != 0).collect();
    let other = seq.subs.iter().find(|x| x.id != t.id && x.language == to.id && x.clips.iter().any(|c| links.contains(&c.link))).map(|x| x.id);
    let locked = |id: Id| seq.track(id).is_some_and(|t| t.locked);
    ensure!(!locked(t.id) && !other.is_some_and(locked), "track {} is locked: unlock it to edit it", seq.track_label(if locked(t.id) { t.id } else { other.unwrap_or(t.id) }));
    let ((second, new), info) = app.mutate(a, "Translate subtitles", |p| {
        let second = match other {
            Some(id) => id,
            None => {
                let id = ed::add_track(p, seq.id, TrackKind::Subtitle, None, "")?;
                p.track_mut(seq.id, id)?.language = to.id.clone();
                id
            }
        };
        let mut new = 0;
        for (c, x) in v.iter().zip(&texts) {
            let text = if x.contains('\n') { x.clone() } else { r.fit(x.trim(), None).unwrap_or_else(|| x.trim().to_string()) };
            let there = twins(&seq, t.id, c).into_iter().find(|k| k.0 == second).map(|k| k.1);
            match there {
                Some(k) => set_text(p.clip_mut(seq.id, k)?, &text),
                None => {
                    let mut k = clip_of(p, &Caption { start: c.start, end: c.end(), text, ..Default::default() });
                    let link = if c.link != 0 { c.link } else { p.new_id() };
                    k.link = link;
                    p.clip_mut(seq.id, c.id)?.link = link;
                    p.track_mut(seq.id, second)?.clips.push(Arc::new(k));
                    new += 1
                }
            }
        }
        settle(p.track_mut(seq.id, second)?, &seq)?;
        if other.is_none() {
            stack(p, seq.id, t.id, second)?
        }
        Ok((second, new))
    })?;
    let s = app.project().seq(seq.id).cloned().unwrap_or(seq);
    let mut o = json!({"track": s.track_label(t.id), "into": s.track_label(second), "language": to.id, "count": v.len(), "new": new});
    if let Some(x) = s.track(second) {
        let caps = caps_of(&s, Some(x));
        let f = rules::check(&caps, &cuts(&s), s.rate, &|_: &str| r.clone(), &[]);
        let fast = f.iter().filter(|f| f.kind == Kind::Cps).count();
        if fast > 0 {
            o["warnings"] = json!([format!("{fast} of them are too long to be read in their time (op=check)")])
        }
    }
    Ok(with(info, o).into())
}
/// A sign that a translation leaves as it is.
fn sign(k: usize) -> String {
    format!("QX{k}Z")
}
/// Where a term stands by itself: whole words where words are parted, in either case; where they are not anywhere, but not inside of a number or of Latin letters. What
/// is written with its word (`leaning`) is no part of it.
fn term_at(text: &str, term: &str) -> Vec<(usize, usize)> {
    use pn_model::transcript::word_edge;
    let edge = |i: usize| word_edge(text[..i].chars().next_back(), text[i..].chars().next());
    let begins = |i: usize| edge(i) || edge(i - leaning(&text[..i]));
    text.match_indices(term).map(|x| (x.0, x.0 + term.len())).filter(|x| begins(x.0) && edge(x.1)).collect()
}
/// How many bytes at the end of a text are particles of Arabic or Hebrew that are written with the word behind them: "and", "so", then a preposition of one letter,
/// then the article, each or none (Hebrew: conjunctions, prepositions and the article are letters of their own, several of them in a row).
fn leaning(before: &str) -> usize {
    let mut rest = before;
    let mut off = |list: &[&str]| {
        if let Some(s) = list.iter().find_map(|p| rest.strip_suffix(p)) {
            rest = s
        }
    };
    match before.chars().next_back() {
        Some('\u{0600}'..='\u{06ff}') => {
            off(&["ال", "لل"]);
            off(&["ب", "ك", "ل"]);
            off(&["و", "ف"]);
        }
        Some('\u{05d0}'..='\u{05ea}') => (0..3).for_each(|_| off(&["ו", "ה", "ב", "ל", "מ", "ש", "כ"])),
        _ => {}
    }
    before.len() - rest.len()
}
/// Where the terms of a glossary stand in a text: from, to (of the text in small letters), which. Of two that lie over each other the longer one stands there.
fn terms_in(text: &str, glossary: &[(String, String)]) -> Vec<(usize, usize, usize)> {
    let low = text.to_lowercase();
    let mut terms: Vec<(usize, String)> = glossary.iter().enumerate().map(|(k, g)| (k, g.0.to_lowercase())).collect();
    terms.sort_by_key(|x| std::cmp::Reverse(x.1.chars().count()));
    let mut out: Vec<(usize, usize, usize)> = vec![];
    for (k, t) in &terms {
        for (a, b) in term_at(&low, t) {
            if out.iter().all(|x| b <= x.0 || x.1 <= a) {
                out.push((a, b, *k))
            }
        }
    }
    out.sort();
    out
}
/// A text with a sign wherever a term stands in it.
fn replaced(text: &str, at: &[(usize, usize, usize)]) -> String {
    // (letters whose small form has another length: the text stays as it is)
    if text.to_lowercase().len() != text.len() || at.iter().any(|x| !text.is_char_boundary(x.0) || !text.is_char_boundary(x.1)) {
        return text.to_string();
    }
    let mut out = String::new();
    let mut from = 0;
    for (a, b, k) in at {
        out.push_str(&text[from..*a]);
        out.push_str(&sign(*k));
        from = *b;
    }
    out.push_str(&text[from..]);
    out
}
/// A pair whose look was changed and that stands where `pair` put it stands on each other again.
pub(super) fn restack(p: &mut Project, seq: Id, changed: &[Id]) -> Result<()> {
    let s = p.seq(seq).cloned().context("timeline")?;
    let at = |t: &TrackRef| t.style.value(schemas::title(), "position", Time::ZERO);
    let foot = pn_render::titles::title_safe(s.width as f32 / s.height.max(1) as f32)[3] - 0.02;
    for t in s.subs.iter().filter(|t| changed.contains(&t.id) && !t.style.is_default("position")) {
        let links: std::collections::HashSet<Id> = t.clips.iter().map(|c| c.link).filter(|l| *l != 0).collect();
        let other = s.subs.iter().find(|o| o.id != t.id && !o.style.is_default("position") && o.clips.iter().any(|c| links.contains(&c.link)));
        let Some(o) = other else { continue };
        let (upper, lower) = if at(t)[1] < at(o)[1] { (t, o) } else { (o, t) };
        if (at(lower)[1] - foot).abs() > 1e-3 || (at(lower)[0] - at(upper)[0]).abs() > 1e-3 {
            continue;
        }
        // where there is no room for that they stay where they are
        let was = [upper, lower].map(|t| (t.id, t.style.clone()));
        if stack(p, seq, upper.id, lower.id).is_err() {
            for (t, style) in was {
                p.track_mut(seq, t)?.style = style
            }
        }
    }
    Ok(())
}
/// The first track above the second: its subtitles stand on the highest of the other's, everywhere at the same height.
fn stack(p: &mut Project, seq: Id, upper: Id, lower: Id) -> Result<()> {
    let (w, h) = (1920u32, 1080u32);
    let s = p.seq(seq).cloned().context("timeline")?;
    let (w, h) = if s.height > s.width { (h * s.width / s.height.max(1), h) } else { (w, w * s.height / s.width.max(1)) };
    let aspect = s.width as f32 / s.height.max(1) as f32;
    let base = pn_render::titles::subtitle_base(aspect);
    let safe = pn_render::titles::title_safe(aspect);
    let y = safe[3] - 0.02;
    for t in [lower, upper] {
        p.track_mut(seq, t)?.style.reset("position")
    }
    let s = p.seq(seq).cloned().context("timeline")?;
    let low = s.subs.iter().find(|t| t.id == lower).context("track")?;
    // the tallest of the lower ones; texts repeat, so a hundred different ones are enough
    let mut tall = 0.0f32;
    let mut seen = std::collections::HashSet::new();
    for c in low.clips.iter().filter(|c| seen.insert(text_of(c).lines().map(|l| l.chars().count()).collect::<Vec<_>>())).take(100) {
        let mut ps = base.clone();
        ps.merge(&low.style);
        ps.merge(&c.gen_params);
        tall = tall.max(pn_render::titles::measure_params(&ps, Time::ZERO, w, h).text.h)
    }
    let gap = 0.012;
    let top = y - tall / h as f32 - gap;
    let x = base.value(schemas::title(), "position", Time::ZERO)[0];
    ensure!(top > safe[1], "the two do not fit above each other: make them smaller");
    put(&mut p.track_mut(seq, upper)?.style, "position", &json!([x, top]))?;
    put(&mut p.track_mut(seq, lower)?.style, "position", &json!([x, y]))
}

// ------------------------------------------------------------------ rules
pub(super) fn caps_of(_s: &Sequence, t: Option<&TrackRef>) -> Vec<Cap> {
    t.into_iter().flat_map(|t| &t.clips).map(|c| Cap { id: c.id, start: c.start, end: c.end(), text: text_of(c).into() }).collect()
}
/// Where a caption is in the frame: left, top, right, bottom; None where it has nothing to show.
fn place_of(s: &Sequence, k: &Clip) -> Option<[f32; 4]> {
    let (w, h) = (s.width.max(16), s.height.max(16));
    let b = pn_render::titles::measure(s, k, k.start, w, h).text;
    (b.w > 0.0).then(|| [b.x / w as f32, b.y / h as f32, (b.x + b.w) / w as f32, (b.y + b.h) / h as f32])
}
/// How far something stands out of the safe area, in parts of the frame.
fn beyond(r: [f32; 4], safe: [f32; 4]) -> f32 {
    (safe[0] - r[0]).max(safe[1] - r[1]).max(r[2] - safe[2]).max(r[3] - safe[3])
}
const OUT: f32 = 0.002;
/// Captions of a track that stand out of the safe area come back into it: all of them by the track's place where most do, else each by one of its own; what
/// is too large for it gets smaller, to half its size at most. What would come to lie over another caption, and what moves by keyframes, stays. The captions
/// that were changed.
fn into_safe(p: &mut Project, seq: Id, track: Id) -> Result<Vec<Id>> {
    let title = schemas::title();
    let now = |p: &Project| p.seq(seq).cloned().context("timeline");
    let s = now(p)?;
    let aspect = s.width.max(16) as f32 / s.height.max(16) as f32;
    let safe = pn_render::titles::title_safe(aspect);
    let of = |s: &SequenceRef| s.subs.iter().find(|t| t.id == track).cloned().context("track");
    let out = |s: &SequenceRef| -> Result<Vec<(ClipRef, [f32; 4])>> {
        Ok(of(s)?.clips.iter().filter_map(|c| Some((c.clone(), place_of(s, c)?))).filter(|x| beyond(x.1, safe) > OUT).collect())
    };
    let first = out(&s)?;
    if first.is_empty() {
        return Ok(vec![]);
    }
    // (what is shown at the same time on other tracks)
    let over = |s: &SequenceRef, c: &Clip, r: [f32; 4]| -> bool {
        let t = s.subs.iter().filter(|t| t.id != track && !t.muted).flat_map(|t| &t.clips).filter(|k| k.start < c.end() && k.end() > c.start);
        t.filter_map(|k| place_of(s, k)).any(|b| r[0] < b[2] && b[0] < r[2] && r[1] < b[3] - 1e-3 && b[1] < r[3] - 1e-3)
    };
    let covered = |s: &SequenceRef| -> Result<usize> { Ok(of(s)?.clips.iter().filter(|c| place_of(s, c).is_some_and(|r| over(s, c, r))).count()) };
    let value = |s: &Sequence, c: &Clip, id: &str| pn_render::titles::params(s, c).value(title, id, Time::ZERO);
    // too large
    for (c, r) in &first {
        let fits = ((safe[2] - safe[0]) / (r[2] - r[0])).min((safe[3] - safe[1]) / (r[3] - r[1]));
        if fits < 1.0 && c.gen_params.keys("size").is_none() {
            let size = value(&s, c, "size")[0] * (fits * 0.98).max(0.5);
            put(&mut p.clip_mut(seq, c.id)?.gen_params, "size", &json!(size.floor()))?
        }
    }
    let by = |r: [f32; 4]| -> [f32; 2] {
        std::array::from_fn(|i| if r[i] < safe[i] { safe[i] - r[i] } else if r[i + 2] > safe[i + 2] { safe[i + 2] - r[i + 2] } else { 0.0 })
    };
    // the track
    let s = now(p)?;
    let t = of(&s)?;
    let alike: Vec<&ClipRef> = t.clips.iter().filter(|c| c.gen_params.is_default("position") && place_of(&s, c).is_some()).collect();
    let common: Vec<[f32; 2]> = out(&s)?.iter().filter(|x| x.0.gen_params.is_default("position")).map(|x| by(x.1)).collect();
    if common.len() * 2 > alike.len() && t.style.keys("position").is_none() {
        let far = |i: usize| common.iter().map(|d| d[i]).fold(0.0f32, |a, b| if b.abs() > a.abs() { b } else { a });
        let at = value(&s, alike[0], "position");
        let was = t.style.clone();
        let (n, c) = (out(&s)?.len(), covered(&s)?);
        put(&mut p.track_mut(seq, track)?.style, "position", &json!([at[0] + far(0), at[1] + far(1)]))?;
        let new = now(p)?;
        if out(&new)?.len() >= n || covered(&new)? > c {
            p.track_mut(seq, track)?.style = was
        }
    }
    // each of the rest
    let s = now(p)?;
    for (c, r) in out(&s)? {
        if c.gen_params.keys("position").is_some() || t.style.keys("position").is_some() && c.gen_params.is_default("position") {
            continue;
        }
        let (d, at) = (by(r), value(&s, &c, "position"));
        let to = [r[0] + d[0], r[1] + d[1], r[2] + d[0], r[3] + d[1]];
        if over(&s, &c, to) && !over(&s, &c, r) {
            continue;
        }
        put(&mut p.clip_mut(seq, c.id)?.gen_params, "position", &json!([at[0] + d[0], at[1] + d[1]]))?
    }
    let s = now(p)?;
    let t = of(&s)?;
    Ok(first.iter().filter(|x| t.clips.iter().find(|c| c.id == x.0.id).and_then(|c| place_of(&s, c)).is_some_and(|r| r != x.1)).map(|x| x.0.id).collect())
}
/// A caption whose unwanted words keep their first letter and have * for the rest; the times of its words and its looks stay. Whether there was one.
fn mask(c: &mut Clip, more: &[String]) -> bool {
    let old = text_of(c).to_string();
    let new = rules::masked(&old, more);
    if new == old {
        return false;
    }
    // (the words say the same letters, in other pieces)
    let solid = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<Vec<char>>();
    let (from, mut to) = (solid(&old), solid(&new).into_iter());
    let same = c.words.iter().flat_map(|w| solid(&w.text)).eq(from);
    for w in &mut c.words {
        w.text = if same { w.text.chars().map(|x| if x.is_whitespace() { x } else { to.next().unwrap_or(x) }).collect() } else { rules::masked(&w.text, more) }
    }
    // (as many letters as before: what is said of some of them holds)
    c.gen_params.set_text("text", &new);
    c.name = new.lines().next().unwrap_or("").chars().take(40).collect();
    true
}
pub(super) fn findings(s: &Sequence, caps: &[Cap], cuts: &[Time], r: &dyn Fn(&str) -> Rules, profanity: &[String]) -> Vec<rules::Finding> {
    let mut v = rules::check(caps, cuts, s.rate, r, profanity);
    let safe = pn_render::titles::title_safe(s.width.max(16) as f32 / s.height.max(16) as f32);
    for (i, c) in caps.iter().enumerate() {
        let Some(r) = s.clip(c.id).and_then(|k| place_of(s, k)) else { continue };
        // how far it stands out, in percent of the frame
        let out = beyond(r, safe);
        if out > OUT {
            v.push(rules::Finding { kind: Kind::Safe, at: i, value: (out as f64 * 1000.0).round() / 10.0, limit: 0.0, word: String::new() })
        }
    }
    v.sort_by_key(|f| (f.at, f.kind));
    v
}
fn report(s: &Sequence, t: &Track, caps: &[Cap], f: &[rules::Finding]) -> Value {
    let list: Vec<Value> = f
        .iter()
        .take(500)
        .map(|f| {
            let c = &caps[f.at];
            let mut o = json!({"clip": cid(c.id), "rule": f.kind.id(), "value": f.value, "limit": f.limit, "at": time_json(s, c.start), "text": c.text});
            if !f.word.is_empty() {
                o["word"] = json!(f.word)
            }
            o
        })
        .collect();
    json!({"track": s.track_label(t.id), "subtitles": caps.len(), "count": f.len(), "findings": list})
}
pub(super) fn check(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let cuts = cuts(&seq);
    let mut out = vec![];
    for t in tracks(a, &seq)? {
        let caps = caps_of(&seq, Some(&t));
        let r = rules_for(a, &t)?;
        let f = findings(&seq, &caps, &cuts, &r, &a.strings("profanity"));
        out.push(with(report(&seq, &t, &caps, &f), json!({"rules": r("")})))
    }
    let n: usize = out.iter().map(|o| o["count"].as_u64().unwrap_or(0) as usize).sum();
    Ok(json!({"count": n, "tracks": out}).into())
}
pub(super) fn faults(q: &Sequence) -> Vec<(Id, Time, Time, &'static str, f64, f64)> {
    let cuts = cuts(q);
    let Ok(a) = Args::new(json!({"op": "check"})) else { return vec![] };
    let mut out = vec![];
    for t in q.subs.iter().filter(|t| !t.muted) {
        let caps = caps_of(q, Some(t));
        let Ok(r) = rules_for(&a, t) else { continue };
        out.extend(findings(q, &caps, &cuts, &r, &[]).iter().map(|f| (caps[f.at].id, caps[f.at].start, caps[f.at].end, f.kind.id(), f.value, f.limit)))
    }
    out
}
pub(super) fn fix(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let cuts = cuts(&seq);
    let ts = tracks(a, &seq)?;
    let mut next = vec![];
    for t in &ts {
        ensure!(!t.locked, "track {} is locked: unlock it to edit it", seq.track_label(t.id));
        let mut caps = caps_of(&seq, Some(t));
        let r = rules_for(a, t)?;
        rules::fix(&mut caps, &cuts, seq.rate, &r);
        next.push((t.id, caps, r))
    }
    let more = a.strings("profanity");
    let hide = a.bool("mask") == Some(true);
    let (done, info) = app.mutate(a, "Fix subtitles", |p| {
        let (mut moved, mut masked): (Vec<Vec<Id>>, Vec<Vec<Id>>) = (vec![], vec![]);
        for (t, caps, ..) in &next {
            let t = p.track_mut(seq.id, *t)?;
            t.clips.retain(|c| caps.iter().any(|x| x.id == c.id));
            for c in &mut t.clips {
                let Some(x) = caps.iter().find(|x| x.id == c.id) else { continue };
                if (c.start, c.end(), text_of(c)) == (x.start, x.end, x.text.as_str()) {
                    continue;
                }
                let k = Arc::make_mut(c);
                // word times are counted from its beginning
                k.key_origin += x.start - k.start;
                (k.start, k.dur) = (x.start, x.end - x.start);
                if text_of(k) != x.text {
                    set_text(k, &x.text)
                }
            }
            masked.push(if hide { t.clips.iter_mut().filter_map(|c| mask(Arc::make_mut(c), &more).then_some(c.id)).collect() } else { vec![] });
            settle(t, &seq)?
        }
        for (t, ..) in &next {
            moved.push(into_safe(p, seq.id, *t)?)
        }
        let s = p.seq(seq.id).cloned().context("timeline")?;
        let mut left = vec![];
        for (i, (id, _, r)) in next.iter().enumerate() {
            let t = s.track(*id).context("track")?;
            let caps = caps_of(&s, Some(t));
            let was = ts[i].clips.iter().map(|c| (c.id, (c.start, c.end(), text_of(c).to_string()))).collect::<std::collections::HashMap<_, _>>();
            let of = |v: &[Id], c: &Cap| v.contains(&c.id);
            let n = caps.iter().filter(|c| was.get(&c.id) != Some(&(c.start, c.end, c.text.clone())) || of(&moved[i], c) || of(&masked[i], c)).count();
            let gone = was.len() - caps.len();
            left.push((n + gone, with(report(&s, t, &caps, &findings(&s, &caps, &cuts, r, &more)), json!({"changed": n + gone, "moved": moved[i].len(), "masked": masked[i].len()}))))
        }
        Ok(left)
    })?;
    Ok(with(info, json!({"changed": done.iter().map(|n| n.0).sum::<usize>(), "left": done.into_iter().map(|n| n.1).collect::<Vec<_>>()})).into())
}

// ------------------------------------------------------------------ said in another voice
/// The fastest that a voice is made where a subtitle has little time, in per cent of its own.
const FASTEST: f64 = 140.0;
/// `subtitle op=dub`: the subtitles of a track said by a voice of this Mac, each when it is shown, as one recording on a track of its own, under which the other
/// tracks go down. What does not fit into the time of its subtitle is said faster, at most `fastest`, and what is still longer ends where the next begins.
pub(super) fn dub(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    use super::super::produce::{bin, unmade};
    use super::super::voices;
    let seq = app.seq(a)?;
    let t = match a.track("track", &seq)? {
        Some(t) => seq.subs.iter().find(|x| x.id == t).cloned().context("track: that is not a subtitle track")?,
        // (the last one that has some: a translation is put below what it is of)
        None => seq.subs.iter().rev().find(|t| t.clips.iter().any(|k| k.enabled && !text_of(k).trim().is_empty())).cloned().context("there are no subtitles to say")?,
    };
    let label = seq.track_label(t.id);
    let mut v: Vec<ClipRef> = t.clips.iter().filter(|k| k.enabled && !text_of(k).trim().is_empty()).cloned().collect();
    v.sort_by_key(|k| k.start);
    ensure!(!v.is_empty(), "track {label}: there are no subtitles to say");
    let language = language_of(&t);
    let all: String = v.iter().take(40).map(|k| text_of(k)).collect();
    let lang = if !language.is_empty() { language.split(['-', '_']).next().unwrap_or("en").to_string() } else if pn_speech::language::looks_wide(&all) { "zh".into() } else { "en".into() };
    let voice = match a.str("voice") {
        Some(v) => v.to_string(),
        None => voices::voice_for(&lang)?,
    };
    let fastest = a.f64("fastest").unwrap_or(FASTEST);
    ensure!((100.0..=voices::SPEED.1).contains(&fastest), "fastest: {fastest} %; 100 to {} % of the voice's own", voices::SPEED.1);
    let duck = a.f64("duck").unwrap_or(15.0);
    ensure!((0.0..=40.0).contains(&duck), "duck: {duck} dB; 0 (nothing goes down) to 40");
    let t0 = v[0].start;
    let (mut samples, mut rate, mut by): (Vec<f32>, u32, String) = (vec![], 0, String::new());
    let (mut faster, mut cut) = (vec![], vec![]);
    let loud = |x: &f32| x.abs() > 0.003;
    for (i, k) in v.iter().enumerate() {
        ensure!(!(c.cancelled)(), "cancelled; nothing was made");
        (c.progress)(0.9 * i as f64 / v.len() as f64, "saying it");
        let text = text_of(k).split_whitespace().collect::<Vec<_>>().join(" ");
        // until the next one begins, or a little after the last one ends
        let room = v.get(i + 1).map_or(k.end() + Time::SECOND, |n| n.start).secs() - k.start.secs();
        let mut speed = 100.0;
        let said = loop {
            let (x, who) = voices::say(app, c, &text, &voice, speed, 0.0)?;
            ensure!(rate == 0 || rate == x.rate, "the voice {voice} changes its sample rate");
            (rate, by) = (x.rate, who);
            let (from, to) = (x.samples.iter().position(loud).unwrap_or(0), x.samples.iter().rposition(loud).map_or(x.samples.len(), |n| n + 1));
            let part = x.samples[from..to.max(from)].to_vec();
            let long = part.len() as f64 / rate as f64;
            if long <= room || speed >= fastest {
                break part;
            }
            speed = (speed * long / room * 1.02).min(fastest).ceil();
            faster.push(cid(k.id))
        };
        let most = (room * rate as f64) as usize;
        let mut said = said;
        if said.len() > most {
            // a short fade where the next one begins
            said.truncate(most);
            let fade = (rate as usize / 50).min(said.len());
            let n = said.len();
            said[n - fade..].iter_mut().enumerate().for_each(|(j, x)| *x *= 1.0 - j as f32 / fade as f32);
            cut.push(cid(k.id))
        }
        let at = ((k.start - t0).secs() * rate as f64).round() as usize;
        if samples.len() < at + said.len() {
            samples.resize(at + said.len(), 0.0)
        }
        samples[at..at + said.len()].iter_mut().zip(&said).for_each(|(s, x)| *s += x);
    }
    ensure!(samples.iter().any(loud), "the voice {voice} has no sound for these subtitles");
    faster.dedup();
    let r = seq.rate;
    let mut m = voices::recording(app, "Speech", &format!("Dub {label}"), rate, &samples)?;
    m.fields.insert(voices::KEPT[1].to_string(), voice.clone());
    let file = m.path.clone();
    let long = Some(m.info.duration).filter(|d| d.0 > 0).unwrap_or_else(|| Time::from_secs(samples.len() as f64 / rate as f64));
    let st = schemas::track_audio();
    let done = pn_model::by_ai::with(Some((&by, "speech")), || {
        app.mutate(a, "Dub subtitles", |p| {
            let b = bin(p, "Speech");
            let media = p.add_media(MediaItem { bin: b, ..m.clone() });
            let to = ed::add_track(p, seq.id, TrackKind::Audio, None, &format!("Dub {label}"))?;
            let src = ed::SourceSpec { media, want_video: false, ..Default::default() };
            let placed = ed::place(p, seq.id, &src, ed::PlaceMode::Overwrite, t0, None, Some(to), None)?;
            let id = *placed.audio.first().context("nothing was placed")?;
            // what was heard goes down while the voice speaks
            let mut under = vec![];
            if duck > 0.0 {
                let others: Vec<Id> = seq.audio.iter().filter(|x| !x.muted && x.clips.iter().any(|k| k.enabled)).map(|x| x.id).collect();
                for o in others {
                    let x = p.track_mut(seq.id, o)?;
                    for (k, v) in [("duck_on", 1.0), ("duck_amount", duck as f32), ("duck_threshold", -40.0), ("duck_attack", 80.0), ("duck_release", 500.0)] {
                        x.audio.set_f(st, k, v)?
                    }
                    pn_model::duck::set_source(&mut x.audio, Some(to));
                    under.push(o)
                }
            }
            let s = p.seq(seq.id).context("timeline")?;
            Ok(json!({"clip": cid(id), "media": mid(media), "track": s.track_label(to), "at": t0.secs(), "seconds": r.snap_down(long).secs(),
                "under": under.iter().map(|o| s.track_label(*o)).collect::<Vec<_>>()}))
        })
    });
    let (mut o, info) = done.map_err(|e| unmade(&[file.clone()], e))?;
    o["subtitles"] = json!(v.len());
    o["voice"] = json!(voice);
    o["by"] = json!(by);
    if !faster.is_empty() {
        o["said_faster"] = json!(faster)
    }
    if !cut.is_empty() {
        o["cut_short"] = json!(cut);
        value::warn(format!("subtitles longer than their time even at {fastest:.0} %: {} (each ends where the next begins)", cut.len()))
    }
    Ok(with(info, o).into())
}
