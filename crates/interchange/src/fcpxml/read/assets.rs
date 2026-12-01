//! Resources: formats, assets and what they say about media.
use super::*;

impl<'x> Reader<'_, 'x, '_> {
    pub(super) fn resources(&mut self, e: Option<&'x Element>) {
        for r in e.into_iter().flat_map(Element::elements) {
            let Some(id) = r.get("id") else { continue };
            match r.name.as_str() {
                "format" => {
                    let (rate, size) = r.get("name").map_or((None, None), parse_format_name);
                    let stated = r
                        .get("width")
                        .and_then(parse_i64)
                        .zip(r.get("height").and_then(parse_i64))
                        .and_then(|(w, h)| Some((u32::try_from(w).ok()?, u32::try_from(h).ok()?)));
                    let own = r.get("frameDuration").and_then(frame_rate);
                    self.formats.insert(id, Format { rate: own.or(rate), size: stated.or(size) });
                }
                "effect" => {
                    self.effects.insert(id, r.get("name").or(r.get("uid")).unwrap_or(""));
                    self.uids.insert(id, r.get("uid").unwrap_or(""));
                }
                "media" => {
                    self.media.insert(id, r);
                }
                _ => {}
            }
        }
        // assets refer to formats, which may come later
        for r in e.into_iter().flat_map(|e| e.all("asset")) {
            if let Some(id) = r.get("id") {
                let a = self.asset_of(r);
                self.assets.insert(id, a);
            }
        }
    }
    pub(super) fn asset_of(&mut self, e: &'x Element) -> Asset {
        let format = e.get("format").and_then(|f| self.formats.get(f)).copied().unwrap_or_default();
        let reps = || e.all("media-rep");
        let src = reps()
            .find(|r| r.get("kind") != Some("proxy-media"))
            .or(reps().next())
            .and_then(|r| r.get("src"))
            .or(e.get("src"))
            .unwrap_or("");
        let mut s = Source { name: e.get("name").unwrap_or("").into(), ..Default::default() };
        match url::to_path(src, self.imp.opts.base_dir.as_deref()) {
            Some(p) if p.starts_with('/') && !p.starts_with("/offline/") => s.path = p,
            Some(p) => s.name = file_name(&p).into(),
            None if !src.is_empty() => s.name = file_name(&url::decode(src)).into(),
            None => {}
        }
        let yes = |k: &str| e.get(k).and_then(parse_bool) == Some(true);
        let (start, duration) = (time(e, "start").unwrap_or_default(), time(e, "duration").unwrap_or_default().max(Time::ZERO));
        let video = yes("hasVideo") || (e.get("hasVideo").is_none() && e.get("format").is_some());
        let sources = e.get("audioSources").and_then(parse_i64).unwrap_or(1).clamp(1, 64) as u32;
        let channels = e.get("audioChannels").and_then(parse_i64).unwrap_or(2).clamp(1, 256) as u32;
        let streams = if yes("hasAudio") {
            (0..sources).map(|i| (channels / sources + (i < channels % sources) as u32).max(1)).collect()
        } else {
            vec![]
        };
        let still = video && duration.0 == 0 && streams.is_empty();
        (s.rate, s.size, s.still) = (format.rate, format.size, still);
        s.duration = (duration.0 > 0).then_some(duration);
        if let Some(r) = format.rate.filter(|_| start.0 > 0) {
            (s.start_tc, s.tc_rate) = (Some(r.to_frame_round(start)), Some(r));
        }
        s.sample_rate = e
            .get("audioRate")
            .and_then(|r| r.trim_end_matches('k').parse::<f64>().ok().map(|v| if r.ends_with('k') { v * 1000.0 } else { v }))
            .filter(|r| (8000.0..=768_000.0).contains(r))
            .unwrap_or(0.0) as u32;
        s.channels = streams.clone();
        (s.video_streams, s.audio_streams) = (video as u32, streams.len() as u32);
        for md in e.child("metadata").into_iter().flat_map(|m| m.all("md")) {
            let (Some(k), Some(v)) = (md.get("key"), md.get("value")) else { continue };
            match k {
                REEL_KEY => s.reel = v.into(),
                _ => {
                    let short = k.rsplit('.').next().unwrap_or(k);
                    s.meta.push((if short == "cameraName" { "camera.model".into() } else { short.to_string() }, v.into()));
                }
            }
        }
        Asset { source: s, start, duration, video, streams, format, still }
    }
    /// Clips in events are media; keywords become those of the media.
    pub(super) fn event_clip(&mut self, e: &'x Element) {
        match e.name.as_str() {
            "asset-clip" => {
                let Some(a) = e.get("ref").and_then(|r| self.assets.get(r)) else { return };
                let mut s = a.source.clone();
                let words: Vec<String> = e
                    .all("keyword")
                    .filter_map(|k| k.get("value"))
                    .flat_map(|v| v.split(','))
                    .map(|w| w.trim().to_string())
                    .filter(|w| !w.is_empty())
                    .collect();
                if !words.is_empty() {
                    s.item = Some(MediaItem { keywords: words, ..Default::default() });
                }
                if s.duration.is_none() {
                    s.uses(Time::ZERO, a.duration);
                }
                self.imp.source(s);
            }
            "ref-clip" | "mc-clip" => {
                if let Some(n) = e.get("ref").and_then(|r| self.nested(r)) {
                    self.imp.mark_main(n.handle);
                }
            }
            _ => self.imp.notes.dropped(&format!("<{}> of an event", e.name), e.get("name").unwrap_or("")),
        }
    }
}
