//! Render jobs: what their parameters mean for the exporter, where the file goes, what it will weigh, and what should be looked at first.
use crate::export::*;
use pn_base::*;
use pn_media::{AudioCodec, Fault, VideoCodec};
use pn_model::*;
use serde::Serialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const S: fn() -> &'static ParamSchema = schemas::job;

fn num(p: &ParamSet, id: &str) -> f32 {
    p.float(S(), id, Time::ZERO)
}
fn choice(p: &ParamSet, id: &str) -> &'static str {
    let Some(d) = S().def(id) else { return "" };
    d.choices.get(num(p, id).round().max(0.0) as usize).copied().unwrap_or("")
}
fn parse<T: serde::de::DeserializeOwned>(p: &ParamSet, id: &str) -> Result<T> {
    serde_json::from_value(json!(choice(p, id))).with_context(|| format!("{id}: '{}' is not supported", choice(p, id)))
}
/// Extension of the file that parameters describe.
pub fn extension(p: &ParamSet) -> &'static str {
    match choice(p, "kind") {
        "movie" if choice(p, "package") == "dcp" => "dcp",
        "movie" if choice(p, "package") == "imf" => "imf",
        "movie" if choice(p, "package") == "film5" => "itmsp",
        "movie" if choice(p, "package") == "mmc" => "mmc",
        "movie" if choice(p, "codec").starts_with("prores") => "mov",
        "movie" if choice(p, "codec").starts_with("dnxhr") || matches!(choice(p, "codec"), "jpeg2000" | "htj2k") => "mxf",
        "movie" => choice(p, "container"),
        "audio_only" => choice(p, "audio_file"),
        "animation" => match choice(p, "animation") {
            "apng" => "png",
            x => x,
        },
        _ => match choice(p, "image_format") {
            "jpeg" => "jpg",
            "heic" => "heic",
            "tiff8" | "tiff16" => "tif",
            "exr" => "exr",
            "dpx10" | "dpx12" | "dpx16" => "dpx",
            "cineon" => "cin",
            "j2c" | "htj2k" => "j2c",
            _ => "png",
        },
    }
}
impl ExportSettings {
    /// The settings that the parameters of a job describe.
    pub fn from_params(p: &ParamSet) -> Result<ExportSettings> {
        let size = p.value(S(), "size", Time::ZERO);
        let rate = choice(p, "rate");
        let on = |id: &str| num(p, id) > 0.5;
        let tags = [num(p, "tag_primaries") as u16, num(p, "tag_transfer") as u16, num(p, "tag_matrix") as u16];
        let mut metadata = vec![];
        if !p.text("title").is_empty() {
            metadata.push(("title".to_string(), p.text("title").to_string()));
        }
        for l in p.text("metadata").lines().filter(|l| !l.trim().is_empty()) {
            let (k, v) = l.split_once('=').with_context(|| format!("metadata: '{l}' is not key=value"))?;
            metadata.push((k.trim().to_string(), unescape(v)));
        }
        Ok(ExportSettings {
            kind: parse(p, "kind")?,
            codec: parse(p, "codec")?,
            width: size[0] as u32,
            height: size[1] as u32,
            fit: parse(p, "fit")?,
            rate_change: parse(p, "rate_change")?,
            rate: if rate == "timeline" { None } else { Some(FrameRate::parse(rate).with_context(|| format!("frame rate '{rate}'"))?) },
            bitrate_mbps: num(p, "bitrate_mbps") as f64,
            quality: num(p, "quality") / 100.0,
            all_intra: on("all_intra"),
            gop_secs: num(p, "gop_secs"),
            b_frames: on("b_frames"),
            rate_control: parse(p, "rate_control")?,
            profile: parse(p, "profile")?,
            level: choice(p, "level").into(),
            pixel_aspect: num(p, "pixel_aspect") as f64,
            best_quality: on("best_quality"),
            exr_compression: parse(p, "exr_compression")?,
            exr_float: on("exr_float"),
            parallel: choice(p, "parallel").into(),
            two_passes: on("two_passes"),
            mxf_pattern: parse(p, "mxf_pattern")?,
            j2k_bits: choice(p, "j2k_bits").parse().unwrap_or(0),
            dcp: crate::export::DcpJob {
                package: parse(p, "package")?,
                dcp_standard: parse(p, "dcp_standard")?,
                dcp_format: choice(p, "dcp_format").into(),
                content_kind: choice(p, "content_kind").into(),
                reel_minutes: num(p, "reel_minutes").round() as i64,
                subtitle_font: p.text("subtitle_font").into(),
                base_package: p.text("base_package").into(),
                master_package: p.text("master_package").into(),
                store_provider: p.text("store_provider").into(),
                store_title: p.text("store_title").into(),
                store_textless: on("store_textless"),
                encrypt: on("encrypt"),
            },
            color_space: p.text("color_space").into(),
            target: p.text("target").into(),
            full_range: on("full_range"),
            excursions: on("excursions"),
            audio: parse(p, "audio")?,
            audio_bitrate_kbps: num(p, "audio_bitrate_kbps") as u32,
            audio_channels: match choice(p, "audio_channels") {
                "timeline" => 0,
                f => ChannelFormat::parse(f).unwrap_or_default().channels() as u32,
            },
            sample_rate: choice(p, "sample_rate").parse().unwrap_or(48000),
            image_format: parse(p, "image_format")?,
            burn_timecode: on("burn_timecode"),
            burn_annotations: on("burn_annotations"),
            burn_subtitles: on("burn_subtitles"),
            without_watermark: on("without_watermark"),
            embed_subtitles: on("embed_subtitles"),
            embed_as: parse(p, "embed_as")?,
            burn_track: p.text("burn_track").into(),
            grade_version: p.text("grade_version").into(),
            roles: p.text("roles").into(),
            matte_of: p.text("matte_of").into(),
            hooks: p.text("hooks").into(),
            sidecar: match choice(p, "sidecar") { "none" => String::new(), x => x.into() },
            bypass_grades: on("bypass_grades"),
            loudness_lufs: on("loudness_on").then(|| num(p, "loudness_lufs") as f64),
            true_peak: num(p, "true_peak") as f64,
            timecode_track: on("timecode_track"),
            faststart: on("faststart"),
            damaged: parse(p, "damaged")?,
            refuse_missing: on("refuse_missing"),
            eyes: parse(p, "eyes")?,
            peak_nits: num(p, "peak_nits"),
            metadata,
            use_proxies: on("use_proxies"),
            use_kept: on("use_kept"),
            tags: (tags != [0; 3]).then_some(tags),
            alpha: parse(p, "alpha")?,
            animation: parse(p, "animation")?,
            loops: num(p, "loops") as u32,
            colors: num(p, "colors") as u32,
            dither: parse(p, "dither")?,
            mode: parse(p, "mode")?,
            handles: num(p, "handles") as u32,
            source_size: on("source_size"),
            audio_tracks: parse(p, "audio_tracks")?,
            audio_languages: p.text("audio_languages").into(),
            burn_project: on("burn_project"),
            audio_file: parse(p, "audio_file")?,
            audio_of: p.text("audio_of").into(),
            burn_top_left: p.text("burn_top_left").into(),
            burn_top: p.text("burn_top").into(),
            burn_top_right: p.text("burn_top_right").into(),
            burn_bottom_left: p.text("burn_bottom_left").into(),
            burn_bottom: p.text("burn_bottom").into(),
            burn_bottom_right: p.text("burn_bottom_right").into(),
            burn_size: num(p, "burn_size"),
            watermark: p.text("watermark").into(),
            watermark_position: choice(p, "watermark_position").into(),
            watermark_size: num(p, "watermark_size"),
            watermark_opacity: num(p, "watermark_opacity"),
            chapters: on("chapters"),
            cover: p.text("cover").into(),
            patch: on("patch"),
            patch_at: num(p, "patch_at") as i64,
            passthrough: on("passthrough"),
            dynamic_hdr: parse(p, "dynamic_hdr")?,
            dynamic_hdr_file: p.text("dynamic_hdr_file").into(),
            credentials: on("credentials"),
            credentials_name: p.text("credentials_name").into(),
            max_cll: num(p, "max_cll"),
            max_fall: num(p, "max_fall"),
            master_max: num(p, "master_max"),
            master_min: num(p, "master_min"),
            master_display: parse(p, "master_display")?,
            ..Default::default()
        })
    }
    /// The parameters that describe these settings (the inverse of `from_params`); an error names what they cannot hold.
    pub fn to_params(&self, ext: &str) -> Result<ParamSet> {
        let mut p = ParamSet::default();
        let mut bad: Vec<String> = vec![];
        let mut set = |id: &str, v: Value| {
            if let Err(e) = p.set_json(S(), id, &v, None) {
                bad.push(format!("{id}: {e:#}"));
            }
        };
        set("kind", json!(self.kind));
        set("codec", json!(self.codec));
        if pn_model::schemas_job::CONTAINERS.contains(&ext) {
            set("container", json!(ext));
        }
        set("size", json!([self.width, self.height]));
        set("fit", json!(self.fit));
        if let Some(r) = self.rate {
            set("rate", json!(r.to_string()));
        }
        set("rate_change", json!(self.rate_change));
        set("bitrate_mbps", json!(self.bitrate_mbps));
        set("quality", json!(self.quality as f64 * 100.0));
        set("all_intra", json!(self.all_intra));
        set("gop_secs", json!(self.gop_secs));
        set("b_frames", json!(self.b_frames));
        set("rate_control", json!(self.rate_control));
        set("profile", json!(self.profile));
        set("level", json!(self.level));
        set("pixel_aspect", json!(self.pixel_aspect));
        set("best_quality", json!(self.best_quality));
        set("exr_compression", json!(self.exr_compression));
        set("exr_float", json!(self.exr_float));
        set("parallel", json!(self.parallel));
        set("two_passes", json!(self.two_passes));
        set("mxf_pattern", json!(self.mxf_pattern));
        set("j2k_bits", json!(if self.j2k_bits == 0 { "auto".to_string() } else { self.j2k_bits.to_string() }));
        set("package", json!(self.dcp.package));
        set("dcp_standard", json!(self.dcp.dcp_standard));
        set("dcp_format", json!(self.dcp.dcp_format));
        set("content_kind", json!(self.dcp.content_kind));
        set("reel_minutes", json!(self.dcp.reel_minutes));
        set("subtitle_font", json!(self.dcp.subtitle_font));
        set("base_package", json!(self.dcp.base_package));
        set("master_package", json!(self.dcp.master_package));
        set("store_provider", json!(self.dcp.store_provider));
        set("store_title", json!(self.dcp.store_title));
        set("store_textless", json!(self.dcp.store_textless));
        set("encrypt", json!(self.dcp.encrypt));
        set("color_space", json!(self.color_space));
        set("target", json!(self.target));
        set("full_range", json!(self.full_range));
        set("excursions", json!(self.excursions));
        set("audio", json!(self.audio));
        set("audio_bitrate_kbps", json!(self.audio_bitrate_kbps));
        set("audio_channels", json!(if self.audio_channels == 0 { "timeline" } else { self.sound_format().id() }));
        set("sample_rate", json!(self.sample_rate.to_string()));
        set("image_format", json!(self.image_format));
        set("burn_timecode", json!(self.burn_timecode));
        set("burn_annotations", json!(self.burn_annotations));
        set("burn_subtitles", json!(self.burn_subtitles));
        set("without_watermark", json!(self.without_watermark));
        set("embed_subtitles", json!(self.embed_subtitles));
        set("embed_as", json!(self.embed_as));
        set("burn_track", json!(self.burn_track));
        set("grade_version", json!(self.grade_version));
        set("roles", json!(self.roles));
        set("matte_of", json!(self.matte_of));
        set("hooks", json!(self.hooks));
        set("sidecar", json!(if self.sidecar.is_empty() { "none" } else { self.sidecar.as_str() }));
        set("bypass_grades", json!(self.bypass_grades));
        set("loudness_on", json!(self.loudness_lufs.is_some()));
        if let Some(l) = self.loudness_lufs {
            set("loudness_lufs", json!(l));
        }
        set("true_peak", json!(self.true_peak));
        set("timecode_track", json!(self.timecode_track));
        set("faststart", json!(self.faststart));
        set("peak_nits", json!(self.peak_nits));
        set("use_proxies", json!(self.use_proxies));
        set("use_kept", json!(self.use_kept));
        set("damaged", json!(self.damaged));
        set("refuse_missing", json!(self.refuse_missing));
        set("eyes", json!(self.eyes));
        set("audio_file", json!(self.audio_file));
        set("audio_of", json!(self.audio_of));
        for (id, v) in [
            ("alpha", json!(self.alpha)),
            ("animation", json!(self.animation)),
            ("loops", json!(self.loops)),
            ("colors", json!(self.colors)),
            ("dither", json!(self.dither)),
            ("mode", json!(self.mode)),
            ("handles", json!(self.handles)),
            ("source_size", json!(self.source_size)),
            ("audio_tracks", json!(self.audio_tracks)),
            ("audio_languages", json!(self.audio_languages)),
            ("burn_project", json!(self.burn_project)),
            ("burn_top_left", json!(self.burn_top_left)),
            ("burn_top", json!(self.burn_top)),
            ("burn_top_right", json!(self.burn_top_right)),
            ("burn_bottom_left", json!(self.burn_bottom_left)),
            ("burn_bottom", json!(self.burn_bottom)),
            ("burn_bottom_right", json!(self.burn_bottom_right)),
            ("burn_size", json!(self.burn_size)),
            ("watermark", json!(self.watermark)),
            ("watermark_position", json!(self.watermark_position)),
            ("watermark_size", json!(self.watermark_size)),
            ("watermark_opacity", json!(self.watermark_opacity)),
            ("chapters", json!(self.chapters)),
            ("cover", json!(self.cover)),
            ("patch", json!(self.patch)),
            ("patch_at", json!(self.patch_at)),
            ("passthrough", json!(self.passthrough)),
            ("dynamic_hdr", json!(self.dynamic_hdr)),
            ("dynamic_hdr_file", json!(self.dynamic_hdr_file)),
            ("credentials", json!(self.credentials)),
            ("credentials_name", json!(self.credentials_name)),
            ("max_cll", json!(self.max_cll)),
            ("max_fall", json!(self.max_fall)),
            ("master_max", json!(self.master_max)),
            ("master_min", json!(self.master_min)),
            ("master_display", json!(self.master_display)),
        ] {
            // empty texts are not there
            if v.as_str() != Some("") {
                set(id, v)
            }
        }
        if let Some([a, b, c]) = self.tags {
            set("tag_primaries", json!(a));
            set("tag_transfer", json!(b));
            set("tag_matrix", json!(c));
        }
        let mut lines = vec![];
        for (i, (k, v)) in self.metadata.iter().enumerate() {
            if k == "title" && !v.is_empty() && !self.metadata[..i].iter().any(|m| m.0 == "title") {
                set("title", json!(v));
            } else {
                ensure!(!k.is_empty() && !k.contains(['=', '\n']) && k.trim() == k, "metadata key '{k}' cannot be kept");
                lines.push(format!("{k}={}", v.replace('\\', "\\\\").replace('\n', "\\n")));
            }
        }
        if !lines.is_empty() {
            set("metadata", json!(lines.join("\n")));
        }
        ensure!(bad.is_empty(), "{}", bad.join("; "));
        // what a parameter cannot hold comes back different: say so instead of rendering something else
        let back = serde_json::to_value(ExportSettings::from_params(&p)?)?;
        let mut asked = self.clone();
        asked.metadata.sort_by_key(|m| m.0 != "title");
        let asked = serde_json::to_value(asked)?;
        for (k, v) in asked.as_object().into_iter().flatten() {
            if same(v, &back[k]) {
                continue;
            }
            let what = match S().def(if matches!(k.as_str(), "width" | "height") { "size" } else { k }) {
                _ if k == "quality" => "from 0 to 1".into(),
                Some(d) if d.ty == ParamType::Choice && k != "audio_channels" => format!("choose {}", d.choices.join(", ")),
                Some(d) if d.ty != ParamType::Choice => format!("from {} to {}", d.min, d.max),
                Some(_) => "1, 2, 6, 8 or \"timeline\"".into(),
                None => "jobs of the queue have no such setting".into(),
            };
            bail!("{k} {v} cannot be kept in a job: {what}");
        }
        Ok(p)
    }
    /// The colours that a timeline has, for the target of the job.
    pub fn color<'a>(&self, p: &'a Project, seq: &Sequence) -> std::borrow::Cow<'a, ColorSettings> {
        match p.target(&self.target) {
            Some(t) => {
                let mut c = p.color_own(seq);
                c.to_mut().for_target(t);
                c
            }
            None => p.color_of(seq),
        }
    }
    /// Display peak the pictures are made for, nits; 0 = automatic (`pn_render::display_peak`).
    pub fn peak(&self, p: &Project, seq: &Sequence) -> f32 {
        let own = self.color(p, seq);
        pn_render::display_peak(&own, pn_color::space(&self.space(p, seq)), (self.peak_nits > 0.0).then_some(self.peak_nits))
    }
    /// Colour space the pictures of a timeline are written in: the job's, else the timeline's.
    pub fn space(&self, p: &Project, seq: &Sequence) -> String {
        // (a DCP is of X'Y'Z': ST 428-1, ST 429-2 8.3)
        if self.dcp.on() && self.kind == Kind::Movie {
            return "dcdm".into();
        }
        if self.color_space.is_empty() { self.color(p, seq).output.clone() } else { self.color_space.clone() }
    }
    /// Size of the written picture for a timeline.
    pub fn frame_size(&self, seq: &Sequence) -> (u32, u32) {
        // (a DCP is of its container: ST 429-2 Table 1; the picture is fitted into it)
        if self.dcp.on() && self.kind == Kind::Movie {
            return self.dcp.size();
        }
        let even = |v: f64| ((v / 2.0).round() as u32 * 2).max(16);
        // movies have pairs of columns and rows (4:2:0, 4:2:2); images have every size
        let pair = |v: u32| if self.kind == Kind::Movie { v & !1 } else { v };
        let par = self.par_of(seq);
        let par = par.0 as f64 / par.1 as f64;
        match (self.width, self.height) {
            // as it is stored
            (0, 0) if self.as_timeline() => (pair(seq.stored().0), pair(seq.height)),
            (0, 0) if par == 1.0 => (pair(seq.width), pair(seq.height)),
            (0, 0) => (even(seq.width as f64 / par), pair(seq.height)),
            (w, 0) => (pair(w), even(seq.height as f64 * w as f64 * par / seq.width.max(1) as f64)),
            (0, h) => (even(seq.width as f64 / par * h as f64 / seq.height.max(1) as f64), pair(h)),
            (w, h) if self.fit == Fit::Inside => {
                let (sw, sh) = (seq.width.max(1) as f64 / par, seq.height.max(1) as f64);
                let (bw, bh) = if (sw < sh) != (w < h) && sw != sh && w != h { (h, w) } else { (w, h) };
                let k = (bw as f64 / sw).min(bh as f64 / sh);
                (even(sw * k), even(sh * k))
            }
            (w, h) => (pair(w), pair(h)),
        }
    }
    /// The loudspeakers that its sound is for (those of the timeline: `heard` first).
    pub fn sound_format(&self) -> ChannelFormat {
        match self.audio_channels {
            1 => ChannelFormat::Mono,
            6 => ChannelFormat::Surround51,
            8 => ChannelFormat::Surround71,
            _ => ChannelFormat::Stereo,
        }
    }
    /// What is wrong with a delivery of more than two channels.
    pub(crate) fn bed_problem(&self, seq: &Sequence) -> Option<String> {
        let f = self.sound_format();
        if f.pairs() < 2 || self.audio == AudioCodec::None && self.kind != Kind::AudioOnly {
            return None;
        }
        let name = f.id();
        let holds = match self.kind {
            Kind::AudioOnly => self.audio_file == pn_media::SoundFormat::Wav,
            Kind::Movie => self.dcp.on() || self.dcp.imf(),
            _ => false,
        };
        if !holds || self.audio_tracks != Streams::Main {
            return Some(format!("{name} is written as a WAV file, a DCP or an IMF master with the sound of the main output alone; choose one of them, or stereo, which is made of it"));
        }
        if seq.main_format != f {
            return Some(format!("the main output of '{}' is {}: {name} is written of one that is {name}; set its format (track op=set, track=master, values format={name}), or choose stereo", seq.name, seq.main_format.id()));
        }
        (self.loudness_lufs.is_some()).then(|| format!("loudness is not yet brought to a target in {name}; switch it off, or choose stereo"))
    }
    /// Subtitles go into the movie as CEA-608 and CEA-708 (packages have their own).
    pub fn closed_captions(&self) -> bool {
        self.kind == Kind::Movie && self.embed_subtitles && self.embed_as == crate::export::EmbedAs::ClosedCaptions && !self.dcp.on() && !self.dcp.imf()
    }
    /// What is wrong with a movie of which every frame is shown once at another rate.
    fn pace_problem(&self, seq: &Sequence) -> Option<String> {
        let to = self.rate.filter(|r| self.rate_change == RateChange::Frames && *r != seq.rate)?;
        if self.kind != Kind::Movie || self.mode == Mode::Individual || self.patch || self.passthrough {
            return Some("every frame once (rate_change=frames) is of one movie that is encoded; choose that, or rate_change=time".into());
        }
        faster(seq.rate, to).is_none().then(|| format!("every frame once (rate_change=frames) is for rates 0.1 % apart, 23.976 and 24, 29.97 and 30, 59.94 and 60, not for {} of a timeline of {}; choose one of them, or rate_change=time", to, seq.rate))
    }
    /// What an interoperable master of this job cannot be, in words.
    fn imf_problems(&self, seq: &Sequence) -> Vec<String> {
        let mut out = vec![];
        let rate = self.rate.unwrap_or(seq.rate);
        let (w, h) = self.frame_size(seq);
        let subtitles = if self.embed_subtitles { crate::subtitles::tracks(seq, (0, seq.rate.to_frame(seq.duration()))) } else { vec![] };
        let ws = pn_media::WriterSettings { width: w, height: h, rate, audio_channels: self.sound_format().channels() as u32, subtitles, ..self.coding() };
        out.extend(pn_media::imf_problem(&ws, false));
        if self.alpha != Alpha::None {
            out.push("an IMF master has no alpha channel; switch alpha off".into());
        }
        if self.mode == Mode::Individual {
            out.push("an IMF master is of the timeline: choose one file".into());
        }
        if self.audio_tracks != Streams::Main {
            out.push("an IMF master has the sound of the main output alone: choose audio_tracks main".into());
        }
        if self.passthrough {
            out.push("an IMF master is encoded: switch Copy what is untouched off".into());
        }
        out
    }
    /// What a DCP of this job cannot be, in words.
    fn dcp_problems(&self, seq: &Sequence) -> Vec<String> {
        let mut out = vec![];
        let rate = self.rate.unwrap_or(seq.rate);
        let (w, h) = self.frame_size(seq);
        let subtitles = if self.embed_subtitles { crate::subtitles::tracks(seq, (0, seq.rate.to_frame(seq.duration()))) } else { vec![] };
        let ws = pn_media::WriterSettings { width: w, height: h, rate, audio_channels: self.sound_format().channels() as u32, subtitles, ..self.coding() };
        // (where the job names none, the font is the timeline's: `captions::font`)
        let dcp = ws.dcp.clone().map(|d| pn_media::DcpPackage { font_data: Some(Default::default()), ..d });
        let ws = pn_media::WriterSettings { dcp, ..ws };
        out.extend(pn_media::dcp_problem(&ws));
        if self.dcp.encrypt && self.dcp.dcp_standard == crate::export::DcpStandard::Interop {
            out.push("an encrypted package is of SMPTE: choose that standard".into());
        }
        if !self.dcp.encrypt && !self.dcp.base_package.is_empty() && pn_media::dcp_encrypted(&abs_path(&self.dcp.base_package)) {
            out.push(format!("the package to supplement {} is encrypted: so is its supplement, whose playlist names the keys of what it plays of it and is signed; switch Encrypt on", self.dcp.base_package));
        }
        if self.sample_rate != 48000 {
            out.push(format!("a DCP has sound of 48 kHz here, not {} Hz: choose 48000", self.sample_rate));
        }
        if self.alpha != Alpha::None {
            out.push("a DCP has no alpha channel; switch alpha off".into());
        }
        if !self.dcp.subtitle_font.is_empty() && !abs_path(&self.dcp.subtitle_font).is_file() {
            out.push(format!("no subtitle font at {}", self.dcp.subtitle_font));
        }
        if self.mode == Mode::Individual {
            out.push("a DCP is of the timeline: choose one file".into());
        }
        if self.audio_tracks != Streams::Main {
            out.push("a DCP has the sound of the main output alone: choose audio_tracks main".into());
        }
        if self.passthrough {
            out.push("a DCP is encoded: switch Copy what is untouched off".into());
        }
        out
    }
    /// What can not work, in words that say what would: object, cause, next step.
    pub fn problems(&self, seq: &Sequence, ext: &str) -> Vec<String> {
        if self.audio_channels == 0 {
            return self.heard(seq).problems(seq, ext);
        }
        // (nothing of the timeline is in it)
        if self.kind == Kind::Movie && self.dcp.store() {
            return self.store_problems();
        }
        let mut out: Vec<String> = self.bed_problem(seq).into_iter().collect();
        out.extend(self.pace_problem(seq));
        let (w, h) = self.frame_size(seq);
        if self.kind != Kind::AudioOnly && !((16..=16384).contains(&w) && (16..=16384).contains(&h)) {
            out.push(format!("frame size {w} × {h} is outside 16 to 16384"));
        }
        if self.patch && (self.kind != Kind::Movie || self.mode == Mode::Individual) {
            out.push("pictures are put into one movie (patch): choose kind movie and one file".into());
        }
        if self.passthrough && (self.kind != Kind::Movie || self.mode == Mode::Individual || self.patch || self.alpha != Alpha::None) {
            out.push("passthrough copies the pictures of one movie without alpha: choose kind movie, one file, and no patch".into());
        }
        if self.kind == Kind::Movie && self.dcp.on() {
            out.extend(self.dcp_problems(seq));
        } else if self.kind == Kind::Movie && self.dcp.imf() {
            out.extend(self.imf_problems(seq));
        } else if self.kind == Kind::Movie {
            if self.width % 2 == 1 || self.height % 2 == 1 {
                out.push(format!("frame size {} × {} is odd; movies need even sizes", self.width, self.height));
            }
            let rate = self.rate.unwrap_or(seq.rate);
            if self.timecode_track && start_timecode(seq, 0, rate).is_none() {
                out.push(format!("there is no timecode at {rate} fps; switch the timecode track off or choose another rate"));
            }
            if ext != "m4v" && !pn_model::schemas_job::CONTAINERS.contains(&ext) {
                out.push("movies need a .mov, .mp4, .webm, .mkv, .m3u8 or .mxf file".into());
            }
            out.extend(pn_media::container_problem(ext, &pn_media::WriterSettings { width: w, height: h, rate, audio_channels: self.sound_format().channels() as u32, alpha: None, ..self.coding() }));
            if self.rate_control == crate::export::RateMode::Constant && (self.codec.is_prores() || self.bitrate_mbps <= 0.0) {
                out.push(if self.codec.is_prores() { "ProRes has bit rates of its own; a constant one is of H.264, H.265, AV1 and VP9" } else { "a constant bit rate needs one: bitrate_mbps" }.into());
            }
            if self.two_passes && !self.passes_twice() {
                out.push("two passes share out an average bit rate: they are of H.264 and H.265 without alpha, with bitrate_mbps and rate_control=variable".into());
            }
            out.extend(pn_media::level_problem(&pn_media::WriterSettings { width: w, height: h, rate, ..self.coding() }));
            if self.codec.is_prores() && ext != "mov" {
                out.push("ProRes needs a .mov file".into());
            }
            if !matches!(ext, "mov" | "mkv" | "webm" | "m3u8" | "mxf") && matches!(self.audio, AudioCodec::Pcm16 | AudioCodec::Pcm24 | AudioCodec::Pcm32f) {
                out.push("MP4 holds AAC or Apple Lossless; use a .mov file for PCM sound".into());
            }
            let (lw, lh) = (w.max(h), w.min(h));
            if self.codec == VideoCodec::H264 && (lw > 4096 || lh > 2304) {
                out.push(format!("H.264 encodes up to 4096 × 2304, not {w} × {h}; use H.265 or ProRes"));
            }
            if matches!(self.codec, VideoCodec::Hevc | VideoCodec::Hevc10 | VideoCodec::Hevc42210) && (lw > 8192 || lh > 4320) {
                out.push(format!("H.265 encodes up to 8192 × 4320, not {w} × {h}; use ProRes"));
            }
            if self.codec.is_soft() && (lw > 8192 || lh > 4352) {
                out.push(format!("{} is written up to 8192 × 4352, not {w} × {h}", codec_name(self.codec)));
            }
            if matches!(self.audio, AudioCodec::Aac) && self.sample_rate > 48000 {
                out.push("AAC encodes up to 48 kHz; choose 48 kHz or PCM".into());
            }
        }
        let moving = self.kind == Kind::Movie;
        if self.pixel_aspect != 0.0 && !(pn_model::pixels::RANGE[0]..=pn_model::pixels::RANGE[1]).contains(&self.pixel_aspect) {
            out.push(format!("pixel_aspect {} is out of range: 0.25 to 4, or 0 for that of the timeline", self.pixel_aspect));
        }
        if !moving && self.pixel_aspect != 0.0 && (self.pixel_aspect - 1.0).abs() > 1e-4 {
            out.push("pixel_aspect is of movies; pictures and animations have square pixels".into());
        }
        if self.alpha != Alpha::None {
            match self.kind {
                Kind::Movie if !matches!(self.codec, VideoCodec::Prores4444 | VideoCodec::Prores4444Xq | VideoCodec::Hevc) => {
                    out.push(format!("{} has no alpha channel; use ProRes 4444, or H.265 8 bit", codec_name(self.codec)))
                }
                Kind::Movie if ext != "mov" => out.push("movies with an alpha channel need a .mov file".into()),
                Kind::Movie if self.full_range => out.push("movies with an alpha channel have video range; switch full range off".into()),
                Kind::ImageSequence | Kind::Still if !matches!(ext, "png" | "tif" | "tiff" | "exr") => {
                    out.push(format!("{} has no alpha channel; use PNG, TIFF or OpenEXR", image_name(self.image_format)))
                }
                Kind::Animation if self.alpha == Alpha::Premultiplied => out.push("animations have straight alpha".into()),
                _ => {}
            }
        }
        if self.kind == Kind::Animation {
            let fps = self.animation_rate(seq).fps();
            if !["gif", "png", "apng", "webp", "heics"].contains(&ext) {
                out.push("animations need a .gif, .png, .webp or .heics file".into());
            }
            if self.animation == AnimationFormat::Gif && fps > 50.0 {
                out.push(format!("GIF shows at most 50 frames a second, not {fps:.2}; choose a rate of 50 or less"));
            }
            let px = w as f64 * h as f64 * (seq.duration().secs() * fps).max(1.0);
            if self.animation == AnimationFormat::Heics && px > crate::export::animation::MOST {
                out.push("this is too much for one HEIC sequence; make it smaller or shorter".into());
            }
        }
        if self.mode == Mode::Individual && matches!(self.kind, Kind::Still) {
            out.push("stills are of the timeline; choose a movie or an image sequence for individual clips".into());
        }
        if moving && self.audio_tracks != Streams::Main && self.audio == AudioCodec::None {
            out.push("audio tracks as streams need an audio codec".into());
        }
        if self.audio != AudioCodec::None || self.kind == Kind::AudioOnly {
            out.extend(crate::export::stream_problems(self, seq));
        }
        if (self.max_cll > 0.0 && self.max_fall > self.max_cll) || (self.master_max > 0.0 && self.master_min >= self.master_max) {
            out.push("HDR10: MaxFALL cannot be above MaxCLL, nor the black of the mastering display above its peak".into());
        }
        out.extend(self.dynamic_problem(ext));
        // (a movie that is copied into, and one of several files, is bound in other ways)
        if self.credentials && (self.kind != Kind::Movie || !matches!(ext, "mov" | "mp4" | "m4v") || self.patch || self.codec.is_mxf()) {
            out.push("content credentials are written into .mov and .mp4 movies that are rendered whole: choose one, or switch credentials off".into());
        }
        if !self.cover.is_empty() && !abs_path(&self.cover).is_file() {
            out.push(format!("the cover {} is not there", self.cover));
        }
        out.extend(crate::export::individual::burn_problems(self));
        if self.closed_captions() {
            out.extend(pn_media::captions_problem(ext, &pn_media::WriterSettings { rate: self.rate.unwrap_or(seq.rate), ..self.coding() }));
            out.extend(crate::subtitles::unsaid(seq));
            if self.patch {
                out.push("pictures are put into a movie without closed captions; choose subtitle tracks, or render the whole movie".into());
            }
        }
        if self.kind == Kind::Movie && self.embed_subtitles && !self.closed_captions() && matches!(ext, "webm" | "m3u8") {
            out.push("WebM and HLS get their subtitles beside them: choose sidecar, or a .mkv or .mp4 file".into());
        }
        if self.kind == Kind::Movie && self.embed_subtitles && self.embed_as == crate::export::EmbedAs::Webvtt && !matches!(ext, "mp4" | "m4v" | "mkv") {
            out.push("WebVTT tracks are of MP4 files; choose .mp4, or timed text (embed_as)".into());
        }
        if self.kind != Kind::AudioOnly {
            match crate::export::matte_of(seq, &self.matte_of) {
                Err(e) => out.push(format!("{e:#}")),
                Ok(Some(_)) if self.mode == Mode::Individual => out.push("matte_of is the key of one node through the whole range; render one file instead of one for every clip".into()),
                _ => {}
            }
        }
        if let Err(e) = crate::subtitles::burnt(seq, &self.burn_track) {
            if self.burn_subtitles && self.kind != Kind::AudioOnly {
                out.push(format!("{e:#}"));
            }
        }
        if self.kind == Kind::AudioOnly {
            let f = self.audio_file;
            out.extend(alone::wrong(self, ext));
            if f == pn_media::SoundFormat::Aiff && self.estimate(seq, seq.duration().secs()) > (u32::MAX - (64 << 20)) as u64 {
                out.push("AIFF files end at 4 GB; choose WAV".into());
            }
            if let Err(e) = alone::label(seq, &self.audio_of) {
                out.push(format!("{e:#}"));
            }
            if !self.audio_of.is_empty() && self.audio_tracks != Streams::Main {
                out.push("one track or bus alone has no tracks of its own; choose audio_tracks main, or the sound of the main output".into());
            }
        } else if !self.audio_of.is_empty() {
            out.push("the sound of one track or bus is written as audio only; choose that format, or the sound of the main output".into());        }
        if matches!(self.kind, Kind::ImageSequence | Kind::Still) && !["png", "jpg", "jpeg", "tif", "tiff", "exr", "dpx", "cin", "heic", "j2c", "j2k"].contains(&ext) {
            out.push("image renders need an image extension".into());
        }
        if matches!(self.kind, Kind::ImageSequence | Kind::Still) && self.image_format == pn_media::ImageFormat::Cineon && self.color_space != "cineon" {
            out.push("Cineon files hold film log: choose the color space cineon for them, or DPX, which says its space".into());
        }
        if !self.color_space.is_empty() && pn_color::find_space(&self.color_space).is_none() {
            out.push(format!("unknown output colour space '{}'", self.color_space));
        }
        out
    }
    /// Expected bytes of `secs` seconds. Constant bit rates are exact, quality-based ones typical for camera pictures.
    pub fn estimate(&self, seq: &Sequence, secs: f64) -> u64 {
        let (w, h) = self.frame_size(seq);
        let px = w as f64 * h as f64;
        let fps = self.rate.unwrap_or(seq.rate).fps();
        let ch = self.heard(seq).sound_format().channels() as f64;
        // (a DCP has 5.1 at least, and 7.1 in twelve channels)
        let ch = if self.kind == Kind::Movie && self.dcp.on() { if ch > 6.0 { 12.0 } else { 6.0 } } else { ch };
        let audio = match if self.kind == Kind::AudioOnly { alone::codec(self) } else { self.audio } {
            AudioCodec::None => 0.0,
            AudioCodec::Aac | AudioCodec::Opus => self.audio_bitrate_kbps as f64 * 125.0,
            AudioCodec::Pcm16 => self.sample_rate as f64 * ch * 2.0,
            AudioCodec::Pcm24 => self.sample_rate as f64 * ch * 3.0,
            AudioCodec::Pcm32f => self.sample_rate as f64 * ch * 4.0,
            AudioCodec::Alac => self.sample_rate as f64 * ch * 1.8,
        };
        let bytes = match self.kind {
            Kind::AudioOnly => match self.audio_file {
                // (of ordinary sound)
                pn_media::SoundFormat::Flac => audio * 0.6 * secs,
                pn_media::SoundFormat::Mp3 => self.audio_bitrate_kbps as f64 * 125.0 * secs,
                _ => audio * secs,
            },
            // (a package for a store is made of a master: as large as that)
            Kind::Movie if self.dcp.store() => folder_bytes(&abs_path(&self.dcp.master_package)) as f64,
            Kind::Movie => {
                let video = match prores_mbps(self.codec) {
                    // (its pictures are those of another package)
                    _ if self.supplements() => 0.0,
                    // ST 429-4 and DCI: 250 Mbit/s, which pictures of cameras fill
                    _ if self.dcp.on() => 31_250_000.0,
                    // Apple's target rates are for 1920 × 1080 at 29.97
                    Some(m) => m * 125_000.0 * (px / (1920.0 * 1080.0)) * (fps / 29.97),
                    None if self.codec.is_vc3() => pn_media::vc3_frame_bytes(self.codec, w, h).unwrap_or(0) as f64 * fps,
                    None if self.codec.is_j2k() && self.bitrate_mbps == 0.0 => {
                        // R'G'B' of 12 bits in a master, Y'CbCr 4:2:2 in MXF
                        let (samples, bits) = if self.dcp.imf() { (3.0, 12) } else { (2.0, if self.j2k_bits == 0 { 10 } else { self.j2k_bits }) };
                        px * fps * lossless(samples, bits)
                    }
                    None if self.bitrate_mbps > 0.0 => self.bitrate_mbps * 125_000.0,
                    None => {
                        let k = match self.codec {
                            VideoCodec::H264 => 0.22,
                            VideoCodec::Hevc42210 => 0.2,
                            VideoCodec::Av1 | VideoCodec::Av1Ten => 0.08,
                            _ => 0.14,
                        };
                        let bpp = k * 2f64.powf((self.quality as f64 - 0.75) * 8.0) * if self.all_intra { 3.0 } else { 1.0 };
                        bpp * px * fps / 8.0
                    }
                };
                (video + audio) * secs
            }
            Kind::Animation => {
                // bytes a pixel of ordinary moving pictures
                let per = match self.animation {
                    AnimationFormat::Gif => 0.55,
                    AnimationFormat::Apng => 1.4,
                    AnimationFormat::Webp => 1.1,
                    AnimationFormat::Heics => 0.06,
                };
                px * per * (secs * self.animation_rate(seq).fps()).ceil().max(1.0)
            }
            Kind::ImageSequence | Kind::Still => {
                use pn_media::ImageFormat::*;
                let per = match self.image_format {
                    Png8 => 1.6,
                    Png16 => 4.6,
                    Jpeg => 0.45,
                    Heic => 0.2,
                    Tiff8 => 3.0,
                    Tiff16 => 6.0,
                    Exr => 5.5,
                    Dpx10 | Cineon => 4.0,
                    Dpx12 | Dpx16 => 6.0,
                    J2c | Htj2k => lossless(3.0, if self.j2k_bits == 0 { 12 } else { self.j2k_bits }),
                };
                px * per * if self.kind == Kind::Still { 1.0 } else { (secs * fps).ceil().max(1.0) }
            }
        };
        bytes.max(0.0) as u64
    }
    /// What the pictures of a movie or a package are coded as: "ProRes 422 HQ", "JPEG 2000 4:2:2 10 bit", "DCP, JPEG 2000 X'Y'Z' 12 bit".
    fn coded_as(&self) -> String {
        let name = codec_name(self.codec);
        let what = match () {
            // (as the master has it)
            _ if self.dcp.store() => return "ProRes".into(),
            _ if self.dcp.on() => "JPEG 2000 X'Y'Z' 12 bit".into(),
            _ if self.dcp.imf() && self.codec.is_j2k() => format!("{name} RGB 12 bit"),
            _ if self.codec.is_j2k() => format!("{name} 4:2:2 {} bit", if self.j2k_bits == 0 { 10 } else { self.j2k_bits }),
            _ => name.to_string(),
        };
        match () {
            _ if self.dcp.on() => format!("DCP, {what}"),
            _ if self.dcp.imf() => format!("IMF, {what}"),
            _ => what,
        }
    }
    /// "ProRes 422 HQ · 3840 × 2160 · 23.976 · Rec.709"
    pub fn summary(&self, seq: &Sequence, project_output: &str) -> String {
        let mut v: Vec<String> = vec![];
        match self.kind {
            Kind::AudioOnly => {
                use pn_media::SoundFormat::*;
                let f = self.audio_file;
                v.push(f.name().into());
                v.push(match f {
                    Mp3 => format!("{} kb/s", self.audio_bitrate_kbps),
                    M4a if self.audio == AudioCodec::Aac => format!("AAC {} kb/s", self.audio_bitrate_kbps),
                    Flac => if self.audio == AudioCodec::Pcm16 { "16 bit" } else { "24 bit" }.into(),
                    _ => audio_name(alone::codec(self)).into(),
                });
            }
            Kind::Movie => v.push(self.coded_as()),
            Kind::Animation => v.push(animation_name(self.animation).into()),
            _ if self.image_format.is_j2k() => v.push(format!("{} {} bit", image_name(self.image_format), if self.j2k_bits == 0 { 12 } else { self.j2k_bits })),
            _ => v.push(image_name(self.image_format).into()),
        }
        if self.kind == Kind::AudioOnly {
            v.push(format!("{} kHz", self.sample_rate as f64 / 1000.0));
            v.extend(alone::label(seq, &self.audio_of).ok().filter(|l| !l.is_empty()));
        } else {
            let (w, h) = self.frame_size(seq);
            v.push(format!("{w} × {h}"));
            v.push(self.rate.unwrap_or(seq.rate).to_string());
            let out = if self.color_space.is_empty() { project_output } else { &self.color_space };
            // (a DCP is X'Y'Z' whatever the timeline is shown in)
            let out = if self.kind == Kind::Movie && self.dcp.on() { "dcdm" } else { out };
            v.push(pn_color::find_space(out).map_or(out, |s| s.name).to_string());
        }
        v.join(" · ")
    }
}
/// Bytes of a pixel that has so many samples of so many bits, without loss, as pictures of cameras have them with the dither of the renderer: what is finer than
/// 10 bits is noise, which nothing makes smaller. (Measured: 
fn lossless(samples: f64, bits: u8) -> f64 {
    let each = if bits < 10 { 2.5 } else { 3.3 + (bits as f64 - 10.0) };
    samples * each / 8.0
}
/// What the files of a folder have.
fn folder_bytes(dir: &Path) -> u64 {
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum()
}
/// Equal up to what a 32-bit number holds.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap_or(0.0), y.as_f64().unwrap_or(0.0));
            (x - y).abs() <= 1e-6 * x.abs().max(1.0)
        }
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y)),
        _ => a == b,
    }
}
fn unescape(s: &str) -> String {
    let (mut out, mut it) = (String::new(), s.chars());
    while let Some(c) = it.next() {
        match c {
            '\\' => match it.next() {
                Some('n') => out.push('\n'),
                Some(x) => out.push(x),
                None => out.push('\\'),
            },
            c => out.push(c),
        }
    }
    out
}
/// How much faster `to` is than `from`, where they are 0.1 % apart: 1001/1000 or 1000/1001.
pub fn faster(from: FrameRate, to: FrameRate) -> Option<(i64, i64)> {
    let (n, d) = (to.num as i64 * from.den as i64, to.den as i64 * from.num as i64);
    [(1001, 1000), (1000, 1001)].into_iter().find(|(a, b)| n * b == d * a)
}
/// What a movie of which every frame is shown once at another rate is, for people and agents.
pub fn every_frame(from: FrameRate, to: FrameRate) -> String {
    let more = faster(from, to).is_some_and(|x| x.0 > x.1);
    format!("the timeline of {from} is delivered at {to}: every frame once, the sound resampled by {}, so that both are 0.1 % {}", if more { "1001/1000" } else { "1000/1001" }, if more { "faster" } else { "slower" })
}
/// Timecode of a timeline frame counted at another rate: the same hours, minutes and seconds, the place inside the second in proportion. Drop
/// frame only where it exists. (frame number at `rate`, drop frame)
pub fn start_timecode(seq: &Sequence, frame: i64, rate: FrameRate) -> Option<(i64, bool)> {
    let drops = |r: FrameRate| r.den == 1001 && r.nominal() % 30 == 0;
    if !(1..=255).contains(&rate.nominal()) {
        return None;
    }
    let drop = seq.drop_frame && drops(seq.rate);
    let n = seq.rate.to_frame(seq.start_tc) + frame;
    if rate == seq.rate {
        return Some((n, drop));
    }
    let to = drop && drops(rate);
    Some((seq.rate.same_timecode(n, drop, rate, to)?, to))
}
pub fn codec_name(c: VideoCodec) -> &'static str {
    use VideoCodec::*;
    match c {
        H264 => "H.264",
        Hevc => "H.265 8 bit",
        Hevc10 => "H.265 10 bit",
        Hevc42210 => "H.265 4:2:2 10 bit",
        Prores422Proxy => "ProRes 422 Proxy",
        Prores422Lt => "ProRes 422 LT",
        Prores422 => "ProRes 422",
        Prores422Hq => "ProRes 422 HQ",
        Prores4444 => "ProRes 4444",
        Prores4444Xq => "ProRes 4444 XQ",
        Av1 => "AV1 8 bit",
        Av1Ten => "AV1 10 bit",
        Vp9 => "VP9 8 bit",
        Vp9Ten => "VP9 10 bit",
        DnxhrLb => "VC-3 LB",
        DnxhrSq => "VC-3 SQ",
        DnxhrHq => "VC-3 HQ",
        DnxhrHqx => "VC-3 HQX",
        Dnxhr444 => "VC-3 444",
        Jpeg2000 => "JPEG 2000",
        Htj2k => "HTJ2K",
    }
}
pub fn animation_name(f: AnimationFormat) -> &'static str {
    match f {
        AnimationFormat::Gif => "GIF",
        AnimationFormat::Apng => "Animated PNG",
        AnimationFormat::Webp => "Animated WebP",
        AnimationFormat::Heics => "HEIC sequence",
    }
}
pub fn audio_name(c: AudioCodec) -> &'static str {
    match c {
        AudioCodec::None => "–",
        AudioCodec::Aac => "AAC",
        AudioCodec::Alac => "Apple Lossless",
        AudioCodec::Pcm16 => "PCM 16 bit",
        AudioCodec::Pcm24 => "PCM 24 bit",
        AudioCodec::Pcm32f => "PCM 32 bit float",
        AudioCodec::Opus => "Opus",
    }
}
pub fn image_name(f: pn_media::ImageFormat) -> &'static str {
    use pn_media::ImageFormat::*;
    match f {
        Png8 => "PNG 8 bit",
        Png16 => "PNG 16 bit",
        Jpeg => "JPEG",
        Heic => "HEIC",
        Tiff8 => "TIFF 8 bit",
        Tiff16 => "TIFF 16 bit",
        Exr => "OpenEXR",
        Dpx10 => "DPX 10 bit",
        Dpx12 => "DPX 12 bit",
        Dpx16 => "DPX 16 bit",
        Cineon => "Cineon",
        J2c => "JPEG 2000",
        Htj2k => "HTJ2K",
    }
}
/// Apple's target data rates at 1920 × 1080, 29.97 fps.
fn prores_mbps(c: VideoCodec) -> Option<f64> {
    use VideoCodec::*;
    Some(match c {
        Prores422Proxy => 45.0,
        Prores422Lt => 102.0,
        Prores422 => 147.0,
        Prores422Hq => 220.0,
        Prores4444 => 330.0,
        Prores4444Xq => 500.0,
        _ => return None,
    })
}

