//! Log curve / gamut detection. Every conclusion carries the evidence it rests on; when a file does not say which picture profile was used the
//! reason says so and the confidence stays low.
use crate::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Detected {
    /// pn-color registry id, "" = nothing known.
    pub id: &'static str,
    pub reason: String,
    pub confidence: f32,
    /// -1 unknown / the flag is right, 0 video range, 1 full range.
    pub range_hint: i8,
    /// Friendly picture-profile name for metadata, e.g. "S-Log3 / S-Gamut3.Cine".
    pub profile: &'static str,
}
/// `rank` picks the winner (how sure the identification is); `conf` is what we report: it also covers how well the curve/gamut behind that name is
/// known  B.3).
struct Ev { id: &'static str, rank: f32, conf: f32, why: String, profile: &'static str, range: i8 }
#[derive(Default)]
struct Found { v: Vec<Ev>, notes: Vec<String> }
impl Found {
    fn add(&mut self, id: &'static str, conf: f32, profile: &'static str, why: impl Into<String>) { self.add2(id, conf, conf, profile, -1, why) }
    /// With a statement about what the code values really are (0 video, 1 full), only where the vendor documents it: Sony S-Log2/3 in XAVC and
    /// Panasonic V-Log in MP4/MOV are full scale. Everything else honours the stream flag (color-spaces.md 0.1, 1.2).
    fn add_range(&mut self, id: &'static str, conf: f32, profile: &'static str, range: i8, why: impl Into<String>) { self.add2(id, conf, conf, profile, range, why) }
    fn add2(&mut self, id: &'static str, rank: f32, conf: f32, profile: &'static str, range: i8, why: impl Into<String>) { self.v.push(Ev { id, rank, conf, why: why.into(), profile, range }) }
    fn note(&mut self, s: impl Into<String>) { self.notes.push(s.into()) }
}
/// SMPTE UL tail (bytes 8..16) of a capture gamma equation -> (gamma, is log).
fn gamma_ul(tail: &str) -> &'static str {
    match tail {
        "0401010101020000" => "rec709",
        "0401010101060000" => "linear",
        "0401010101080000" => "xvycc",
        "04010101010a0000" => "pq",
        "04010101010b0000" => "hlg",
        "0e06040101010501" => "slog",
        "0e06040101010508" => "slog2",
        "0e06040101010604" => "slog3",
        "0e06040101010605" => "slog3-cine",
        "0e06040101010606" => "rec2020",
        "0e06040101010607" => "pq",
        "0e06040101010608" | "0e06040101010704" | "0e06040101010707" => "hlg",
        "0e06040101010705" => "s-cinetone",
        "0e06040101010706" => "acescct",
        "0e06040101010503" | "0e06040101010504" => "rec709-hg",
        _ if tail.starts_with("0e060401010102") => "hypergamma",
        _ if tail.starts_with("0e060401010103") || tail.starts_with("0e060401010106") || tail.starts_with("0e060401010107") => "display",
        _ => "",
    }
}
fn primaries_ul(tail: &str) -> &'static str {
    match tail {
        "0401010103030000" => "rec709",
        "0401010103040000" => "rec2020",
        "0e06040101030103" => "s-gamut",
        "0e06040101030104" => "s-gamut3",
        "0e06040101030105" => "s-gamut3-cine",
        _ => "",
    }
}
fn sony(gamma: &str, prim: &str, src: &str, conf: f32, f: &mut Found) {
    let (g, p) = (gamma.to_ascii_lowercase(), prim.to_ascii_lowercase());
    let why = if p.is_empty() { format!("{src} CaptureGammaEquation={gamma}") } else { format!("{src} CaptureGammaEquation={gamma}, CaptureColorPrimaries={prim}") };
    let cine = g.contains("cine") && g.starts_with("s-log3") || p.contains("cine") || g == "slog3-cine";
    let lower = |v: f32| conf.min(v);
    if g.starts_with("s-log3") || g.starts_with("slog3") {
        if cine {
            f.add_range("slog3-sgamut3cine", conf, "S-Log3 / S-Gamut3.Cine", 1, why);
        } else if p.is_empty() || p.contains("s-gamut3") || p == "sgamut3" {
            f.add_range("slog3-sgamut3", conf, "S-Log3 / S-Gamut3", 1, why);
        } else {
            f.add_range("slog3-sgamut3cine", conf * 0.6, "S-Log3", 1, format!("{why}; unusual gamut, S-Gamut3.Cine assumed"));
        }
    } else if g.starts_with("s-log2") || g == "slog2" {
        f.add2("slog2-sgamut", conf, lower(0.95), "S-Log2 / S-Gamut", 1, why);
    } else if g.starts_with("s-log") || g == "slog" {
        f.add_range("slog2-sgamut", 0.4, "S-Log", 1, format!("{why}; S-Log1 has no own entry, S-Log2 is the closest"));
    } else if g.contains("hlg") || g.contains("hybrid") || g.contains("rec2100-hlg") {
        f.add2("hlg", conf, lower(0.95), "HLG", -1, why);
    } else if g == "pq" || g.contains("2084") {
        f.add("pq", conf, "PQ", why);
    } else if g.contains("acescct") {
        f.add("acescct", conf, "ACEScct", why);
    } else if g.contains("cinetone") {
        f.add2("rec709", conf, lower(0.9), "S-Cinetone", -1, format!("{why} (S-Cinetone is a display-referred Rec.709 look)"));
    } else if g.contains("linear") {
        f.add("linear-rec709", conf * 0.8, "Linear", why);
    } else if g.contains("rec2020") {
        f.add("rec2020", conf, "Rec.2020", why);
    } else if g.contains("709") || g.contains("xvycc") || g.contains("cine") || g.contains("still") || g.contains("itu") || g.contains("hypergamma") || g == "display" || g.contains("hg") {
        let wide = p.contains("2020");
        f.add2(if wide { "rec2020" } else { "rec709" }, conf, lower(0.9), "Rec.709", -1, why);
    } else if !g.is_empty() {
        f.add("rec709", 0.35, "", format!("{why}; unknown gamma, Rec.709 assumed"));
    }
}

fn canon_ul(tail: &str, src: &str, f: &mut Found) {
    match tail {
        "0e15000101000000" => f.add("clog-cgamut", 0.95, "Canon Log", format!("{src}: Canon Log")),
        "0e15000102000000" | "0401010101100000" => f.add("clog2-cgamut", 0.95, "Canon Log 2", format!("{src}: Canon Log 2")),
        "0e15000107000000" | "0401010101110000" => f.add("clog3-cgamut", 0.95, "Canon Log 3", format!("{src}: Canon Log 3")),
        "04010101010a0000" => f.add("pq", 0.95, "PQ", format!("{src}: PQ")),
        "04010101010b0000" => f.add("hlg", 0.95, "HLG", format!("{src}: HLG")),
        "0401010101020000" => f.add("rec709", 0.9, "BT.709", format!("{src}: BT.709")),
        _ => {}
    }
}

/// A curve without a formula (`pn_color::UNPUBLISHED`), where the file says that it was recorded so.
fn closed(f: &mut Found, id: &'static str, profile: &'static str, why: &str) {
    f.add2(id, 0.9, 0.9, profile, -1, format!("{why}: the maker publishes no formula of this curve, its own LUT is right"));
}

/// Detects the color space of the first video track (or of nothing: audio-only files give an empty result).
pub fn detect(c: &Container, path: &Path) -> Detected {
    let Some(t) = c.nth(Kind::Video, 0) else { return Detected { range_hint: -1, ..Default::default() } };
    let v = t.video.clone().unwrap_or_default();
    let m = |k: &str| c.meta.get(k).map(String::as_str).unwrap_or("");
    let (make, model) = (m("camera.make").to_ascii_lowercase(), m("camera.model").to_string());
    let (tags, bits) = (&v.tags, v.bit_depth);
    let (prores, hevc) = (t.codec.starts_with("prores"), t.codec == "hevc");
    let mut f = Found::default();

    // ---------------------------------------------------------------- Apple Log: container extension
    let l = tags.log_transfer.to_ascii_lowercase();
    if !l.is_empty() {
        let why = format!("QuickTime log transfer function '{}'", tags.log_transfer);
        if l.contains("apple-wide-gamut") || l.contains("log-2") || l.contains("log2") {
            f.add2("applelog2", 0.99, 0.95, "Apple Log 2", -1, why);
        } else if l.contains("apple-log") || l.contains("com.apple.log") {
            f.add2("applelog", 0.99, 0.98, "Apple Log", -1, why);
        } else {
            f.add("rec709", 0.3, "", format!("{why} is unknown"));
        }
    }
    // ---------------------------------------------------------------- Sony
    if !m("x.sony.gamma").is_empty() {
        sony(m("x.sony.gamma"), m("x.sony.primaries"), if m("x.sony.sidecar") == "1" && !c.blobs.iter().any(|b| b.0 == "nrtm.xml") { "Sony sidecar XML" } else { "Sony NRTM" }, 0.98, &mut f);
    }
    if m("x.rdd18.gamma").len() == 32 {
        let (g, p) = (gamma_ul(&m("x.rdd18.gamma")[16..]), m("x.rdd18.primaries").get(16..).map(primaries_ul).unwrap_or(""));
        sony(g, p, "Sony acquisition metadata", 0.96, &mut f);
    }
    // ---------------------------------------------------------------- MXF picture descriptor with private labels
    if m("x.mxf.gamma").len() == 32 {
        let (g, p) = (&m("x.mxf.gamma")[16..], m("x.mxf.primaries").get(16..).unwrap_or(""));
        if g.starts_with("0e06") {
            sony(gamma_ul(g), primaries_ul(p), "MXF picture descriptor", 0.96, &mut f);
        } else if g.starts_with("0e150001") {
            canon_ul(g, "MXF picture descriptor", &mut f);
        } else if g == "04010101010f0000" {
            f.add("vlog-vgamut", 0.96, "V-Log / V-Gamut", "MXF picture descriptor: V-Log (ST 2115)");
        } else if g.starts_with("0e17") {
            f.add2("logc4-awg4", 0.7, 0.6, "ARRI Log", -1, "MXF picture descriptor: ARRI private transfer label, LogC4 assumed");
        }
    }
    // ---------------------------------------------------------------- DJI
    match m("com.dji.camera.ColorGammaSxS").to_ascii_lowercase().replace([' ', '_'], "").as_str() {
        "" => {}
        "d-log2" | "dlog2" => f.add2("dlog2", 0.97, 0.7, "D-Log2", -1, "DJI ColorGammaSxS=D-Log2"),
        "d-log" | "dlog" => f.add2("dlog-dgamut", 0.97, 0.85, "D-Log", -1, "DJI ColorGammaSxS=D-Log"),
        "d-logm" | "dlogm" | "dlog-m" => f.add2("dlogm", 0.97, 0.6, "D-Log M", -1, "DJI ColorGammaSxS=D-Log M"),
        x if x.contains("hlg") => f.add2("hlg", 0.97, 0.95, "HLG", -1, format!("DJI ColorGammaSxS={}", m("com.dji.camera.ColorGammaSxS"))),
        x if x.contains("709") || x.contains("normal") => f.add2("rec709", 0.97, 0.95, "Normal", -1, format!("DJI ColorGammaSxS={}", m("com.dji.camera.ColorGammaSxS"))),
        x => f.add("rec709", 0.3, "", format!("DJI ColorGammaSxS={x} is unknown")),
    }
    // The Osmo Pocket 4 has D-Log, the Pocket 4P D-Log2 besides (DJI's specifications; camera-formats.md 1.3). Of a file of a Pocket 4 that has a number and no name of
    // its curve, the 2 that is D-Log2 on a 4P says D-Log, as in DJI's own list of colour modes. Nothing but that number says it: unsure
    let unnamed = m("com.dji.camera.ColorGammaSxS").is_empty() && m("x.dji.color_md").is_empty();
    let called = ["camera.model", "encoder", "x.dji.model_code", "com.dji.camera.CameraModel", "x.dji.proto"].map(|k| m(k).to_ascii_lowercase().replace([' ', '-', '_'], ""));
    let is = |w: &str| called.iter().any(|c| c.contains(w));
    let dlog_alone = unnamed && is("pocket4") && !is("pocket4p") && !is("pp041");
    if dlog_alone && [m("x.dji.dbcm"), m("x.dji.mode")].contains(&"2") {
        f.note("a Pocket 4 has no D-Log2; if this is of a Pocket 4P, set the input to D-Log2");
    }
    match m("x.dji.dbcm") {
        "2" if dlog_alone => f.add2("dlog-dgamut", 0.93, 0.5, "D-Log", -1, "DJI dbcm=2 (D-Log)"),
        "5" => f.add2("dlog-dgamut", 0.93, 0.85, "D-Log", -1, "DJI dbcm=5 (D-Log)"),
        "2" => f.add2("dlog2", 0.93, 0.7, "D-Log2", -1, "DJI dbcm=2 (D-Log2)"),
        _ => {}
    }
    match m("x.dji.color_md").to_ascii_lowercase().replace('-', "_").as_str() {
        "" => {}
        "dlog_m" | "d_log_m" | "dlogm" => f.add2("dlogm", 0.95, 0.6, "D-Log M", -1, "DJI .SRT color_md=dlog_m"),
        "d_log" | "dlog" => f.add2("dlog-dgamut", 0.95, 0.85, "D-Log", -1, "DJI .SRT color_md=d_log"),
        "dlog2" | "d_log2" => f.add2("dlog2", 0.95, 0.7, "D-Log2", -1, "DJI .SRT color_md=dlog2"),
        "hlg" => f.add("hlg", 0.95, "HLG", "DJI .SRT color_md=hlg"),
        "default" | "normal" => f.add("rec709", 0.9, "Normal", "DJI .SRT color_md=default"),
        "d_cinelike" | "dcinelike" => f.add("rec709", 0.8, "D-Cinelike", "DJI .SRT color_md=d_cinelike (a flat Rec.709 look, not a log curve)"),
        x => f.add("rec709", 0.3, "", format!("DJI .SRT color_md={x} is unknown")),
    }
    if let Ok(n) = m("x.dji.mode").parse::<u32>() {
        let proto = m("x.dji.proto");
        // Pocket 4P swaps the two values in this message; its QuickTime key and dbcm are authoritative
        let pocket4 = proto.contains("pocket_4");
        match n {
            0 => f.add("rec709", if bits > 8 { 0.5 } else { 0.85 }, "Normal", format!("DJI metadata ({proto}): default colour mode")),
            1 => f.add("rec709", 0.75, "D-Cinelike", format!("DJI metadata ({proto}): D-Cinelike (flat Rec.709 look)")),
            2 if dlog_alone => f.add2("dlog-dgamut", 0.6, 0.5, "D-Log", -1, format!("DJI metadata ({proto}): colour mode 2 (D-Log)")),
            2 if pocket4 => f.add("dlog2", 0.6, "D-Log2", format!("DJI metadata ({proto}): colour mode 2 (D-Log2 on Pocket 4)")),
            22 if pocket4 => f.add("dlog-dgamut", 0.6, "D-Log", format!("DJI metadata ({proto}): colour mode 22 (D-Log on Pocket 4)")),
            2 => f.add2("dlog-dgamut", 0.92, 0.85, "D-Log", -1, format!("DJI metadata ({proto}): D-Log")),
            9 => f.add("hlg", 0.92, "HLG", format!("DJI metadata ({proto}): HLG")),
            19 => f.add2("dlogm", 0.92, 0.6, "D-Log M", -1, format!("DJI metadata ({proto}): D-Log M")),
            22 => f.add2("dlog2", 0.92, 0.7, "D-Log2", -1, format!("DJI metadata ({proto}): D-Log2")),
            _ => f.add("rec709", 0.6, "Look", format!("DJI metadata ({proto}): colour look {n}")),
        }
    }
    // ---------------------------------------------------------------- Canon
    if let Some((flag, set)) = m("x.canon.log").split_once(' ') {
        let cinema = m("x.canon.gamut").starts_with("1 1");
        let wide = !cinema && tags.primaries == 9;
        let gamut = if cinema || m("x.canon.gamut").is_empty() { "" } else { "; the gamut is not Cinema Gamut, check the input" };
        let conf = if gamut.is_empty() { 0.97 } else { 0.7 };
        if flag == "1" {
            match set {
                "2" => f.add("clog2-cgamut", conf, "Canon Log 2", format!("Canon CNLG: Canon Log 2{gamut}")),
                "3" if wide => f.add("clog3-rec2020", 0.9, "Canon Log 3 / BT.2020", "Canon CNLG: Canon Log 3, BT.2020 primaries"),
                "3" => f.add("clog3-cgamut", conf, "Canon Log 3", format!("Canon CNLG: Canon Log 3{gamut}")),
                _ => f.add("clog-cgamut", conf, "Canon Log", format!("Canon CNLG: Canon Log{gamut}")),
            }
        } else {
            f.note("Canon CNLG: log gamma off");
        }
    }
    if m("x.canon.gamma_ul").len() == 32 {
        canon_ul(&m("x.canon.gamma_ul")[16..], "Canon acquisition metadata", &mut f);
    }
    // ---------------------------------------------------------------- Panasonic and other XML
    let (xg, xp) = (m("x.xml.gamma").to_ascii_lowercase(), m("x.xml.gamut").to_ascii_lowercase());
    if !xg.is_empty() {
        let why = format!("camera XML CaptureGamma={}{}", m("x.xml.gamma"), if xp.is_empty() { String::new() } else { format!(", CaptureGamut={}", m("x.xml.gamut")) });
        if xg.contains("v-log") || xg.contains("vlog") {
            f.add_range("vlog-vgamut", 0.97, "V-Log / V-Gamut", 1, why);
        } else if xg.contains("logc4") {
            f.add("logc4-awg4", 0.9, "LogC4", why);
        } else if xg.contains("logc") || xg.contains("log c") {
            f.add("logc3-awg3", 0.9, "LogC3", why);
        } else if xg.contains("hlg") || xg.contains("hybrid") {
            f.add("hlg", 0.95, "HLG", why);
        } else if xg.contains("f-log2") {
            f.add("flog2", 0.9, "F-Log2", why);
        } else if xg.contains("f-log") {
            f.add("flog", 0.9, "F-Log", why);
        } else if xg.contains("l-log") {
            f.add("llog", 0.9, "L-Log", why);
        } else {
            f.add("rec709", 0.8, "", why);
        }
    }
    // ---------------------------------------------------------------- Fujifilm maker note
    match m("x.fuji.mode").parse::<u32>() {
        Ok(0x10) => f.add2("flog", 0.92, 0.8, "F-Log", -1, "Fujifilm VideoRecordingMode=F-Log"),
        Ok(0x30) => f.add2("flog2", 0.92, 0.8, "F-Log2", -1, "Fujifilm VideoRecordingMode=F-Log2"),
        Ok(0x40) => f.add("flog2c", 0.6, "F-Log2 C", "Fujifilm VideoRecordingMode=0x40 (F-Log2 C assumed)"),
        Ok(0x20) => f.add("hlg", 0.92, "HLG", "Fujifilm VideoRecordingMode=HLG"),
        Ok(0) => f.add("rec709", 0.85, "Film simulation", "Fujifilm VideoRecordingMode=Normal (film simulation, Rec.709)"),
        _ => {}
    }
    // ---------------------------------------------------------------- GoPro
    let pt = m("x.gopro.color").to_ascii_uppercase();
    if !pt.is_empty() {
        let why = format!("GoPro PTCL={pt}");
        match pt.as_str() {
            "FLAT" => f.add("protune", 0.9, "Protune Flat", why),
            p if p.contains("LOG2") || p.contains("LOG") && model.to_ascii_uppercase().contains("MISSION") => f.add2("gplog2", 0.9, 0.4, "GP-Log2", -1, format!("{why}; GP-Log2 (Mission 1 series)")),
            p if p.contains("LOG") => f.add2("gplog", 0.9, 0.4, "GP-Log", -1, format!("{why}; the GP-Log grey point depends on the firmware")),
            p if p.contains("HLG") || p.contains("HDR") => f.add("hlg", 0.85, "HLG", why),
            _ => f.add("rec709", 0.85, "GoPro Color", why),
        }
    }
    // ---------------------------------------------------------------- ARRI
    let a = m("com.arri.camera.ColorGammaSxS").to_ascii_uppercase();
    if !a.is_empty() {
        let why = format!("ARRI ColorGammaSxS={a}");
        let v4 = a.contains("C4") || a.contains("C 4") || model.contains("35") || model.contains("265");
        if a.contains("LOG") {
            if v4 { f.add2("logc4-awg4", 0.93, 0.85, "LogC4 / AWG4", -1, why) } else { f.add2("logc3-awg3", 0.93, 0.9, "LogC3 / AWG3", -1, why) }
        } else {
            f.add("rec709", 0.9, "Rec.709", why);
        }
    }
    // ---------------------------------------------------------------- Blackmagic, RED, Insta360, Leica: plaintext profile names in any key
    for (k, val) in &c.meta {
        let (lk, lv) = (k.to_ascii_lowercase(), val.to_ascii_lowercase());
        if !(lk.contains("gamma") || lk.contains("colorspace") || lk.contains("color_space") || lk.contains("colour") || lk.contains("dynamicrange") || lk.contains("logprofile") || lk.contains("picture") || lk.contains("color_mode") || lk.contains("colormode")) || lk.starts_with("x.") || lk.starts_with("com.arri") || lk.starts_with("com.dji") {
            continue;
        }
        let why = format!("{k}={val}");
        if lv.contains("blackmagic") && lv.contains("film") || lv == "film" && lk.contains("blackmagic") {
            let is = |l: &[&str]| l.iter().any(|g| lv.contains(g));
            // (pn_color::UNPUBLISHED)
            let other = match () {
                _ if is(&["gen 4", "gen4"]) => "bmdfilm4",
                _ if is(&["gen 6", "gen6"]) => "bmdfilm6",
                _ if is(&["gen 1", "gen1", "gen 2", "gen2", "gen 3", "gen3"]) => "bmdfilm3",
                _ => "",
            };
            if !other.is_empty() {
                closed(&mut f, other, "Blackmagic Film", &why);
            } else {
                f.add2("bmdfilm5", 0.9, 0.6, "Blackmagic Film", -1, if lv.contains('5') { why } else { format!("{why}; Gen 5 assumed") });
            }
        } else if lv.contains("blackmagic") && (lv.contains("gen 6") || lv.contains("gen6")) {
            closed(&mut f, "bmdfilm6", "Blackmagic Gen 6", &why);
        } else if lv.contains("z-log") || lv.contains("zlog") {
            closed(&mut f, "zlog2", "Z-Log2", &why);
        } else if lv.contains("vivo log") || lv.contains("vivolog") || lv.contains("vivo-log") {
            closed(&mut f, "vivolog", "vivo Log", &why);
        } else if lv.contains("om-log") || lv.contains("omlog") {
            closed(&mut f, "omlog400", "OM-Log400", &why);
        } else if lv.contains("log3g10") {
            f.add("log3g10-rwg", 0.95, "Log3G10 / RWG", why);
        } else if lv.contains("davinci") && lv.contains("intermediate") {
            f.add("davinci-intermediate", 0.95, "DaVinci Intermediate", why);
        } else if lv.contains("apple log 2") || lv.contains("applelog2") {
            f.add("applelog2", 0.85, "Apple Log 2", why);
        } else if lv.contains("apple log") || lv.contains("applelog") {
            f.add("applelog", 0.85, "Apple Log", why);
        } else if lv.contains("i-log") || lv.contains("ilog") {
            f.add("ilog", 0.85, "I-Log", why);
        } else if lv.contains("l-log") {
            f.add("llog", 0.85, "L-Log", why);
        } else if lv.contains("n-log") || lv == "nlog" {
            f.add("nlog", 0.9, "N-Log", why);
        } else if lv.contains("kinelog") {
            f.add("kinelog3", 0.85, "KineLOG3", why);
        } else if lv.contains("mi-log") || lv.contains("milog") {
            f.add("milog", 0.85, "Mi-Log", why);
        } else if lv.contains("o-log2") || lv.contains("o-log 2") || lv == "olog2" {
            f.add("olog2", 0.85, "O-Log2", why);
        } else if lv.contains("o-log") || lv == "olog" {
            f.add("olog", 0.85, "O-Log", why);
        } else if lv.contains("samsung log") || lv.contains("samsunglog") {
            f.add("samsunglog", 0.85, "Samsung Log", why);
        } else if lv.contains("acescct") {
            f.add("acescct", 0.9, "ACEScct", why);
        } else if lv.contains("acescg") {
            f.add("acescg", 0.9, "ACEScg", why);
        }
    }
    // ---------------------------------------------------------------- Nikon
    let nikon = make.contains("nikon");
    if nikon {
        let pc = format!("{} {}", m("x.nikon.picture_control"), m("x.nikon.picture_control_base")).to_ascii_uppercase();
        if pc.contains("N-LOG") || pc.contains("NLOG") {
            f.add2("nlog", 0.93, 0.85, "N-Log", -1, format!("Nikon Picture Control {}", pc.trim()));
        } else if tags.transfer == 18 || m("x.nikon.colorspace") == "4" && tags.transfer != 16 {
            f.add("hlg", 0.95, "HLG", if tags.transfer == 18 { "Nikon: HLG transfer tag" } else { "Nikon NCTG ColorSpace=BT.2100" });
        } else if bits >= 10 && tags.primaries == 9 {
            f.add2("nlog", 0.75, 0.6, "N-Log", -1, format!("{model} 10-bit with BT.2020 primaries and no HLG transfer: N-Log (the file has no plain picture-mode tag)"));
        } else if bits >= 10 {
            f.add("rec709", 0.45, "", format!("{model} 10-bit tagged {}: SDR picture mode assumed. The file has no plain picture-mode tag; choose N-Log if the picture looks flat", cicp(tags)));
        } else {
            f.add("rec709", 0.9, "SDR", format!("{model} 8-bit: Nikon records N-Log and HLG only in 10-bit"));
        }
    }
    // ---------------------------------------------------------------- DJI model rules
    if make == "dji" {
        let ml = model.to_ascii_lowercase().replace([' ', '-', '_'], "");
        let has = |l: &[&str]| l.iter().any(|x| ml.contains(x));
        let proto = m("x.dji.proto").to_ascii_lowercase();
        // these record 8-bit in Normal and 10-bit HEVC only in HLG or D-Log M (DJI specifications)
        let ten_is_log_m = has(&["mini4pro", "fc8482"]) || proto.contains("mini4") || ml.ends_with("air3") || proto.ends_with("air3.proto");
        let explicit = f.v.iter().any(|e| e.rank >= 0.6 && e.why.starts_with("DJI"));
        let modes = if has(&["pocket4p"]) {
            "D-Log or D-Log2"
        } else if has(&["pocket4", "inspire", "ronin", "zenmuse", "x9", "x7"]) {
            "D-Log"
        } else if has(&["mini", "air", "pocket3", "action", "neo", "flip", "avata", "nano", "osmo360"]) && !has(&["mavicair"]) {
            "D-Log M"
        } else {
            "D-Log M or D-Log"
        };
        if tags.transfer == 18 {
            f.add2("hlg", 0.97, 0.95, "HLG", -1, format!("DJI {model}: HLG transfer tag"));
        } else if ten_is_log_m && hevc && bits == 10 {
            f.add2("dlogm", 0.85, 0.6, "D-Log M", -1, format!("DJI {model} 10-bit HEVC without HLG tag: this model records 10-bit only in D-Log M or HLG (tagged {})", cicp(tags)));
        } else if explicit {
        } else if ten_is_log_m {
            f.add("rec709", 0.9, "Normal", format!("DJI {model} 8-bit: normal colour (D-Log M and HLG are 10-bit)"));
        } else if bits == 8 {
            f.add("rec709", 0.7, "Normal", format!("DJI {model} 8-bit tagged {}: normal colour (D-Cinelike looks the same in the file)", cicp(tags)));
        } else {
            f.add("rec709", 0.3, "", format!("DJI {model} 10-bit tagged {}: the file does not say which colour mode was used (Normal or {modes}); DJI tags log footage as BT.709. Set the input to {modes} if the picture looks flat", cicp(tags)));
        }
    }
    // ---------------------------------------------------------------- Apple without the log extension
    if (make == "apple" || model.contains("iPhone") || model.contains("iPad")) && l.is_empty() && tags.matrix == 9 && tags.transfer == 2 && (prores || bits >= 10) {
        f.add("applelog", 0.6, "Apple Log", format!("{} with BT.2020 matrix and unspecified transfer: Apple Log (the log extension is missing)", if model.is_empty() { "Apple device" } else { &model }));
    }
    // ---------------------------------------------------------------- raw
    match t.codec.as_str() {
        "prores_raw" | "prores_raw_hq" => f.add2("davinci-intermediate", 0.995, 0.8, "ProRes RAW", -1, "ProRes RAW: sensor data, developed into this space"),
        "braw" => f.add("bmdfilm5", 0.6, "Blackmagic RAW", "Blackmagic RAW decodes to Blackmagic Film Gen 5"),
        _ => {}
    }
    // ---------------------------------------------------------------- H.273 tags
    let src = if t.atom("colr").is_some() { "container" } else if prores { "frame header" } else { "stream" };
    let why = format!("{src} colour tags {}", cicp(tags));
    match (tags.primaries, tags.transfer) {
        // X'Y'Z' (H.273 Table 2 value 10, Table 3 value 17); Pounce has no other curve on XYZ
        (10, 17) => f.add("dcdm", 0.95, "DCDM", format!("{why}: X'Y'Z' of digital cinema (SMPTE ST 428-1)")),
        (10, t) => f.add("dcdm", 0.5, "DCDM", format!("{why}: XYZ with transfer {t}, which Pounce does not have: read as X'Y'Z' of SMPTE ST 428-1")),
        (12, 16) => f.add("p3d65-pq", 0.9, "PQ P3-D65", why.clone()),
        (_, 16) => f.add("pq", 0.9, "PQ", why.clone()),
        (_, 18) => f.add("hlg", 0.9, "HLG", why.clone()),
        (12, 1 | 6 | 13 | 14) => f.add("display-p3", 0.7, "Display P3", why.clone()),
        (_, 13) => f.add("srgb", 0.7, "sRGB", why.clone()),
        (_, 8) => f.add("linear-rec709", 0.6, "Linear", why.clone()),
        (9, 1 | 6 | 14 | 15) => f.add("rec2020", 0.6, "Rec.2020", why.clone()),
        (9, _) => f.add("rec2020", 0.4, "", format!("{why}: wide gamut with an unspecified curve, possibly log")),
        (1, 1 | 6 | 11 | 14) => {
            // Log footage is very often tagged BT.709; 8-bit and interlaced material hardly ever is log
            let camera_log = bits >= 10 && !make.is_empty() && !make.contains("apple");
            let c709 = if bits <= 8 { 0.6 } else if camera_log { 0.3 } else { 0.35 };
            f.add("rec709", c709, "", if camera_log { format!("{why}; cameras often tag log footage this way, check the input if the picture looks flat") } else { why.clone() })
        }
        (5..=7, _) | (_, 4..=7) => f.add("rec709", 0.5, "", format!("{why} (SD colorimetry treated as Rec.709)")),
        (1, _) | (_, 1) => f.add("rec709", 0.4, "", why.clone()),
        _ => f.add("rec709", 0.2, "", "no colour tags or camera metadata: Rec.709 assumed"),
    }
    // ---------------------------------------------------------------- file name, last resort
    if let Some((id, word, profile)) = name_hint(path) {
        f.add2(id, 0.38, 0.35, profile, -1, format!("file name contains '{word}' (no better evidence)"));
    }

    // container and stream disagree about a specified colour: worth knowing, the container is what decoders report
    if let Some((p, t2, x)) = codec::stream_colour(t, &c.reader) {
        if t.atom("colr").is_some() && matches!(tags.primaries, 1 | 3..) && matches!(tags.transfer, 1 | 3..) && (p, t2) != (tags.primaries, tags.transfer) {
            f.note(format!("the {} says {}", if prores { "frame header" } else { "stream" }, cicp(&ColorTags { primaries: p, transfer: t2, matrix: x, ..Default::default() })));
        }
    }
    // strongest evidence wins; agreeing and contradicting sources are mentioned
    let Some(best) = f.v.iter().enumerate().max_by(|a, b| a.1.rank.total_cmp(&b.1.rank).then(b.0.cmp(&a.0))).map(|x| x.1) else { return Detected { range_hint: -1, ..Default::default() } };
    let mut o = Detected { id: best.id, reason: best.why.clone(), confidence: best.conf, range_hint: -1, profile: best.profile };
    for e in &f.v {
        if std::ptr::eq(e, best) || e.rank < 0.6 || t.codec.starts_with("prores_raw") {
            continue;
        }
        if e.id == best.id && o.reason.len() < 400 && !o.reason.contains(&e.why) {
            o.reason += &format!("; {}", e.why);
            o.confidence = (o.confidence + 0.01).min(0.99);
        } else if e.id != best.id && e.rank >= 0.85 && !(e.id == "rec709" && e.rank < 0.9) {
            o.reason += &format!("; but {} says {}", e.why, e.id);
            o.confidence = o.confidence.min(0.7);
        }
    }
    for n in &f.notes {
        o.reason += &format!("; {n}");
    }
    if o.id == "dlogm" {
        o.reason += "; D-Log M is an approximation: DJI publishes no formula"
    }
    // AVC-Intra in MXF (SMPTE RP 2027, by its label): the 13 recordings of it that were measured (Panasonic's P2 cameras, Sony, Avid, Matrox, Omneon, Premiere,
    // Building4Media) all flag full range in their parameter sets; where their codes say anything it is video range: blacks at 64 (Avid), whites clipped at 940
    // (Avid, Matrox, Premiere, Building4Media); of the others the lowest thousandth lies at 57 to 125 . What the descriptor says of the
    // levels is the statement (FFmpeg writes 0 and 1023 for full range, 64 and 940 for video range); where it says none, video range. In a movie the stream
    // is followed as elsewhere: the recordings of Panasonic and Avid in movies carry no parameter sets, and those that Pounce writes for them say video range
    match (t.codec == "h264").then(|| t.atom("rp2027")).flatten() {
        Some(l) if best.range < 0 && l != [1] && v.tags.full_range && v.chroma != 0 => {
            o.range_hint = 0;
            if l.is_empty() {
                o.reason += "; AVC-Intra in MXF without its levels: video range, although its stream is flagged full range (as P2 cameras, Avid and Premiere write it)";
            } else {
                o.reason += "; the MXF descriptor says the levels of video range, the stream full range";
            }
        }
        _ => range(&mut o, best.range, t, &v, prores),
    }
    o.confidence = (o.confidence * 1000.).round() / 1000.;
    o
}
fn range(o: &mut Detected, level: i8, t: &Track, v: &VideoDesc, prores: bool) {
    let nclx = t.atom("colr").filter(|c| c.starts_with(b"nclx") && c.len() >= 11).map(|c| c[10] & 0x80 != 0);
    if !prores && level >= 0 && (level == 1) != v.tags.full_range && v.chroma != 0 {
        o.range_hint = level;
        o.reason += if level == 1 { "; code values span the full range although the stream is flagged video range" } else { "; code values are video range although the stream is flagged full range" };
    } else if let Some(full) = nclx.filter(|f| *f != v.tags.full_range && !prores) {
        // the decoder follows the stream; without a stream flag the container is the only statement
        if codec::stream_range(t).is_none() {
            o.range_hint = full as i8;
            o.reason += if full { "; container says full range" } else { "; container says video range" };
        } else {
            o.reason += &format!("; container says {} range, the stream {} range (stream used)", if full { "full" } else { "video" }, if full { "video" } else { "full" });
        }
    }
}
/// "BT.2020/HLG/BT.2020" style text of H.273 code points.
pub fn cicp(t: &ColorTags) -> String {
    let p = |v: u16| match v { 1 => "BT.709", 5 => "BT.601-625", 6 => "BT.601-525", 9 => "BT.2020", 11 => "DCI-P3", 12 => "P3-D65", 2 | 0 => "unspecified", _ => "other" };
    let c = |v: u16| match v { 1 => "BT.709", 4 => "gamma 2.2", 5 => "gamma 2.8", 6 => "BT.601", 8 => "linear", 11 => "xvYCC", 13 => "sRGB", 14 | 15 => "BT.2020", 16 => "PQ", 18 => "HLG", 2 | 0 => "unspecified", _ => "other" };
    let m = |v: u16| match v { 0 => "RGB", 1 => "BT.709", 5 | 6 => "BT.601", 9 => "BT.2020", 10 => "BT.2020cl", 14 => "ICtCp", 2 => "unspecified", _ => "other" };
    let (a, b, d) = (p(t.primaries), c(t.transfer), m(t.matrix));
    if a == b && b == d { a.to_string() } else { format!("{a}/{b}/{d}") }
}
/// Profile words in file names, matched as whole tokens ("vlog" alone is ignored: it usually means video blog).
pub fn name_hint(path: &Path) -> Option<(&'static str, &'static str, &'static str)> {
    let n = path.file_stem()?.to_str()?.to_ascii_lowercase();
    let token = |w: &str| n.match_indices(w).any(|(i, _)| !n[..i].ends_with(|c: char| c.is_ascii_alphabetic()) && !n[i + w.len()..].starts_with(|c: char| c.is_ascii_alphabetic() || c.is_ascii_digit()));
    const T: &[(&[&str], &str, &str)] = &[
        (&["slog3.cine", "slog3cine", "sgamut3cine", "sgamut3.cine", "slog3", "s-log3", "s_log3"], "slog3-sgamut3cine", "S-Log3"),
        (&["slog2", "s-log2", "s_log2"], "slog2-sgamut", "S-Log2"),
        (&["nlog", "n-log", "n_log"], "nlog", "N-Log"),
        (&["dlogm", "d-logm", "d_logm", "dlog-m", "dlog_m", "d-log-m", "d-log m", "dlog m", "d_log_m"], "dlogm", "D-Log M"),
        (&["dlog2", "d-log2", "d_log2"], "dlog2", "D-Log2"),
        (&["dlog", "d-log", "d_log", "dlog1"], "dlog-dgamut", "D-Log"),
        (&["v-log", "v_log", "vlog-l", "vlogl", "vgamut", "v-gamut"], "vlog-vgamut", "V-Log"),
        (&["clog3", "c-log3", "c_log3", "canonlog3"], "clog3-cgamut", "Canon Log 3"),
        (&["clog2", "c-log2", "c_log2", "canonlog2"], "clog2-cgamut", "Canon Log 2"),
        (&["clog", "c-log", "c_log", "canonlog"], "clog-cgamut", "Canon Log"),
        (&["logc4"], "logc4-awg4", "LogC4"),
        (&["logc3", "logc", "log-c", "log_c"], "logc3-awg3", "LogC3"),
        (&["flog2c", "f-log2c", "f-log2-c"], "flog2c", "F-Log2 C"),
        (&["flog2", "f-log2", "f_log2"], "flog2", "F-Log2"),
        (&["f-log", "f_log", "flog"], "flog", "F-Log"),
        (&["applelog2", "apple-log2", "apple-log-2", "apple_log_2", "apple log 2"], "applelog2", "Apple Log 2"),
        (&["applelog", "apple-log", "apple_log", "apple log"], "applelog", "Apple Log"),
        (&["bmdfilm", "bmd-film", "bmd_film"], "bmdfilm5", "Blackmagic Film"),
        (&["zlog2", "z-log2", "z_log2"], "zlog2", "Z-Log2"),
        (&["omlog400", "om-log400", "om_log400"], "omlog400", "OM-Log400"),
        (&["vivolog", "vivo-log", "vivo_log", "vivo log"], "vivolog", "vivo Log"),
        (&["log3g10"], "log3g10-rwg", "Log3G10"),
        (&["gplog2", "gp-log2", "gp_log2"], "gplog2", "GP-Log2"),
        (&["gplog", "gp-log", "gp_log"], "gplog", "GP-Log"),
        (&["samsunglog", "samsung-log", "samsung_log", "samsung log"], "samsunglog", "Samsung Log"),
        (&["milog", "mi-log", "mi_log"], "milog", "Mi-Log"),
        (&["olog2", "o-log2", "o_log2"], "olog2", "O-Log2"),
        (&["o-log", "o_log"], "olog", "O-Log"),
        (&["kinelog3", "kinelog"], "kinelog3", "KineLOG3"),
        (&["protune"], "protune", "Protune"),
        (&["l-log", "l_log", "llog"], "llog", "L-Log"),
        (&["i-log", "i_log", "ilog"], "ilog", "I-Log"),
        (&["acescct"], "acescct", "ACEScct"),
        (&["cineon"], "cineon", "Cineon"),
        (&["acescg"], "acescg", "ACEScg"),
        (&["hlg"], "hlg", "HLG"),
        (&["hdr10", "st2084"], "pq", "PQ"),
    ];
    T.iter().find_map(|(words, id, p)| words.iter().find(|w| token(w)).map(|w| (*id, *w, *p)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        let f = |s: &str| name_hint(Path::new(s)).map(|h| h.0);
        for (n, want) in [("A001_SLog3_take.mov", Some("slog3-sgamut3cine")), ("my travel vlog 12.mp4", None), ("02_Wuyanping_4444_Dlog.mov", Some("dlog-dgamut")), ("DJI_0001_D_DLOG2.MP4", Some("dlog2")), ("clip_D-LogM.mp4", Some("dlogm")), ("dialog.mov", None), ("catalog.mov", None), ("Panasonic_V-Log.mov", Some("vlog-vgamut")), ("C0001.MP4", None), ("flogging.mov", None), ("interview-nlog-3.mov", Some("nlog"))] {
            assert_eq!(f(n), want, "{n}");
        }
    }
    #[test]
    fn tag_text() {
        assert_eq!(cicp(&ColorTags { primaries: 9, transfer: 18, matrix: 9, ..Default::default() }), "BT.2020/HLG/BT.2020");
        assert_eq!(cicp(&ColorTags { primaries: 1, transfer: 1, matrix: 1, ..Default::default() }), "BT.709");
    }
}