// ------------------------------------------------------------------ jobs of the project
/// Parameters of a preset.
pub fn preset_params(id: &str) -> Option<ParamSet> {
    if let Some(p) = crate::render_presets::get(id) {
        return Some(p.params);
    }
    // those of Pounce are what they are: read out of their text once
    static OURS: std::sync::OnceLock<Vec<(&'static str, Option<ParamSet>)>> = std::sync::OnceLock::new();
    let all = OURS.get_or_init(|| PRESETS.iter().map(|p| (p.id, preset(p.id).and_then(|s| s.to_params(p.ext).ok()))).collect());
    all.iter().find(|p| p.0 == id)?.1.clone()
}
/// Presets of Pounce and one's own.
pub fn preset_ids() -> Vec<String> {
    PRESETS.iter().map(|p| p.id.to_string()).chain(crate::render_presets::shelf().presets.iter().map(|p| p.id.clone())).collect()
}
/// Parameters that a preset decides; the others (file name, place, range, the track of subtitles) belong to the job and survive a change of preset.
pub fn is_preset_param(id: &str) -> bool {
    !matches!(id, "file_name" | "location" | "range" | "title" | "cover" | "collision" | "burn_track" | "matte_of" | "patch" | "patch_at")
}
/// Adopt a preset: everything it decides is set, the rest stays.
pub fn apply_preset(j: &mut RenderJob, id: &str) -> Result<()> {
    let src = preset_params(id).with_context(|| format!("unknown preset '{id}'. Presets: {}", preset_ids().join(", ")))?;
    // burn-ins alone are put over what the job has
    if only(id) == "burn" {
        pn_model::burns::NAMES.iter().for_each(|n| j.params.reset(n));
        j.params.merge(&src);
        return Ok(());
    }
    for d in S().defs.iter().filter(|d| is_preset_param(d.id)) {
        j.params.reset(d.id);
    }
    j.params.merge(&src);
    j.preset = id.into();
    Ok(())
}
/// What a preset is limited to, "" = it decides everything.
pub fn only(id: &str) -> String {
    crate::render_presets::get(id).map_or(String::new(), |p| p.only)
}
/// What a job has without any preset: what a preset decides is as it is when nobody says anything.
pub fn no_preset(j: &mut RenderJob) {
    S().defs.iter().filter(|d| is_preset_param(d.id)).for_each(|d| j.params.reset(d.id));
    j.preset.clear();
}
/// Value that `R` returns a parameter to: what the preset says, else the default.
pub fn preset_value(j: &RenderJob, id: &str) -> ParamSet {
    let mut one = ParamSet::default();
    if is_preset_param(id) {
        if let Some(v) = preset_params(&j.preset).as_ref().and_then(|p| p.find(id).cloned()) {
            if let Some(t) = &v.text {
                one.set_text(id, t);
            } else if let Err(e) = one.set(S(), id, v.v, None) {
                loge!("job", "preset '{}': {e:#}", j.preset);
            }
        }
    }
    one
}
/// The preset a project starts with.
pub const FIRST_PRESET: &str = "youtube_4k";
/// The draft as it is used: with the first preset until one was chosen.
pub fn draft(p: &Project) -> RenderJob {
    as_used(p.draft.clone())
}
/// The same of a draft that is in no project.
pub fn as_used(mut j: RenderJob) -> RenderJob {
    if unchosen(&j) {
        if let Err(e) = apply_preset(&mut j, FIRST_PRESET) {
            loge!("job", "preset '{FIRST_PRESET}': {e:#}");
        }
    }
    j
}
/// No preset was chosen for the draft, and nothing that one decides.
fn unchosen(j: &RenderJob) -> bool {
    j.preset.is_empty() && !j.params.iter().any(|v| is_preset_param(&v.id))
}
/// A number of the draft that a preset decides, without the draft (the interface asks in every frame).
pub fn draft_number(p: &Project, id: &str) -> f32 {
    debug_assert!(is_preset_param(id));
    let of = |j: &RenderJob| j.params.float(S(), id, Time::ZERO);
    if !unchosen(&p.draft) {
        return of(&p.draft);
    }
    static FIRST: std::sync::OnceLock<RenderJob> = std::sync::OnceLock::new();
    of(FIRST.get_or_init(|| draft(&Project::default())))
}
/// The preset of a job (0: the draft), without the job.
pub fn preset_of(p: &Project, id: Id) -> Option<&str> {
    if id == 0 { Some(if unchosen(&p.draft) { FIRST_PRESET } else { &p.draft.preset }) } else { p.queue.iter().find(|j| j.id == id).map(|j| j.preset.as_str()) }
}
/// Two jobs are made the same way: what a preset decides, whatever their place, name and range.
pub fn same_settings(a: &RenderJob, b: &RenderJob) -> bool {
    let all = |j: &RenderJob, id: &str| (j.params.value(S(), id, Time::ZERO), j.params.text(id).to_string());
    S().defs.iter().filter(|d| is_preset_param(d.id)).all(|d| all(a, d.id) == all(b, d.id))
}
/// A job by id; 0 is the draft.
pub fn job(p: &Project, id: Id) -> Option<RenderJob> {
    if id == 0 { Some(draft(p)) } else { p.queue.iter().find(|j| j.id == id).cloned() }
}
pub fn sequence<'a>(p: &'a Project, j: &RenderJob) -> Option<&'a SequenceRef> {
    if j.sequence == 0 { p.active() } else { p.seq(j.sequence) }
}
/// The timeline as it is for a target of the project ("" = as it is seen).
pub fn for_target(p: &Project, s: &SequenceRef, target: &str) -> Result<SequenceRef> {
    if target.is_empty() || s.target == target {
        return Ok(s.clone());
    }
    ensure!(p.target(target).is_some(), "there is no target '{target}' in the project: color_manage op=trim tells them; choose another one");
    Ok(std::sync::Arc::new(Sequence { target: target.into(), ..(**s).clone() }))
}
/// Timeline range [a, b) in frames.
pub fn range(j: &RenderJob, s: &Sequence) -> Result<(i64, i64)> {
    let ((a, _), (b, _)) = pn_model::queue::span(j, s);
    ensure!(s.frame_count() > 0, "timeline '{}' is empty", s.name);
    let tc = |t: Time| s.rate.timecode(s.rate.to_frame_round(t + s.start_tc), s.drop_frame);
    if behind(j, s) {
        bail!("the range of this job, {} to {}, lies behind the end of '{}', {}: give it another one with render(op=set, job, from, to)", tc(a), tc(b), s.name, tc(s.duration()))
    }
    let b = b.min(s.duration().max(Time(1)));
    let (fa, fb) = (s.rate.to_frame(a.max(Time::ZERO)), s.rate.to_frame(b - Time(1)) + 1);
    ensure!(fb > fa, "the render range is empty, {} to {}; {}", tc(a), tc(b), if pn_model::queue::stored(j) { "give from or to" } else { "move the in and out points" });
    Ok((fa, fb))
}
/// Its range lies behind the end of its timeline.
fn behind(j: &RenderJob, s: &Sequence) -> bool {
    pn_model::queue::stored(j) && j.mark_in.is_some_and(|a| s.rate.to_frame(a) >= s.frame_count()) && s.frame_count() > 0
}
/// How many frames of its range a job does not have, because its timeline ends before it.
pub fn cut(j: &RenderJob, s: &Sequence) -> i64 {
    let Some(b) = j.mark_out.filter(|_| pn_model::queue::stored(j)) else { return 0 };
    (s.rate.to_frame(b - Time(1)) + 1 - s.frame_count()).max(0)
}
/// What the timeline of a job is now that it was not when the job got its range, as kinds of `Finding`, with a number of frames: "behind" (nothing is left of
/// the range), "cut" (that many are not there any more), "longer" (the job was the whole, and that many are not in it).
pub fn length(j: &RenderJob, s: &Sequence) -> Option<(&'static str, i64)> {
    if j.photos.is_some() {
        return None;
    }
    let more = s.frame_count() - j.mark_out.map_or(0, |b| s.rate.to_frame(b - Time(1)) + 1);
    match cut(j, s) {
        n if behind(j, s) => Some(("behind", n)),
        n if n > 0 => Some(("cut", n)),
        _ if pn_model::queue::whole(j) && more > 0 => Some(("longer", more)),
        _ => None,
    }
}
/// Where renders go when nothing was chosen; in a sandbox inside of it.
pub fn default_location() -> PathBuf {
    sandbox().unwrap_or_else(home_dir).join("Movies/Pounce")
}
/// Folder of a job.
pub fn location(j: &RenderJob) -> PathBuf {
    let l = j.params.text("location");
    if l.is_empty() { default_location() } else { abs_path(l) }
}
/// Words that a file name may contain in braces.
pub use crate::naming::TOKENS;
/// File name with its words replaced, without extension; "/" = folders inside the place of the job.
pub fn file_stem_of(j: &RenderJob, p: &Project, s: &Sequence) -> String {
    crate::naming::stem(j, p, s)
}
/// Where a job writes.
pub fn output_path(j: &RenderJob, p: &Project, s: &Sequence) -> PathBuf {
    output_path_at(j, p, s, &crate::naming::now())
}
/// The same with the date and the time of `now` (`naming::stem_at`).
pub fn output_path_at(j: &RenderJob, p: &Project, s: &Sequence, now: &str) -> PathBuf {
    let own = || pn_model::places::folder(p, &p.folders.renders).filter(|_| j.params.text("location").is_empty());
    own().unwrap_or_else(|| location(j)).join(format!("{}.{}", crate::naming::stem_at(j, p, s, now), extension(&j.params)))
}
/// The files that a job writes under a path: of OP-Atom the sound that lies beside the pictures too.
pub fn files_at(path: &Path, set: &ExportSettings, seq: &Sequence) -> Vec<PathBuf> {
    let atom = set.kind == Kind::Movie && set.mxf_pattern == crate::export::MxfPattern::OpAtom && set.codec.is_mxf();
    let streams = if atom && set.audio != AudioCodec::None { crate::export::streams::count(seq, set) } else { 0 };
    std::iter::once(path.to_path_buf()).chain((1..=streams).map(|n| pn_media::atom_sound(path, n))).collect()
}
/// Every file that is there and that a job takes the place of when it writes to `path`, as it is now: the movie, every picture of a sequence, every clip of its own,
/// the sound and the subtitles beside it. Whoever is asked whether they may go is told of them, and nothing else is replaced (`Exporter::start_over`).
pub fn replaces(path: &Path, j: &RenderJob, p: &ProjectRef, s: &SequenceRef) -> Vec<(PathBuf, Seen)> {
    let (Ok(set), Ok(range)) = (ExportSettings::from_params(&j.params), range(j, s)) else { return vec![] };
    let one = |to: &Path, range: (i64, i64), seq: &Sequence| -> Vec<PathBuf> {
        let mut v = match set.kind {
            Kind::ImageSequence => {
                let mut v = crate::export::frames_there(to, range);
                v.sort();
                v.into_iter().map(|x| x.1).collect()
            }
            _ => files_at(to, &set, seq),
        };
        v.extend(crate::subtitles::names(seq, &set, to).into_iter().map(|x| x.1));
        v
    };
    let mut all = match set.mode {
        Mode::Individual => {
            let (ext, dir) = (file_ext(&path.to_string_lossy()), path.parent().unwrap_or(Path::new("/")));
            individual::parts(p, s, range, &set, file_stem(&path.to_string_lossy())).iter().flat_map(|q| one(&dir.join(format!("{}.{ext}", q.name)), (0, q.seq.frame_count()), &q.seq)).collect()
        }
        Mode::Single => one(path, range, s),
    };
    if set.kind == Kind::AudioOnly && set.audio_tracks != crate::export::Streams::Main {
        all.extend(crate::export::streams::sounds(p, s, &set).iter().map(|x| crate::export::streams::stem_path(path, &x.0)))
    }
    // (what the project uses nobody can agree to: it is not replaced, and not named)
    let used: std::collections::HashSet<Seen> = p.media.values().flat_map(|m| [&m.path[..], &m.proxy_path]).filter(|f| !f.is_empty()).filter_map(|f| Seen::of(Path::new(f))).collect();
    let mut seen = std::collections::HashSet::new();
    all.into_iter().filter_map(|f| Seen::of(&f).map(|s| (f, s))).filter(|f| !used.contains(&f.1) && seen.insert(f.1)).collect()
}
/// A file that a job would replace: the file itself, or of an image sequence its first, middle or last frame.
pub fn existing(j: &RenderJob, p: &Project, s: &Sequence) -> Option<PathBuf> {
    if j.photos.is_some() {
        return None;
    }
    let path = output_path(j, p, s);
    let set = ExportSettings::from_params(&j.params).ok()?;
    if set.mode == Mode::Individual {
        let dir = path.parent()?;
        let names = individual::parts(p, s, range(j, s).ok()?, &set, file_stem(&path.to_string_lossy())).into_iter().map(|q| dir.join(format!("{}.{}", q.name, extension(&j.params))));
        return names.map(|f| if set.kind == Kind::ImageSequence { frame_path(&f, 0) } else { f }).find(|f| f.exists());
    }
    if set.kind != Kind::ImageSequence {
        return files_at(&path, &set, s).into_iter().find(|f| f.exists());
    }
    let (a, b) = range(j, s).ok()?;
    [a, (a + b) / 2, b - 1].into_iter().map(|n| frame_path(&path, n)).find(|f| f.exists())
}
fn claim(p: &Project, j: &RenderJob) -> Option<crate::export::Claim> {
    // (a job of photos names its files when it runs)
    let s = sequence(p, j).filter(|_| j.photos.is_none())?;
    let set = ExportSettings::from_params(&j.params).ok()?;
    Some(crate::export::Claim::of(&output_path(j, p, s), set.kind, range(j, s).unwrap_or_default()))
}
/// Jobs of the queue that write nothing until somebody starts them again: their last render was cancelled or failed (`Exporter::stopped`).
pub type Stopped<'a> = &'a dyn Fn(Id) -> bool;
/// Another job of the queue that writes what this one writes (one that was cancelled or failed writes nothing).
pub fn same_file<'a>(p: &'a Project, j: &RenderJob, stopped: Stopped) -> Option<&'a RenderJob> {
    let mine = claim(p, j)?;
    p.queue.iter().find(|o| o.id != j.id && !stopped(o.id) && claim(p, o).is_some_and(|c| c.meets(&mine)))
}
/// Jobs of the queue that write what another one writes, with that one.
pub fn clashes(p: &Project, stopped: Stopped) -> std::collections::HashMap<Id, Id> {
    let all: Vec<_> = p.queue.iter().filter_map(|j| Some((j.id, claim(p, j)?))).collect();
    all.iter().filter_map(|(id, c)| Some((*id, all.iter().find(|(o, d)| o != id && !stopped(*o) && c.meets(d))?.0))).collect()
}
/// Gives a job a file name that neither the disk nor another job of the queue has ("{timeline} 2"), and remembers the name that was taken.
pub fn make_unique(p: &Project, j: &mut RenderJob, stopped: Stopped) -> bool {
    let Some(s) = sequence(p, j).filter(|_| j.photos.is_none()).cloned() else { return false };
    let taken = |j: &RenderJob| same_file(p, j, stopped).is_some() || existing(j, p, &s).is_some();
    let Some(was) = taken(j).then(|| output_path(j, p, &s)) else { return false };
    let text = j.params.text("file_name");
    let mut base = if text.is_empty() { "{timeline}".to_string() } else { text.to_string() };
    // a number of ours is replaced, not extended
    if renamed(p, j).is_some() {
        if let Some((b, _)) = base.rsplit_once(' ').filter(|x| x.1.bytes().all(|c| c.is_ascii_digit())) {
            base = b.into();
        }
    }
    let name = file_name(&was.to_string_lossy()).to_string();
    let mut k = j.clone();
    for n in 2..10_000 {
        k.params.set_text("file_name", &format!("{base} {n}"));
        if !taken(&k) {
            k.renamed = renamed(p, j).map_or(name, str::to_string);
            *j = k;
            return true;
        }
    }
    false
}
/// The name that a job would have if it had not been taken.
pub fn renamed<'a>(p: &Project, j: &'a RenderJob) -> Option<&'a str> {
    let s = sequence(p, j).filter(|_| !j.renamed.is_empty() && j.photos.is_none())?;
    let n = file_stem_of(j, p, s);
    let n = n.rsplit('/').next()?.strip_prefix(file_stem(&j.renamed))?.strip_prefix(' ')?;
    (!n.is_empty() && n.bytes().all(|c| c.is_ascii_digit())).then_some(&*j.renamed)
}
/// The same name with a number that no file has yet.
pub fn free_path(p: &Path) -> PathBuf {
    let free = |p: &Path| std::fs::symlink_metadata(p).is_err();
    if free(p) {
        return p.into();
    }
    let s = p.to_string_lossy().into_owned();
    let ext = file_ext(&s);
    let stem = s.strip_suffix(&format!(".{ext}")).unwrap_or(&s).to_string();
    (2..10_000).map(|n| PathBuf::from(format!("{stem} {n}.{ext}"))).find(|p| free(p)).unwrap_or_else(|| PathBuf::from(format!("{stem} {}.{ext}", pn_model::new_uuid())))
}
/// Free bytes on the volume of a path (its nearest existing parent).
pub fn free_space(p: &Path) -> Option<u64> {
    let dir = p.ancestors().find(|a| a.exists())?;
    let out = std::process::Command::new("/bin/df").arg("-k").arg(dir).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines().nth(1)?.split_whitespace().nth(3)?.parse::<u64>().ok().map(|k| k * 1024)
}

// ------------------------------------------------------------------ checks
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Ok,
    Info,
    Warning,
    Error,
}
/// One thing a check found.
#[derive(Clone, Debug, Serialize)]
pub struct Finding {
    /// settings, offline, forbidden, replaced, short, broken, missing, grown, gaps, gamut, loudness, true_peak, space, exists, same, shape, proxies, empty, range, place, stabilisation, mask, lut,
    /// covers (people who are covered, and what nobody has looked at), network, font, colour, effect, keys, compound, sync, heard, seen, ducking, behind, cut, longer, depth, chapters, ocio, rate, size (of an animation, measured); verify, verified: of the file that was written.
    pub kind: &'static str,
    pub level: Level,
    /// For people and agents: what, why, next step.
    pub message: String,
    /// Names of the objects concerned (at most ten).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    /// Places in seconds of the timeline (at most fifty).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub at: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    pub count: usize,
}
impl Finding {
    pub fn new(kind: &'static str, level: Level, message: String) -> Finding {
        Finding { kind, level, message, names: vec![], at: vec![], value: None, limit: None, count: 0 }
    }
}
/// Everything that can be told without decoding: settings, offline media, gaps, shape, existing file, disk space.
/// Chapters that a movie would get and that are not as they are asked for, or would not get though they are there.
/// Burn-ins that the project or its clips have and this job does not take.
fn burns(p: &Project, s: &Sequence, set: &ExportSettings, span: (Time, Time)) -> Vec<Finding> {
    let clips = s.video.iter().flat_map(|t| &t.clips).filter(|c| !c.burn.is_empty()).count();
    if set.burn_project {
        let mut all = crate::burnin::problems_of(&p.burn, p);
        all.extend(s.video.iter().flat_map(|t| &t.clips).flat_map(|c| crate::burnin::problems_of(&c.burn, p)));
        all.sort();
        all.dedup();
        // a watermark of what is rendered: without it nothing is
        let shown = s.video.iter().flat_map(|t| &t.clips).filter(|c| c.enabled && c.start < span.1 && span.0 < c.end());
        let gone: Vec<String> = if set.watermark.trim().is_empty() { std::iter::once(&p.burn).chain(shown.map(|c| &c.burn)).filter_map(crate::burnin::no_mark_of).collect() } else { vec![] };
        return all.into_iter().map(|w| Finding::new("burn", if gone.contains(&w) { Level::Error } else { Level::Warning }, w)).collect();
    }
    if set.kind == Kind::AudioOnly || p.burn.is_empty() && clips == 0 {
        return vec![];
    }
    let who = match (p.burn.is_empty(), clips) {
        (false, 0) => "the project has burn-ins".to_string(),
        (false, n) => format!("the project and {n} clips have burn-ins"),
        (true, n) => format!("{n} clips have burn-ins"),
    };
    vec![Finding::new("burn", Level::Info, format!("{who}, the file will not have them: turn burn_project on"))]
}
fn chapters(s: &Sequence, set: &ExportSettings, (a, b): (Time, Time), tc: &dyn Fn(Time) -> String) -> Vec<Finding> {
    use pn_model::edit::ChapterFault as F;
    let list = pn_model::edit::chapters(s, a, b);
    let holds = set.kind == Kind::Movie || set.kind == Kind::AudioOnly && set.audio_file == pn_media::SoundFormat::M4a;
    if !holds || list.is_empty() {
        return vec![];
    }
    if !set.chapters {
        let marked = s.markers.iter().any(|m| m.chapter.is_some() && !m.off);
        let mut f = Finding::new("chapters", Level::Info, format!("the timeline has {} chapters, the file will not have them: turn chapters on", list.len()));
        f.count = list.len();
        return if marked { vec![f] } else { vec![] };
    }
    let mut out = vec![];
    for (kind, why) in [(F::Close, "are shorter than ten seconds: video sites want longer ones"), (F::Untitled, "have no title: they are left out")] {
        let bad: Vec<_> = pn_model::edit::chapter_faults(&list, a, pn_model::edit::CHAPTER_MIN).into_iter().filter(|f| f.0 == kind).filter_map(|f| list.iter().find(|c| Some(c.marker) == f.1)).collect();
        if !bad.is_empty() {
            let all = bad.iter().take(10).map(|c| format!("'{}' at {}", c.title, tc(c.t))).collect::<Vec<_>>();
            let mut f = Finding::new("chapters", Level::Warning, format!("chapters that {why}: {}; marker(op=set, title or at)", all.join(", ")));
            (f.count, f.names) = (bad.len(), bad.iter().take(10).map(|c| c.title.clone()).collect());
            f.at = bad.iter().take(50).map(|c| c.t.secs()).collect();
            out.push(f);
        }
    }
    out
}
/// What a constant rate is in a movie, for people and agents.
pub fn constant_rate(mbps: f64) -> String {
    format!("in MP4 and MOV a constant rate is a cap: no passage is to take more than {mbps} Mb/s (with a buffer of {} s), flat ones take less, because these files hold no stuffing (ISO/IEC 14496-15)", pn_media::AHEAD)
}
/// What becomes of `best_quality` beside a constant rate (`ExportSettings::rate_first`).
pub const RATE_FIRST: &str = "best_quality has no effect with rate_control=constant: the rate is kept, and an encoder that looks ahead for quality does not keep it; rate_control=variable lets it";
/// Why a movie of two passes is not begun.
pub fn one_pass(codec: &str, why: &str) -> String {
    format!("the encoder of this Mac does not take two passes of {codec} with these settings ({why}); turn two_passes off, or choose another codec")
}
/// What the encoder of this Mac says of two passes, where a job asks for them; with `wait` it is asked now (nothing is encoded), else by another thread.
pub fn passes(s: &Sequence, set: &ExportSettings, wait: bool) -> Option<Finding> {
    if set.kind != Kind::Movie || !set.passes_twice() {
        return None;
    }
    use pn_media::TwoPasses;
    let name = codec_name(set.codec);
    match pn_media::two_passes(&set.asked(s), wait) {
        TwoPasses::Takes => None,
        TwoPasses::Refuses(why) => {
            let mut f = Finding::new("two_passes", Level::Error, one_pass(name, &why));
            f.names = vec![name.into()];
            Some(f)
        }
        TwoPasses::NotAsked(why) if wait => Some(Finding::new("two_passes", Level::Info, format!("whether the encoder of this Mac takes two passes of {name} is not known: {why}"))),
        TwoPasses::NotAsked(_) => None,
    }
}
/// A movie at a rate 0.1 % beside that of its timeline: how it is made, and the other way.
fn rates(s: &Sequence, set: &ExportSettings) -> Option<Finding> {
    let to = set.rate.filter(|_| set.kind == Kind::Movie)?;
    let (n, d) = faster(s.rate, to)?;
    let frames = set.pace(s).is_some();
    let said = if frames {
        every_frame(s.rate, to)
    } else {
        format!("the timeline has {} frames a second and this job {to}: one of a thousand frames {}; values={{rate_change: frames}} shows every frame once, with the sound 0.1 % {}", s.rate, if n > d { "comes twice" } else { "is left out" }, if n > d { "faster" } else { "slower" })
    };
    let mut f = Finding::new("rate", if frames { Level::Info } else { Level::Warning }, said);
    f.names = vec![s.rate.to_string(), to.to_string()];
    // (the length of the movie against that of the timeline)
    f.value = Some(if frames { d as f64 / n as f64 } else { 1.0 });
    Some(f)
}
pub fn quick_check(p: &Project, j: &RenderJob, stopped: Stopped) -> Vec<Finding> {
    let mut out = vec![];
    let Some(s) = sequence(p, j) else {
        return vec![Finding::new("empty", Level::Error, "there is no timeline to render; create one".into())];
    };
    // (what keeps photos from being written is asked by whoever writes them)
    if j.photos.is_some() {
        return out;
    }
    let set = match ExportSettings::from_params(&j.params) {
        Ok(x) => x,
        Err(e) => return vec![Finding::new("settings", Level::Error, format!("{e:#}"))],
    };
    for m in crate::burnin::own_words(&set, p).problems(s, extension(&j.params)) {
        out.push(Finding::new("settings", Level::Error, m));
    }
    out.extend(passes(s, &set, false));
    out.extend(rates(s, &set));
    if set.capped() {
        let mut f = Finding::new("constant_rate", Level::Info, constant_rate(set.bitrate_mbps));
        f.names = vec![format!("{} Mb/s", set.bitrate_mbps)];
        out.push(f);
    }
    if set.best_quality && set.rate_first() {
        out.push(Finding::new("best_quality", Level::Warning, RATE_FIRST.into()));
    }
    if let Some(s) = sequence(p, j) {
        if let Err(e) = pn_model::roles::there(s, &set.roles) {
            out.push(Finding::new("settings", Level::Error, format!("roles: {e:#}")));
        }
    }
    if !set.grade_version.is_empty() && crate::versions::count(p, &set.grade_version) == 0 {
        out.push(Finding::new("settings", Level::Warning, format!("grade_version: no clip and no group has a version '{}': everything is rendered as it is", set.grade_version)));
    }
    let words = crate::naming::unknown(j.params.text("file_name"), p);
    if !words.is_empty() {
        let mut f = Finding::new("name", Level::Warning, format!("{} in the file name stands for nothing; use {}", words.iter().map(|w| format!("{{{w}}}")).collect::<Vec<_>>().join(", "), TOKENS.join(", ")));
        f.names = words;
        out.push(f);
    }
    let (fa, fb) = match range(j, s) {
        Ok(r) => r,
        Err(e) => {
            out.push(Finding::new(if behind(j, s) { "behind" } else { "empty" }, Level::Error, format!("{e:#}")));
            return out;
        }
    };
    let (a, b) = (s.rate.from_frame(fa), s.rate.from_frame(fb));
    let tc = |t: Time| s.rate.timecode(s.rate.to_frame_round(t + s.start_tc), s.drop_frame);
    if let Some((kind, n)) = length(j, s) {
        let (now, end) = (tc(s.duration()), tc(j.mark_out.unwrap_or_default()));
        let said = match kind {
            "cut" => format!("'{}' ends at {now} now and this job goes to {end}: {n} frames of it are not there; render(op=set, job=job:{}, to=...) gives it another end", s.name, j.id),
            _ => format!("this job is the whole of '{}' as it was when it was added, to {end}: {n} frames behind that are not in it; render(op=set, job=job:{}, values={{range: all}}) takes the whole range as it is now", s.name, j.id),
        };
        let mut f = Finding::new(kind, Level::Warning, said);
        f.count = n as _;
        out.push(f)
    }
    out.extend(crate::uncovered::findings(p, s, &set, (fa, fb)));
    // also inside of compounds, and each file is opened once
    out.extend(crate::reached::findings(&gone(p, s, &set, (a, b))));
    out.extend(crate::reached::changed(p, s, a, b, set.kind != Kind::AudioOnly));
    if set.kind != Kind::AudioOnly {
        out.extend(crate::reached::sequences(p, s, a, b, set.damaged == crate::damage::Damaged::Conceal));
    }
    let mut proxied = 0;
    if set.use_proxies {
        let mut ids = std::collections::BTreeSet::new();
        crate::reached::used(p, s, a, b, &mut |u| {
            let has = p.media.get(&u.clip.media).is_some_and(|m| !m.proxy_path.is_empty() && !m.proxy_of_another());
            proxied += has as usize;
            if has && u.video {
                ids.insert(u.clip.media);
            }
        });
        for m in ids.iter().filter_map(|i| p.media.get(i)) {
            let why = match crate::proxies::state(m) {
                crate::proxies::State::Missing { .. } => "nothing lies there".to_string(),
                crate::proxies::State::Wrong { why, .. } => why,
                _ => continue,
            };
            {
                let mut f = Finding::new("proxies", Level::Error, format!("the proxy of '{}' (media:{}) cannot be used, {why}: {}; media_proxy(op=remove or generate), or turn 'Use proxies' off", m.name, m.id, m.proxy_path));
                (f.count, f.names) = (1, vec![m.name.clone()]);
                out.push(f);
            }
        }
    }
    if proxied > 0 {
        let mut f = Finding::new("proxies", Level::Warning, format!("{proxied} clips will be rendered from proxies; turn 'Use proxies' off for full quality"));
        f.count = proxied;
        out.push(f);
    }
    out.extend(chapters(s, &set, (a, b), &tc));
    out.extend(burns(p, s, &set, (a, b)));
    if set.kind != Kind::AudioOnly {
        let g = gaps(s, a, b);
        if !g.is_empty() && set.alpha == Alpha::None && set.mode == Mode::Single {
            let secs: f64 = g.iter().map(|x| (x.1 - x.0).secs()).sum();
            let mut f = Finding::new("gaps", Level::Warning, format!("{} gaps without a picture, {secs:.2} s of black in all, the first at {}", g.len(), s.rate.timecode(s.rate.to_frame_round(g[0].0 + s.start_tc), s.drop_frame)));
            f.count = g.len();
            f.at = g.iter().take(50).map(|x| x.0.secs()).collect();
            f.value = Some(secs);
            out.push(f);
        }
        // graded for one range, written for the other: the tone curve does it, nobody has looked at it
        let hdr = |id: &str| matches!(pn_color::space(id).tf, pn_color::Transfer::Pq | pn_color::Transfer::Hlg);
        let own = set.color(p, s);
        if !set.color_space.is_empty() && !set.raw && hdr(&set.color_space) != hdr(&own.output) {
            let up = hdr(&set.color_space);
            let (peak, was) = (set.peak(p, s), own.peak_nits);
            let name = |id: &str| pn_color::find_space(id).map_or_else(|| id.to_string(), |s| s.name.to_string());
            let what = if up { "look at it on an HDR display, or grade with the project's output set to HDR" } else { "look at the result" };
            let mut f = Finding::new("range", if up { Level::Warning } else { Level::Info }, format!("the project is graded for {} at {was:.0} nits and this job writes {} at {peak:.0} nits: {what}", name(&own.output), name(&set.color_space)));
            f.names = vec![name(&own.output), name(&set.color_space)];
            f.value = Some(peak as f64);
            f.limit = Some(was as f64);
            out.push(f);
        }
        // HDR curves have their steps where the eye sees them: 8 bit are too few
        let space = set.space(p, s);
        if hdr(&space) && !set.raw {
            let (eight, name) = match set.kind {
                Kind::Movie => (matches!(set.codec, VideoCodec::H264 | VideoCodec::Hevc | VideoCodec::Av1 | VideoCodec::Vp9), codec_name(set.codec)),
                Kind::ImageSequence | Kind::Still => (matches!(set.image_format, pn_media::ImageFormat::Png8 | pn_media::ImageFormat::Tiff8 | pn_media::ImageFormat::Jpeg), image_name(set.image_format)),
                _ => (false, ""),
            };
            if eight {
                let of = pn_color::find_space(&space).map_or_else(|| space.clone(), |s| s.name.to_string());
                let own = if set.color_space.is_empty() { " (the output of its timeline: values={color_space: rec709} gives the job its own)" } else { "" };
                let mut f = Finding::new("depth", Level::Warning, format!("{of} in {name} has 8 bit, which shows bands: choose a codec with 10 bit{own}"));
                f.names = vec![of, name.into()];
                out.push(f);
            }
        }
        let (w, h) = set.frame_size(s);
        let (x, y) = (w as f64 / h.max(1) as f64, s.width as f64 / s.height.max(1) as f64);
        if (x / y - 1.0).abs() > 0.005 {
            let how = match set.fit {
                Fit::Fit => "bars are added",
                Fit::Fill => "the edges are cut off",
                Fit::Stretch => "the picture is stretched",
                Fit::Inside => "the frame follows the timeline",
            };
            out.push(Finding::new("shape", Level::Info, format!("{w} × {h} has another shape than the timeline ({} × {}): {how}", s.width, s.height)));
        }
    }
    let mut needs = crate::needs::findings(p, s, a, b, set.kind != Kind::AudioOnly, set.color_space.is_empty());
    if set.refuse_missing {
        crate::needs::refuse(&mut needs)
    }
    out.extend(needs);
    let path = output_path(j, p, s);
    if let Some(why) = no_place(&path) {
        out.push(Finding::new("place", Level::Error, why));
    }
    if let Some(o) = same_file(p, j, stopped) {
        let n = if o.name.is_empty() { file_name(&path.to_string_lossy()).to_string() } else { o.name.clone() };
        let mut f = Finding::new("same", Level::Warning, format!("'{n}' (job:{}) writes the same file; change the name of one of them", o.id));
        f.names = vec![n];
        out.push(f);
    }
    if let Some(there) = existing(j, p, s) {
        out.push(Finding::new("exists", Level::Warning, format!("{} exists already; replace it, or change the name", there.display())));
    }
    let need = set.estimate(s, (b - a).secs());
    if let Some(free) = free_space(&path) {
        if free < need + (1 << 30) {
            let mut f = Finding::new("space", if free < need { Level::Error } else { Level::Warning }, format!("about {} needed, {} free on the volume; choose another place or free some", bytes(need), bytes(free)));
            f.value = Some(need as f64);
            f.limit = Some(free as f64);
            out.push(f);
        }
    }
    out
}
/// Media that a render needs and that cannot be read: of sound alone the sound, of one track or bus what is in it.
pub fn gone(p: &Project, s: &Sequence, set: &ExportSettings, (a, b): (Time, Time)) -> Vec<crate::reached::Gone> {
    if let Ok(roles) = pn_model::roles::there(s, &set.roles).map_err(drop).and_then(|r| if r.is_empty() { Err(()) } else { Ok(r) }) {
        let only = pn_model::roles::only(p, s, &roles);
        return gone(p, &only, &ExportSettings { roles: String::new(), ..set.clone() }, (a, b));
    }
    if set.kind != Kind::AudioOnly {
        return crate::reached::Reach::default().gone(p, s, a, b);
    }
    let mut q = Sequence { video: vec![], subs: vec![], ..s.clone() };
    if let Some(what) = alone::parse(&set.audio_of).filter(|w| *w != alone::Of::Main) {
        alone::solo(&mut q, what);
        // what is not heard at all need not be there
        let (heard, ears) = (Heard::of(&q), |id: Id, p: &ParamSet, fx: &[pn_model::Effect]| duck::heard_by(s, id, p).into_iter().chain(duck::heard_by_fx(s, id, fx)).collect::<Vec<_>>());
        let keys: Vec<usize> = q.audio.iter().filter(|t| heard.sounds(t.id)).flat_map(|t| ears(t.id, &t.audio, &t.afx)).chain(q.buses.iter().filter(|b| heard.sounds(b.id)).flat_map(|b| ears(b.id, &b.audio, &b.afx))).collect();
        for i in 0..q.audio.len() {
            let t = &mut q.audio[i];
            let needed = heard.sounds(t.id) || keys.contains(&i) && !t.muted;
            let t = std::sync::Arc::make_mut(t);
            (t.muted, t.solo) = (!needed, false);
        }
    }
    crate::reached::Reach::default().gone(p, &q, a, b)
}
/// Why nothing can be written there: no folder, and none can be made.
pub fn no_place(path: &Path) -> Option<String> {
    let dir = path.parent()?;
    let there = dir.ancestors().find(|d| d.exists()).unwrap_or(Path::new("/"));
    let ok = there.is_dir() && sys::may_write(there);
    (!ok).then(|| if there == dir { format!("{} cannot be written to; choose another folder", dir.display()) } else { format!("the folder {} does not exist and cannot be made in {}; choose another folder", dir.display(), there.display()) })
}
/// What only decoding tells: sampled pictures whose values leave the output range, frames that cannot be decoded, loudness and true peak of
/// the mix against the job's target.
/// Frames that `deep_check` decodes: one per second, the middle of every clip, at most 120.
pub fn sampled(s: &Sequence, (fa, fb): (i64, i64)) -> Vec<i64> {
    let step = ((fb - fa) / 120).max(s.rate.to_frame(Time::SECOND)).max(1);
    let mut at: Vec<i64> = (0..).map(|k| fa + step / 2 + k * step).take_while(|f| *f < fb).collect();
    at.extend(s.video.iter().flat_map(|t| t.clips.iter()).map(|c| s.rate.to_frame(c.start + c.dur / 2)).filter(|f| (fa..fb).contains(f)));
    at.sort();
    at.dedup();
    if at.len() > 120 {
        let k = at.len() as f64 / 120.0;
        at = (0..120).map(|i| at[(i as f64 * k) as usize]).collect();
    }
    at
}
pub fn deep_check(
    e: &crate::Engine,
    p: &ProjectRef,
    j: &RenderJob,
    progress: &dyn Fn(f64, &str),
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<Finding>> {
    use pn_render::scopes::{AnalyzeOpts, Source, measure};
    use pn_render::{Plan, RenderOpts, Renderer};
    let mut out = vec![];
    // what is wrong with the job itself is found without decoding (`quick_check`)
    let Some(s) = sequence(p, j).cloned() else { return Ok(out) };
    let Ok(set) = ExportSettings::from_params(&j.params) else { return Ok(out) };
    let Ok(one) = alone::of(p, &s, &set.audio_of) else { return Ok(out) };
    let (p, s) = crate::versions::named(&one.0, &one.1, &set.grade_version);
    let Ok((p, s)) = crate::versions::of_roles(&p, &s, &set.roles) else { return Ok(out) };
    let p = &p;
    let Ok((fa, fb)) = range(j, &s) else { return Ok(out) };
    let pictures = set.kind != Kind::AudioOnly;
    let sound = set.audio != AudioCodec::None && s.audio.iter().any(|t| !t.clips.is_empty());
    let share = if pictures && sound { 0.5 } else { 1.0 };
    if pictures {
        let at = sampled(&s, (fa, fb));
        let (w, h) = crate::Engine::fit_size(&s, 960, 540);
        let o = RenderOpts {
            output: (!set.color_space.is_empty() || !s.output.is_empty()).then(|| set.space(p, &s)),
            peak_nits: Some(set.peak(p, &s)),
            bypass_grades: set.bypass_grades,
            hide_subtitles: !set.burn_subtitles,
            subtitles_of: crate::subtitles::burnt(&s, &set.burn_track).unwrap_or(Some(0)),
            hide_watermark: set.without_watermark,
            key: crate::export::matte_of(&s, &set.matte_of).ok().flatten(),
            ..RenderOpts::new(w, h)
        };
        let (mut worst, mut hit, mut bad, mut hurt, mut late) = (0f32, vec![], vec![], vec![], vec![]);
        let mut said = String::new();
        let damaged = set.damaged;
        let q = &pn_gpu::gpu().background;
        let frames = e.frames.reader(pn_media::Priority::Background);
        for (i, f) in at.iter().enumerate() {
            ensure!(!cancelled(), "cancelled");
            let t = s.rate.from_frame(*f);
            let plan = Plan::build(p, &s, t, &o);
            let set = frames.collect_until(&plan, Some(cancelled));
            ensure!(!cancelled(), "cancelled");
            let lookup = frames.lookup(&set);
            let tex = q.texture(w, h, pn_gpu::fmt::RGBA16F);
            let mut cmd = q.cmd("check");
            let made = Renderer::global().render(&mut cmd, &plan, &lookup, &tex, q).and_then(|i| cmd.commit().wait().map(|_| i));
            let info = match made {
                Ok(i) => i,
                Err(e) => {
                    if bad.is_empty() {
                        said = format!(" ({e:#})")
                    }
                    bad.push(t.secs());
                    continue;
                }
            };
            // also what counts as gone, for which the picture has a red field
            let lacks = e.frames.lacking(&plan, &set);
            if !lacks.is_empty() && lacks.iter().all(|f| f.late()) {
                late.push(t.secs());
            } else if info.complete && !lacks.is_empty() && lacks.iter().all(|f| f.shown) {
                hurt.push(t.secs());
            } else if !info.complete || !lacks.is_empty() {
                if let (true, Some(f)) = (bad.is_empty(), lacks.iter().find(|f| !f.shown)) {
                    said = format!(" ({}: {})", f.fault.word(), f.text)
                }
                bad.push(t.secs());
            } else {
                let st = measure(q, &Source { tex, space: plan.out, rendering: plan.rendering() }, &AnalyzeOpts::default())?;
                let x = st.gamut.below_pct + st.gamut.above_pct;
                // a few pixels of ringing are not a problem
                if x > 0.1 {
                    hit.push((x, t.secs()));
                    worst = worst.max(x);
                }
            }
            progress((i + 1) as f64 / at.len().max(1) as f64 * share, "looking at pictures");
        }
        if !bad.is_empty() {
            let mut f = Finding::new("offline", Level::Error, format!("{} of {} sampled frames cannot be read, the first at {}{said}", bad.len(), at.len(), s.rate.timecode(s.rate.to_frame_round(Time::from_secs(bad[0]) + s.start_tc), s.drop_frame)));
            f.count = bad.len();
            f.at = bad.into_iter().take(50).collect();
            out.push(f);
        }
        if !late.is_empty() {
            let mut f = Finding::new("late", Level::Warning, format!("{} of {} sampled frames could not be looked at: no decoder was available for them", late.len(), at.len()));
            f.count = late.len();
            f.at = late.into_iter().take(50).collect();
            out.push(f);
        }
        if !hurt.is_empty() {
            let (level, then) = if damaged == crate::damage::Damaged::Conceal { (Level::Warning, "another picture stands in for them") } else { (Level::Error, "the render would fail; damaged=conceal delivers it all the same") };
            let mut f = Finding::new("damaged", level, format!("{} of {} sampled frames are damaged, the first at {}: {then}", hurt.len(), at.len(), s.rate.timecode(s.rate.to_frame_round(Time::from_secs(hurt[0]) + s.start_tc), s.drop_frame)));
            f.count = hurt.len();
            f.at = hurt.into_iter().take(50).collect();
            out.push(f);
        }
        if !hit.is_empty() {
            hit.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut f = Finding::new("gamut", Level::Warning, format!("{} of {} sampled frames have values outside the output range, up to {worst:.1} % of a picture, the worst at {}; a soft clip or the highlights of the grade bring them back", hit.len(), at.len(), s.rate.timecode(s.rate.to_frame_round(Time::from_secs(hit[0].1) + s.start_tc), s.drop_frame)));
            f.count = hit.len();
            f.value = Some(worst as f64);
            f.at = hit.iter().take(50).map(|x| x.1).collect();
            out.push(f);
        }
    }
    if set.kind == Kind::Animation {
        if let Some((bytes, n)) = crate::export::animation::measured(e, p, &s, (fa, fb), &set, cancelled)? {
            let mut f = Finding::new("size", Level::Info, format!("the file comes to about {}, as {n} places of it say", self::bytes(bytes)));
            (f.value, f.count) = (Some(bytes as f64), n as usize);
            out.push(f);
        }
    }
    let units = if sound { crate::plugins::missing(p, &s, set.audio_tracks != crate::export::Streams::Main) } else { vec![] };
    if !units.is_empty() {
        let mut f = Finding::new("plugin", Level::Error, crate::plugins::words(&units));
        f.count = units.len();
        f.names = units.iter().take(10).map(|x| x.0.clone()).collect();
        out.push(f);
    }
    let gone = if sound { pn_audio::offline::missing_media(p, &s, set.sample_rate, crate::export::samples(&s, (fa, fb), set.sample_rate), &*e.sound.assets) } else { vec![] };
    if !gone.is_empty() {
        let mut f = Finding::new("offline", Level::Error, crate::export::unheard(p, &gone));
        f.count = gone.len();
        f.names = gone.iter().take(10).filter_map(|i| p.media.get(i)).map(|m| m.name.clone()).collect();
        out.push(f);
    } else if sound {
        let r = (s.rate.from_frame(fa), s.rate.from_frame(fb));
        let rep = match crate::loudness::measure_as(&e.sound.assets, p, &s, r, set.heard(&s).sound_format() == ChannelFormat::Mono, &|x| progress(1.0 - share + x * share, "listening to the mix"), cancelled) {
            Ok(r) => r,
            Err(e) if cancelled() => return Err(e),
            Err(e) => {
                out.push(Finding::new("broken", Level::Error, format!("the mix cannot be measured: {e:#}")));
                return Ok(out);
            }
        };
        let (mut m, lim) = (rep.measure, set.true_peak);
        // what is delivered with all its channels is measured with all of them
        if set.heard(&s).sound_format().pairs() > 1
            && let Some(b) = crate::loudness::measure_bed(&e.sound.assets, p, &s, r, &|_| {}, cancelled)?
        {
            m = b.all;
        }
        let want = num(&j.params, "loudness_lufs") as f64;
        let l = m.loudness.integrated as f64;
        if l > pn_audio::loudness::SILENCE as f64 {
            let d = l - want;
            let level = if set.loudness_lufs.is_some() || d.abs() <= 0.5 { Level::Ok } else if d.abs() <= 2.0 { Level::Info } else { Level::Warning };
            let how = if set.loudness_lufs.is_some() { "; it is normalised while rendering".to_string() } else { format!("; normalise the main output or the job to bring it to {want:.1}") };
            let mut f = Finding::new("loudness", level, format!("integrated loudness {l:.1} LUFS, target {want:.1}{}", if level == Level::Ok && set.loudness_lufs.is_none() { String::new() } else { how }));
            f.value = Some(l);
            f.limit = Some(want);
            out.push(f);
        } else {
            out.push(Finding::new("loudness", Level::Info, "the mix is silent in this range".into()));
        }
        if m.true_peak as f64 > lim && set.loudness_lufs.is_none() {
            let at: Vec<f64> = rep.history.overs(lim as f32);
            let mut f = Finding::new("true_peak", Level::Warning, format!("true peak {:.1} dBTP is above {lim:.1} at {} places; switch the main limiter on", m.true_peak, at.len()));
            f.value = Some(m.true_peak as f64);
            f.limit = Some(lim);
            f.count = at.len();
            f.at = at.into_iter().take(50).collect();
            out.push(f);
        }
    }
    Ok(out)
}
/// Parts of [a, b) where no enabled video clip is.
pub fn gaps(s: &Sequence, a: Time, b: Time) -> Vec<(Time, Time)> {
    let solo = s.video.iter().any(|t| t.solo);
    let mut v: Vec<(Time, Time)> = s
        .video
        .iter()
        .filter(|t| !t.muted && (!solo || t.solo))
        .flat_map(|t| t.clips.iter())
        .filter(|c| c.enabled && c.end() > a && c.start < b)
        .map(|c| (c.start.max(a), c.end().min(b)))
        .collect();
    v.sort();
    let (mut at, mut out) = (a, vec![]);
    for (x, y) in v {
        if x > at {
            out.push((at, x));
        }
        at = at.max(y);
    }
    if at < b {
        out.push((at, b));
    }
    out
}
/// "2.1 GB"
pub fn bytes(n: u64) -> String {
    let f = n as f64;
    if f >= 1e12 {
        format!("{:.2} TB", f / 1e12)
    } else if f >= 1e9 {
        format!("{:.1} GB", f / 1e9)
    } else if f >= 1e6 {
        format!("{:.0} MB", f / 1e6)
    } else {
        format!("{:.0} kB", f / 1e3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// docs/FORMATS.md, timeline and delivery sizes.
    const SIZES: &[(u32, u32)] = &[
        (1280, 720), (1920, 1080), (2048, 1080), (2048, 1152), (2560, 1440), (2688, 1512), (2720, 1530), (3840, 2160), (4096, 2160), (3840, 1600), (4096, 1716), (3840, 2880), (5120, 2880),
        (5120, 2700), (5312, 2988), (5760, 3240), (6144, 3456), (7680, 4320), (8192, 4320), (1080, 1920), (2160, 3840), (1512, 2688), (1080, 1350), (1080, 1080), (2160, 2160), (1920, 1920),
    ];
    #[test]
    fn params_and_settings_are_the_same_thing() {
        for p in PRESETS {
            let s = preset(p.id).unwrap_or_else(|| panic!("{}", p.id));
            let params = s.to_params(p.ext).unwrap_or_else(|e| panic!("{}: {e:#}", p.id));
            let back = ExportSettings::from_params(&params).unwrap();
            assert_eq!(serde_json::to_value(&s).unwrap(), serde_json::to_value(&back).unwrap(), "{}", p.id);
            assert_eq!(extension(&params), p.ext, "{}", p.id);
        }
    }
    /// B-10: nothing that is asked for is changed without a word.
    #[test]
    fn settings_are_kept_or_refused() {
        let d = ExportSettings::default;
        let t = |k: &str, v: &str| (k.to_string(), v.to_string());
        for s in [
            ExportSettings { sample_rate: 22050, ..d() },
            ExportSettings { sample_rate: 192000, ..d() },
            ExportSettings { rate: Some(FrameRate::new(25, 2)), ..d() },
            ExportSettings { gop_secs: 20.0, ..d() },
            ExportSettings { gop_secs: 0.0, ..d() },
            ExportSettings { loudness_lufs: Some(-60.0), ..d() },
            ExportSettings { quality: 0.333, ..d() },
            ExportSettings { bitrate_mbps: 68.125, ..d() },
            ExportSettings { kind: Kind::ImageSequence, width: 1921, height: 1081, ..d() },
            ExportSettings { metadata: vec![t("comment", "a = b\nsecond \\ line"), t("title", "T"), t("artist", "")], ..d() },
        ] {
            let p = s.to_params("mov").unwrap_or_else(|e| panic!("{e:#}"));
            let b = ExportSettings::from_params(&p).unwrap();
            let mut want = s.clone();
            want.metadata.sort_by_key(|m| m.0 != "title");
            let (x, y) = (serde_json::to_value(want).unwrap(), serde_json::to_value(b).unwrap());
            for (k, v) in x.as_object().unwrap() {
                assert!(same(v, &y[k]), "{k}: {v} became {}", y[k]);
            }
        }
        for (s, words) in [
            (ExportSettings { sample_rate: 11025, ..d() }, "sample_rate"),
            (ExportSettings { rate: Some(FrameRate::new(17, 1)), ..d() }, "rate"),
            (ExportSettings { audio_bitrate_kbps: 24, ..d() }, "audio_bitrate_kbps 24"),
            (ExportSettings { loudness_lufs: Some(-61.0), ..d() }, "from -60 to 0"),
            (ExportSettings { gop_secs: 61.0, ..d() }, "gop_secs"),
            (ExportSettings { width: 20000, ..d() }, "width 20000"),
            (ExportSettings { quality: 1.5, ..d() }, "from 0 to 1"),
            (ExportSettings { audio_channels: 5, ..d() }, "audio_channels 5"),
            (ExportSettings { raw: true, ..d() }, "raw"),
            (ExportSettings { metadata: vec![t("a=b", "x")], ..d() }, "a=b"),
        ] {
            let e = format!("{:#}", s.to_params("mov").expect_err(words));
            assert!(e.contains(words), "{words}: {e}");
        }
    }
    /// Every value that a parameter takes survives the way to the settings and back.
    #[test]
    fn every_parameter_round_trips() {
        for d in S().defs.iter().filter(|d| !matches!(d.id, "file_name" | "location" | "range" | "color_space" | "title" | "metadata" | "collision") && d.ty != ParamType::Str) {
            let values: Vec<Value> = match d.ty {
                ParamType::Choice => d.choices.iter().map(|c| json!(c)).collect(),
                ParamType::Bool => vec![json!(false), json!(true)],
                ParamType::Vec2 => vec![json!([0, 0]), json!([1920, 1080]), json!([d.max, d.max]), json!([0, 721]), json!([333, 0])],
                ParamType::Int => [d.min, d.max, ((d.min + d.max) / 2.0).round(), d.min + 1.0].iter().map(|v| json!(*v as i64)).collect(),
                _ => [d.min, d.max, (d.min + d.max) / 2.0, d.min + (d.max - d.min) * 0.137].iter().map(|v| json!(v)).collect(),
            };
            for v in values {
                let mut p = ParamSet::default();
                p.set_json(S(), d.id, &v, None).unwrap();
                if d.id == "loudness_lufs" {
                    p.set_json(S(), "loudness_on", &json!(true), None).unwrap();
                }
                let s = ExportSettings::from_params(&p).unwrap_or_else(|e| panic!("{} {v}: {e:#}", d.id));
                let q = s.to_params(extension(&p)).unwrap_or_else(|e| panic!("{} {v}: {e:#}", d.id));
                let (x, y) = (serde_json::to_value(&s).unwrap(), serde_json::to_value(ExportSettings::from_params(&q).unwrap()).unwrap());
                for (k, a) in x.as_object().unwrap() {
                    assert!(same(a, &y[k]), "{} {v}: {k} {a} became {}", d.id, y[k]);
                }
            }
        }
    }
    /// Output names are unique by themselves, against files and other jobs; a number replaces a number.
    #[test]
    fn names_are_unique() {
        let dir = std::env::temp_dir().join(format!("pn-unique-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project::default();
        let s = Sequence { id: 9, name: "Trip".into(), ..Default::default() };
        p.sequences.insert(9, std::sync::Arc::new(s));
        p.active_sequence = 9;
        let add = |p: &mut Project, id: Id| {
            let mut j = draft(p);
            j.id = id;
            j.params.set_text("location", &dir.to_string_lossy());
            let changed = make_unique(p, &mut j, &|_| false);
            p.queue.push(j);
            changed
        };
        assert!(!add(&mut p, 1));
        assert!(add(&mut p, 2));
        // a file on disk has the next number
        std::fs::write(dir.join("Trip 3.mp4"), b"x").unwrap();
        assert!(add(&mut p, 3));
        let name = |p: &Project, i: usize| file_stem_of(&p.queue[i], p, &p.sequences[&9]);
        assert_eq!([name(&p, 0), name(&p, 1), name(&p, 2)], ["Trip", "Trip 2", "Trip 4"]);
        assert_eq!((renamed(&p, &p.queue[0]), renamed(&p, &p.queue[2])), (None, Some("Trip.mp4")));
        // a copy of a numbered job: the number changes, "Trip 2 2" does not exist
        let mut c = p.queue[1].clone();
        c.id = 4;
        assert!(make_unique(&p, &mut c, &|_| false) && c.params.text("file_name") == "{timeline} 5" && renamed(&p, &c) == Some("Trip.mp4"));
        // typed over: nothing to say any more; typed into another job's name: said
        c.params.set_text("file_name", "Trip 2");
        assert_eq!(same_file(&p, &c, &|_| false).map(|j| j.id), Some(2));
        // one whose render was cancelled writes nothing until it is started again: it writes no file of another, and its name is free (0.18.0 said that it did,
        // also after the program was opened again)
        let cancelled = |id: Id| id == 2;
        assert!(same_file(&p, &c, &cancelled).is_none(), "a cancelled job writes the same file");
        let mut q = p.clone();
        q.queue.push(c.clone());
        assert_eq!((clashes(&q, &|_| false).get(&4), clashes(&q, &|_| false).get(&2)), (Some(&2), Some(&4)));
        // (the cancelled one is told of the other, which it meets when it is started again)
        assert_eq!((clashes(&q, &cancelled).get(&4), clashes(&q, &cancelled).get(&2)), (None, Some(&4)), "a cancelled job writes the same file");
        let mut d = p.queue[1].clone();
        d.id = 5;
        assert!(!make_unique(&p, &mut d, &cancelled) && d.params.text("file_name") == "{timeline} 2", "the name of a cancelled job is not free");
        c.params.set_text("file_name", "Other");
        assert!(renamed(&p, &c).is_none() && same_file(&p, &c, &|_| false).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// P-5: an automatic peak is that of the display the output is made for, and a change of range is said.
    #[test]
    fn automatic_peak() {
        let mut p = Project::default();
        let set = |space: &str, peak: f32| ExportSettings { color_space: space.into(), peak_nits: peak, ..Default::default() };
        // SDR project (100 nits)
        assert_eq!([set("", 0.0), set("pq", 0.0), set("hlg", 0.0), set("rec709", 0.0), set("pq", 600.0)].map(|s| s.peak(&p, &Sequence::default())), [100.0, 1000.0, 1000.0, 100.0, 600.0]);
        // graded for a display of 4000 nits: HDR outputs follow the grade, SDR ones do not
        p.color.output = "pq".into();
        p.color.peak_nits = 4000.0;
        assert_eq!([set("", 0.0), set("pq", 0.0), set("hlg", 0.0), set("rec709", 0.0)].map(|s| s.peak(&p, &Sequence::default())), [4000.0, 4000.0, 4000.0, 100.0]);
        p.color = Default::default();
        let mut s = Sequence { id: 9, ..Default::default() };
        s.video = vec![std::sync::Arc::new(Track { clips: vec![std::sync::Arc::new(Clip { id: 1, kind: ClipKind::Title, dur: Time::SECOND * 4, ..Default::default() })], ..Default::default() })];
        p.sequences.insert(9, std::sync::Arc::new(s));
        p.active_sequence = 9;
        let p = std::sync::Arc::new(p);
        let found = |space: &str| {
            let mut j = draft(&p);
            j.params = set(space, 0.0).to_params("mov").unwrap();
            quick_check(&p, &j, &|_| false).into_iter().find(|f| f.kind == "range")
        };
        let f = found("hlg").unwrap();
        assert!(f.level == Level::Warning && f.message.contains("1000 nits") && f.message.contains("100 nits"), "{}", f.message);
        assert!(found("").is_none() && found("display-p3").is_none());
    }
    /// B-13: the same label at another rate, drop frame only where it exists.
    #[test]
    fn timecode_at_another_rate() {
        let r = |n, d| FrameRate::new(n, d);
        let seq = |rate: FrameRate, tc: &str, drop: bool| Sequence { rate, drop_frame: drop, start_tc: rate.from_frame(rate.parse_timecode(tc).unwrap().0), ..Default::default() };
        let label = |s: &Sequence, f: i64, to: FrameRate| start_timecode(s, f, to).map(|(n, d)| to.timecode(n, d)).unwrap();
        let s = seq(r(25, 1), "01:00:00:00", false);
        assert_eq!(label(&s, 0, r(50, 1)), "01:00:00:00");
        assert_eq!(label(&s, 12, r(50, 1)), "01:00:00:24");
        assert_eq!(label(&s, 0, r(24000, 1001)), "01:00:00:00");
        let s = seq(r(30000, 1001), "00:59:59;28", true);
        assert_eq!(label(&s, 0, r(60000, 1001)), "00:59:59;56");
        assert_eq!(label(&s, 2, r(60000, 1001)), "01:00:00;00");
        assert_eq!(label(&s, 0, r(25, 1)), "00:59:59:23");
        assert!(!start_timecode(&s, 0, r(24000, 1001)).unwrap().1);
        assert_eq!(label(&s, 5, r(30000, 1001)), "01:00:00;03");
        // a minute whose first labels are dropped
        let s = seq(r(60000, 1001), "00:00:59;59", true);
        assert_eq!(label(&s, 1, r(30000, 1001)), "00:01:00;02");
        // drop frame that the timeline only claims
        let s = Sequence { rate: r(25, 1), drop_frame: true, ..Default::default() };
        assert_eq!(start_timecode(&s, 0, r(25, 1)), Some((s.rate.to_frame(s.start_tc), false)));
        for set in [ExportSettings { rate: Some(r(25, 1)), ..Default::default() }, ExportSettings { rate: Some(r(24000, 1001)), ..Default::default() }] {
            assert!(set.problems(&seq(r(30000, 1001), "01:00:00;00", true), "mp4").is_empty());
        }
        let bad = ExportSettings { rate: Some(r(300, 1)), ..Default::default() }.problems(&s, "mp4");
        assert!(bad.iter().any(|b| b.contains("timecode")), "{bad:?}");
        let odd = ExportSettings { width: 1921, height: 1080, ..Default::default() }.problems(&s, "mp4");
        assert!(odd.iter().any(|b| b.contains("even")), "{odd:?}");
    }
    #[test]
    fn presets_are_valid_for_every_size_family() {
        for (w, h) in SIZES {
            let seq = Sequence { width: *w, height: *h, rate: FrameRate::new(25, 1), ..Default::default() };
            for p in PRESETS {
                let s = preset(p.id).unwrap();
                let bad = s.problems(&seq, p.ext);
                // H.264 ends at 4096 × 2304 and says so; everything else takes every family
                let limit = s.codec == VideoCodec::H264 && s.kind == Kind::Movie && s.height == 0 && s.width == 0 && (w.max(h) > &4096 || w.min(h) > &2304);
                // (and an IMF master of ProRes at 4096 × 3112: RDD 45 Table 1)
                let master = s.dcp.imf() && s.codec.is_prores() && (w > &4096 || h > &3112);
                assert_eq!(bad.is_empty(), !limit && !master, "{} at {w}×{h}: {bad:?}", p.id);
                if master {
                    assert!(bad[0].contains("4096 × 3112"), "{bad:?}");
                }
                if limit {
                    assert!(bad[0].contains("H.265"), "{bad:?}");
                }
                let (fw, fh) = s.frame_size(&seq);
                assert!(fw % 2 == 0 && fh % 2 == 0 && fw >= 16 && fh >= 16, "{}", p.id);
                assert!(s.estimate(&seq, 10.0) > 1000, "{}", p.id);
            }
        }
    }
    #[test]
    fn estimates_are_plausible() {
        let seq = Sequence { width: 1920, height: 1080, rate: FrameRate::new(30000, 1001), ..Default::default() };
        let hq = preset("master_prores").unwrap();
        let mb = hq.estimate(&seq, 60.0) as f64 / 1e6;
        // 220 Mb/s for a minute
        assert!((mb - 1650.0).abs() < 40.0, "{mb}");
        let y = preset("youtube_4k").unwrap();
        assert!((y.estimate(&seq, 60.0) as f64 / 1e6 - 512.0).abs() < 5.0);
    }
    /// Tests and sandboxes never write into the real library.
    #[test]
    fn the_default_folder_is_in_the_sandbox() {
        let h = Home::new();
        assert!(default_location().starts_with(h.path()) && support_dir() == h.path());
    }
    /// What the interface asks of the draft in every frame is what the draft says, and a preset of Pounce is what its text says.
    #[test]
    fn the_draft_without_the_draft() {
        for p in PRESETS {
            assert!(preset_params(p.id) == preset(p.id).and_then(|s| s.to_params(p.ext).ok()), "{}", p.id);
        }
        let mut p = Project::default();
        let same = |p: &Project| {
            let j = draft(p);
            for id in ["loudness_lufs", "true_peak"] {
                assert_eq!(draft_number(p, id), j.params.float(S(), id, Time::ZERO), "{id}");
            }
            assert_eq!(preset_of(p, 0), Some(j.preset.as_str()));
        };
        same(&p);
        // what belongs to the job is no choice of a preset
        p.draft.params.set_text("file_name", "x");
        same(&p);
        p.draft.params.set(S(), "loudness_lufs", [-16.0, 0.0, 0.0, 0.0], None).unwrap();
        same(&p);
        assert_eq!(draft_number(&p, "loudness_lufs"), -16.0);
        for id in ["master_prores", "youtube_4k"] {
            apply_preset(&mut p.draft, id).unwrap();
            same(&p);
        }
        assert_eq!(preset_of(&p, 12), None);
    }
    #[test]
    fn names_and_tokens() {
        let mut p = Project::default();
        let id = p.add_sequence(Sequence { name: "EP01/粗剪".into(), width: 1920, height: 1080, ..Default::default() });
        let s = p.seq(id).unwrap().clone();
        let mut j = draft(&p);
        assert_eq!(j.preset, FIRST_PRESET);
        assert_eq!(file_stem_of(&j, &p, &s), "EP01_粗剪");
        j.params.set_text("file_name", "{project} {size} {codec}");
        assert_eq!(file_stem_of(&j, &p, &s), "Untitled 3840x2160 hevc10");
        j.params.set_text("location", "/tmp/x");
        assert_eq!(output_path(&j, &p, &s), PathBuf::from("/tmp/x/Untitled 3840x2160 hevc10.mp4"));
        apply_preset(&mut j, "master_prores").unwrap();
        assert_eq!(output_path(&j, &p, &s), PathBuf::from("/tmp/x/Untitled 1920x1080 prores422_hq.mov"), "file name and place survive a preset");
        assert!(apply_preset(&mut j, "nope").is_err());
        // reset goes to the preset
        j.params.set_json(schemas::job(), "codec", &json!("prores422"), None).unwrap();
        assert_eq!(choice(&preset_value(&j, "codec"), "codec"), "prores422_hq");
    }
    #[test]
    fn gaps_are_found() {
        let mut s = Sequence { rate: FrameRate::new(25, 1), ..Default::default() };
        let c = |a: i64, b: i64| std::sync::Arc::new(Clip { id: a as u64 + 1, start: Time::SECOND * a, dur: Time::SECOND * (b - a), ..Default::default() });
        s.video = vec![std::sync::Arc::new(Track { clips: vec![c(0, 2), c(3, 5)], ..Default::default() }), std::sync::Arc::new(Track { clips: vec![c(4, 7)], ..Default::default() })];
        let g = gaps(&s, Time::ZERO, Time::SECOND * 8);
        assert_eq!(g, vec![(Time::SECOND * 2, Time::SECOND * 3), (Time::SECOND * 7, Time::SECOND * 8)]);
        assert!(gaps(&s, Time::ZERO, Time::SECOND * 2).is_empty());
    }
    #[test]
    fn ranges() {
        let mut s = Sequence { rate: FrameRate::new(25, 1), ..Default::default() };
        let mut j = RenderJob::default();
        assert!(range(&j, &s).is_err(), "empty timeline");
        s.video = vec![std::sync::Arc::new(Track { clips: vec![std::sync::Arc::new(Clip { id: 1, dur: Time::SECOND * 4, ..Default::default() })], ..Default::default() })];
        assert_eq!(range(&j, &s).unwrap(), (0, 100));
        s.mark_in = Some(Time::SECOND);
        s.mark_out = Some(Time::SECOND * 2);
        assert_eq!(range(&j, &s).unwrap(), (25, 50));
        j.params.set_json(schemas::job(), "range", &json!("all"), None).unwrap();
        assert_eq!(range(&j, &s).unwrap(), (0, 100));
        j.mark_in = Some(Time::SECOND * 3);
        assert_eq!(range(&j, &s).unwrap(), (75, 100));
    }
}
