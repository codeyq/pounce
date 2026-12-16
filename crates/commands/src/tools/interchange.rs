use super::*;
use pn_interchange as ix;
use std::path::PathBuf;
use std::sync::Arc;
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "interchange", title: "Exchange with other applications", zh: "与其他软件交换", core: false, ro: false, destr: true, idem: false, ops: &["formats", "import", "export"],
            desc: "Timelines, subtitles, markers and media lists from and for other applications. op=formats lists them (EDL, FCPXML, Final Cut 7 XML, OpenTimelineIO, AAF, SRT, VTT, ASS, TTML, iTT, IMSC 1.1, EBU-TT, EBU-TT-D, EBU STL, SCC, marker and shot lists, ALE; drafts of JianYing and CapCut that are not encrypted, by their folder: read only) ; import(path, kind?, name?, search?:[folders], rate?, offset?, extract?) reads a file into the project and reports what could not be taken over (a timeline that another program exported is linked to its project there: of?; a draft links media of its own folder and of `search` alone; `outside` names the folders of the others) ; import(kind=switcher, path: the folder that a live switcher recorded, or the list of its cuts in it, name?) makes a multicam timeline of its inputs (the movies of each input, in the order of their numbers: CAM 1, ISO 2 ...; then sound sources, then the program), on one clock by timecode or their beginnings, and a timeline whose multicam clip switches where the program's list (EDL, OpenTimelineIO, FCPXML) cut, as one step; originals?:[folders or files] links what the cameras recorded on their own cards to their angles (as multicam op=originals) ; export(path, format?, timeline?, track?, overwrite?, version?) writes the timeline; format defaults to the file extension. format=vfx (path of a folder, from?, to?, handles? duration) a shot folder for a compositor elsewhere: every named shot between from and to as a plate of OpenEXR frames from 1001 in ACES2065-1 (named in every file and in config.ocio beside them, OpenColorIO's ACES configuration), <shot>.json, and renders/, which is watched: a version written there (SH010_comp_v002.1001.exr) is placed as a take of its shot by itself ; format=daw (path .aaf, embed?, handles?, reference?, notes?, depth?, from?, to?) turns the sound over to an audio workstation: tracks by their names, every clip with handles, its sound inside of the AAF or beside it as Broadcast Wave, what is played at another speed or made of several clips as it is played, a movie with timecode or the mix to work against, and notes of the session as text ; paths=names writes file names only: the paths of this Mac, with the user's name in them, stay at home (default for lists and EDL; timelines for other applications name media by path so that they are found, paths=names leaves that out).",
            schema: || obj(super::with(super::daw::args(), json!({"path": st("File."), "format": st("Format id for export (see op=formats)."), "kind": st("Format id for import when the content is ambiguous; switcher: the recording of a live switcher."), "name": st("Name of the new timeline."), "search": strs("Folders searched for media."), "rate": st("Frame rate of documents that do not state one (a switcher's list: that of its recordings)."), "offset": dur_s("Added to subtitle and marker times, and to the cuts of a switcher's list."), "extract": st("Import of AAF: the folder that sound which it holds itself is written to, as WAVE files."), "track": st("Only this video or subtitle track."), "from": time_s(), "to": time_s(), "timed_for": st("Subtitles: frame rate they were (or will be) timed for, when it is not the timeline's."), "encoding": en(ENCODINGS, "Text encoding (import: detected)."), "plain_text": boolean("Subtitles without style tags."), "drop_frame": boolean("SCC: drop frame time code (default: as the timeline counts)."), "language": st("Subtitle language, e.g. zh-Hans."), "overwrite": boolean("Replace an existing file."), "paths": en(&["full", "names"], "Media by their paths on this Mac, or by name only."), "version": en(&["1.10", "1.11", "1.12", "1.13", "1.14"], "FCPXML: for applications that read it (default 1.10, Final Cut Pro 10.6 and later)."), "of": st("Import of a timeline that another program exported: the project there that it is linked to (default: the one that was asked for, or that lies beside it under the same name)."), "originals": strs("Import of kind=switcher: folders or files of what the cameras recorded on their own cards, linked to their angles."), "timeline": tl_s()}))), run: interchange }.into(),
    ]
}
fn warnings(w: &[ix::Warning]) -> Vec<String> {
    w.iter().map(|w| w.to_string()).collect()
}
pub(super) const ENCODINGS: &[&str] = &["utf8", "utf8_bom", "utf16le", "utf16be", "gb18030", "euc_kr", "big5", "shift_jis", "euc_jp", "windows1252"];
pub(super) fn encoding(s: &str) -> Result<ix::Encoding> {
    use ix::Encoding::*;
    Ok(match s {
        "utf8" => Utf8,
        "utf8_bom" => Utf8Bom,
        "utf16le" => Utf16Le,
        "utf16be" => Utf16Be,
        "gb18030" => Gb18030,
        "euc_kr" => EucKr,
        "big5" => Big5,
        "shift_jis" => ShiftJis,
        "euc_jp" => EucJp,
        "windows1252" => Windows1252,
        _ => bail!("unknown encoding '{s}'; one of {}", ENCODINGS.join(", ")),
    })
}
pub(super) fn encoding_id(e: ix::Encoding) -> &'static str {
    ENCODINGS.iter().find(|n| encoding(n).is_ok_and(|x| x == e)).copied().unwrap_or("")
}
/// In which encoding a text was read, for the answer: how that was known, how sure it is, and what else it can be (said with `encoding`).
pub(super) fn read_as(r: &ix::ReadAs) -> Value {
    let id = encoding_id;
    json!({"read_as": id(r.encoding), "name": r.encoding.name(), "how": r.how, "sure": (r.sure as f64 * 100.0).round() / 100.0, "others": r.others.iter().map(|e| id(*e)).collect::<Vec<_>>()})
}
/// Formats whose text can be in any encoding.
pub(super) fn plain(f: ix::Format) -> bool {
    use ix::Format::*;
    matches!(f, Srt | Vtt | Ass | Sbv | Lrc)
}
fn timed_for(a: &Args) -> Result<Option<FrameRate>> {
    a.str("timed_for").map(|r| crate::reasons::frame_rate(r, "timed_for")).transpose()
}
/// What an export writes: (name, bytes) of every file, what could not be taken along, and whether it tells where things lie in the home folder.
fn made(app: &App, a: &Args, seq: &Sequence, f: &ix::FormatInfo, want: &str, path: &std::path::Path) -> Result<(Vec<(String, Vec<u8>)>, Vec<ix::Warning>, bool)> {
    let range = match crate::there::range(app, a, seq)? {
        (None, None) => None,
        (f, t) => Some((f.unwrap_or_default(), t.unwrap_or_else(|| seq.duration()))),
    };
    let o = ix::ExportOptions {
        name: file_stem(&path.to_string_lossy()).to_string(),
        track: a.track("track", seq)?,
        tabs: want == "tsv" || file_ext(&path.to_string_lossy()) == "tsv",
        range,
        offset: a.dur("offset", seq.rate)?.unwrap_or_default(),
        timed_for: timed_for(a)?,
        encoding: a.str("encoding").map(encoding).transpose()?.unwrap_or_default(),
        plain_text: a.bool("plain_text").unwrap_or(false),
        drop_frame: a.bool("drop_frame"),
        language: a.str("language").unwrap_or("").into(),
        fcpxml: match a.str("version") {
            None => Default::default(),
            Some(v) => ix::FcpxmlVersion::named(v).with_context(|| format!("version: {v} is not one of {}", ix::FcpxmlVersion::ALL.map(|v| v.text()).join(", ")))?,
        },
        ..Default::default()
    };
    let list = matches!(f.format, ix::Format::ShotCsv | ix::Format::ClipCsv | ix::Format::Ale | ix::Format::Edl);
    let names = a.str("paths").map_or(list, |p| p == "names");
    let mut p = Project::clone(&app.project());
    // (a clip that a provider extended is its recording, as it was before)
    let beyond: Vec<String> = super::generate::as_recordings(&mut p).into_iter().filter(|x| x.0 == seq.id).map(|x| format!("'{}'", x.1)).collect();
    if !beyond.is_empty() {
        crate::value::warn(format!("{}: more of it is seen than was recorded; the file names its recording, which has nothing beyond its end", beyond.join(", ")))
    }
    let home = home_dir().to_string_lossy().into_owned();
    let mut told = !names && pn_model::places::list(&p).keys().any(|(k, s)| k.read() && home.len() > 1 && with_tilde(s).starts_with('~') && s.starts_with('/'));
    if names {
        pn_model::places::rename(&mut p, |_, s| s.starts_with('/').then(|| format!("{}{}", if list { "" } else { "/" }, file_name(s))));
    }
    let (files, notes) = ix::export(&p, seq.id, f.format, &o)?;
    told &= files.iter().any(|x| names_home(&x.1, &home));
    Ok((files, notes, told))
}
/// The home folder stands in it: as text, or (AAF) as a URL in UTF-16.
pub(super) fn names_home(b: &[u8], home: &str) -> bool {
    let wide = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let url: String = home.bytes().map(|c| if c.is_ascii_alphanumeric() || b"/-._~".contains(&c) { (c as char).to_string() } else { format!("%{c:02X}") }).collect();
    let has = |n: &[u8]| !n.is_empty() && b.windows(n.len()).any(|w| w == n);
    String::from_utf8_lossy(b).contains(home) || b.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) && (has(&wide(home)) || has(&wide(&url)))
}
fn format_of(a: &Args, path: &std::path::Path) -> Option<(&'static ix::FormatInfo, String)> {
    let want = a.str("format").map(str::to_string).unwrap_or_else(|| file_ext(&path.to_string_lossy()));
    ix::FORMATS.iter().find(|f| f.export && (f.id == want || f.exts.contains(&want.as_str()))).map(|f| (f, want))
}
/// One file gets exactly the name that was asked for, several keep theirs beside it.
fn named(path: &std::path::Path, dir: &std::path::Path, files: Vec<&str>) -> Vec<std::path::PathBuf> {
    if files.len() == 1 { vec![path.to_path_buf()] } else { files.into_iter().map(|n| dir.join(n)).collect() }
}
/// The files that a call is going to write. What is wrong with it the command says itself.
pub(crate) fn names(app: &App, args: &Value) -> Vec<std::path::PathBuf> {
    let one = || -> Option<Vec<std::path::PathBuf>> {
        let a = Args::new(args.clone()).ok().filter(|a| a.op() == "export")?;
        let path = abs_path(a.str("path").filter(|s| !s.trim().is_empty())?);
        let seq = app.seq(&a).ok()?;
        if a.str("format") == Some("daw") {
            return Some(super::daw::names(&a, &path));
        }
        if a.str("format") == Some("vfx") {
            // (a folder: what is written first in it; its plates are asked about when they are written)
            return Some(vec![path.join("config.ocio")]);
        }
        let (f, want) = format_of(&a, &path)?;
        let (files, ..) = made(app, &a, &seq, f, &want, &path).ok()?;
        Some(named(&path, path.parent()?, files.iter().map(|x| &*x.0).collect()))
    };
    one().unwrap_or_default()
}
/// What a format takes beside the file; whatever else was given is refused, not left out.
fn out_takes(f: &ix::FormatInfo) -> &'static [&'static str] {
    match f.id {
        "srt" | "vtt" => &["track", "from", "to", "offset", "timed_for", "plain_text", "encoding"],
        "ass" => &["track", "from", "to", "offset", "timed_for", "language", "encoding"],
        "ttml" | "itt" | "imsc" | "ebutt" | "ebuttd" | "stl" => &["track", "from", "to", "offset", "timed_for", "language"],
        "scc" => &["track", "from", "to", "offset", "timed_for", "drop_frame"],
        "sbv" | "lrc" => &["track", "from", "to", "offset", "timed_for", "plain_text", "encoding"],
        "text" => &["track", "from", "to", "plain_text", "encoding"],
        "edl" => &["track"],
        "fcpxml" => &["version"],
        "marker_csv" | "clip_csv" | "shot_csv" | "ale" => &["encoding"],
        _ => &[],
    }
}
fn in_takes(f: &ix::FormatInfo) -> &'static [&'static str] {
    match (f.class, f.id) {
        (ix::Class::Subtitles, "scc" | "stl") => &["name", "offset", "timed_for", "rate"],
        (ix::Class::Subtitles, _) => &["name", "offset", "timed_for", "encoding"],
        (ix::Class::Markers, _) => &["offset", "encoding"],
        (_, "aaf") => &["name", "search", "extract", "of"],
        (_, "jianying") => &["name", "search"],
        _ => &["name", "search", "rate", "encoding", "of"],
    }
}
const ALL: [&str; 19] = ["of", "drop_frame", "extract", "track", "from", "to", "offset", "timed_for", "plain_text", "language", "encoding", "search", "rate", "version", "embed", "handles", "reference", "notes", "depth"];
fn only(a: &Args, f: &ix::FormatInfo, takes: &[&str], what: &str) -> Result<()> {
    let odd: Vec<&str> = ALL.into_iter().filter(|k| a.get(k).is_some_and(|v| !v.is_null()) && !takes.contains(k)).collect();
    ensure!(
        odd.is_empty() || pn_model::actor() == "person",
        "{what} of {} does not take {}{}; nothing was done",
        f.en,
        odd.join(", "),
        if takes.is_empty() { ": it holds the whole timeline".to_string() } else { format!(" (it takes {})", takes.join(", ")) }
    );
    Ok(())
}
/// Writes the sound that a document holds itself as files: those that are there already, whole, stay. What cannot be taken out, and why.
fn take_out(app: &App, bytes: &[u8], held: &[ix::Inside]) -> Result<(Vec<PathBuf>, Vec<String>)> {
    let (mut out, mut not) = (vec![], vec![]);
    for h in held {
        life::check()?;
        if std::fs::metadata(&h.path).is_ok_and(|m| m.is_file() && m.len() == h.whole()) {
            continue;
        }
        crate::files::allowed(app, &h.path, false)?;
        if let Some(d) = h.path.parent() {
            pn_base::ground::folder(d)?
        }
        let made = (|| {
            let o = pn_base::output::Output::create(&h.path, pn_base::output::Taken::Fail)?;
            let mut at = 0u64;
            ix::take_out(bytes, h, &mut |b: &[u8]| {
                life::check()?;
                o.write_all_at(b, at)?;
                at += b.len() as u64;
                Ok(())
            })?;
            o.commit_exactly()
        })();
        match made {
            Ok(f) => {
                crate::files::remember(app, &f);
                out.push(f)
            }
            Err(e) if life::check().is_err() => return Err(e),
            Err(e) => not.push(format!("{}: {e:#}", h.name)),
        }
    }
    Ok((out, not))
}
fn interchange(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "formats" => {
            let l: Vec<Value> = ix::FORMATS
                .iter()
                .map(|f| json!({"id": f.id, "name": f.en, "name_zh": f.zh, "extensions": f.exts, "about": f.class, "import": f.import, "export": f.export}))
                .collect();
            Ok(json!({"formats": l}).into())
        }
        "import" if a.str("kind") == Some("switcher") => super::switcher::import(app, c, a),
        "import" => {
            let path = abs_path(a.need("path")?);
            if let Some(why) = pn_engine::import::way_round(&path).filter(|_| path.exists()) {
                // (what is exported there is linked to it when it comes)
                app.returns.asked(&path);
                bail!("{why}")
            }
            let src = ix::SourceFile::open(&path)?;
            let kind = a.str("kind").map(str::to_string).unwrap_or(src.kind);
            let bytes = src.bytes;
            let mut whole = true;
            if let Some(f) = ix::Format::detect(&kind, &bytes) {
                only(a, f.info(), in_takes(f.info()), "import")?;
                whole = !matches!(f.info().class, ix::Class::Subtitles | ix::Class::Markers)
            }
            if whole {
                pn_model::fence::spelled(&bytes)?;
                // (in JSON a letter of a path may be written as a number)
                if matches!(ix::Format::detect(&kind, &bytes), Some(ix::Format::Otio | ix::Format::Jianying)) && let Ok(v) = serde_json::from_slice::<Value>(&bytes) {
                    pn_model::fence::spelled(v.to_string().as_bytes())?
                }
            }
            let rate = a.str("rate").map(|r| crate::reasons::frame_rate(r, "rate")).transpose()?;
            let r = rate.unwrap_or(app.project().default_rate);
            let target = match a.get("timeline") {
                Some(_) => Some(app.seq(a)?.id),
                None => None,
            };
            let probe = |p: &std::path::Path| pn_media::probe(p);
            let aaf = ix::Format::detect(&kind, &bytes) == Some(ix::Format::Aaf);
            let folder = a.str("extract").filter(|_| aaf).map(abs_path);
            let held = if aaf { ix::inside(&bytes, folder.as_deref().unwrap_or(std::path::Path::new("")))? } else { vec![] };
            let (mut out, mut not): (Vec<PathBuf>, Vec<String>) = Default::default();
            if folder.is_some() && a.bool("dry_run") != Some(true) {
                (out, not) = take_out(app, &bytes, &held)?
            }
            let opts = ix::ImportOptions {
                base_dir: Some(src.base_dir),
                search_roots: a.strings("search").iter().map(|s| abs_path(s)).collect(),
                probe: Some(&probe),
                rate,
                target,
                offset: a.dur("offset", r)?.unwrap_or_default(),
                timed_for: timed_for(a)?,
                encoding: a.str("encoding").map(encoding).transpose()?,
                name: a.str("name").unwrap_or("").into(),
                taken_out: folder.clone(),
                ..Default::default()
            };
            let project = a.str("of").map(abs_path);
            let timeline = ix::Format::detect(&kind, &bytes).filter(|f| f.info().class == ix::Class::Timeline);
            ensure!(project.is_none() || timeline.is_some(), "of is for timelines that another program exported");
            let came = match timeline {
                Some(f) => app.returns.of(project.as_deref(), &path, f)?.map(Arc::new),
                None => None,
            };
            let alike = |s: &Sequence| came.as_ref().is_some_and(|c| s.came.as_ref().is_some_and(|x| (&x.project, &x.program) == (&c.project, &c.program)));
            let earlier: Vec<String> = app.project().sequences.values().filter(|s| alike(s)).map(|s| format!("timeline:{}", s.id)).collect();
            let (rep, info) = app.mutate(a, &format!("Import {}", file_name(&path.to_string_lossy())), |p| {
                let rep = ix::import(p, &bytes, &kind, &opts)?;
                if let Some(id) = rep.sequences.first() {
                    p.active_sequence = *id;
                }
                if came.is_some() {
                    for id in &rep.sequences {
                        p.seq_mut(*id)?.came = came.clone()
                    }
                }
                Ok(rep)
            })?;
            let read = match ix::Format::detect(&kind, &bytes) {
                Some(f) if plain(f) => Some(read_as(&ix::read_as(&bytes, opts.encoding)?)),
                _ => None,
            };
            // of a timeline that a document has its own markers count too
            let p = app.project();
            let own: usize = if !whole { 0 } else { rep.sequences.iter().filter_map(|i| p.seq(*i)).map(|s| s.markers.len()).sum() };
            let info = match read {
                Some(r) => with(info, json!({"encoding": r})),
                None => info,
            };
            let info = if held.is_empty() {
                info
            } else {
                let size: u64 = held.iter().map(|h| h.bytes).sum();
                let mut v = json!({"held": held.len(), "bytes": size, "taken_out": out, "not_taken_out": not});
                if folder.is_none() {
                    v["hint"] = json!("the document holds sound itself, which is offline: import again with extract = a folder that it is written to");
                }
                with(info, json!({"inside": v}))
            };
            let info = match &came {
                Some(c) => with(info, json!({"linked": c, "earlier": earlier})),
                None => info,
            };
            let info = if rep.outside.is_empty() {
                info
            } else {
                with(info, json!({"outside": rep.outside, "hint": "media that the draft says to lie in these folders were not looked for: media_relink(op=auto, folders=[...], loose=true) links them by their names"}))
            };
            Ok(with(info, json!({"active": rep.sequences.first().map(|i| format!("timeline:{i}")), "timelines": rep.sequences.iter().map(|i| format!("timeline:{i}")).collect::<Vec<_>>(), "media_created": rep.media_created.len(), "media_updated": rep.media_updated.len(), "offline": rep.unresolved, "tracks": rep.tracks, "markers": rep.markers + own, "warnings": warnings(&rep.warnings)})).into())
        }
        _ => {
            let path = abs_path(a.need("path")?);
            let seq = app.seq(a)?;
            let want = a.str("format").map(str::to_string).unwrap_or_else(|| file_ext(&path.to_string_lossy()));
            if want == "daw" {
                let odd: Vec<&str> = ALL.into_iter().filter(|k| a.get(k).is_some_and(|v| !v.is_null()) && !super::daw::TAKES.contains(k)).collect();
                ensure!(odd.is_empty() || pn_model::actor() == "person", "a turnover does not take {} (it takes {}); nothing was done", odd.join(", "), super::daw::TAKES.join(", "));
                return super::daw::export(app, c, a, &seq, &path);
            }
            if want == "vfx" {
                const TAKES: [&str; 3] = ["from", "to", "handles"];
                let odd: Vec<&str> = ALL.into_iter().filter(|k| a.get(k).is_some_and(|v| !v.is_null()) && !TAKES.contains(k)).collect();
                ensure!(odd.is_empty() || pn_model::actor() == "person", "a shot folder does not take {} (it takes {}); nothing was done", odd.join(", "), TAKES.join(", "));
                return super::vfx::shot_folder(app, c, a, &seq, &path);
            }
            let (f, want) = format_of(a, &path).with_context(|| format!("'{want}' cannot be written; formats: {}", ix::FORMATS.iter().filter(|f| f.export).map(|f| f.id).collect::<Vec<_>>().join(", ")))?;
            let ext = file_ext(&path.to_string_lossy());
            ensure!(f.exts.contains(&ext.as_str()), "cannot write {}: {} needs a name that ends in {}", path.display(), f.en, f.exts.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(" or "));
            ensure!(want != "fcpxmld", "an .fcpxmld bundle cannot be written; use .fcpxml, which the same applications read");
            only(a, f, out_takes(f), "export")?;
            let captions = f.class == ix::Class::Subtitles;
            let track = a.track("track", &seq)?;
            if captions && pn_model::actor() != "person" {
                super::params::subtitle_track(&seq, track)?;
            }
            if captions {
                crate::nested::captions_told(&app.project(), &seq, seq.subs.iter().map(|t| t.clips.len()).sum(), "interchange op=export")?;
            }
            let (files, notes, told) = made(app, a, &seq, f, &want, &path)?;
            // (what comes back by it is also of those who made this film)
            match captions {
                true => crate::makers::captions_of(&seq, &track.map_or_else(|| seq.subs.iter().map(|t| t.id).collect(), |t| vec![t])),
                false => crate::makers::film_of(&app.project(), &seq),
            }
            let dir = path.parent().context("path needs a folder")?;
            let overwrite = a.bool("overwrite").unwrap_or(false);
            let named: Vec<(std::path::PathBuf, &Vec<u8>)> = named(&path, dir, files.iter().map(|x| &*x.0).collect()).into_iter().zip(files.iter().map(|x| &x.1)).collect();
            for (p, _) in &named {
                crate::files::allowed(app, p, overwrite)?;
            }
            if a.bool("dry_run") != Some(true) {
                // they are one document
                life::whole(|| {
                    pn_base::ground::folder(dir)?;
                    for (p, b) in &named {
                        if let Some(d) = p.parent() {
                            pn_base::ground::folder(d)?;
                        }
                        crate::files::put(app, a, p, b)?;
                    }
                    Ok(())
                })?;
            }
            let mut v = json!({"files": named.iter().map(|x| &x.0).collect::<Vec<_>>(), "format": f.id, "timeline": format!("timeline:{}", seq.id), "name": seq.name, "warnings": warnings(&notes)});
            if told {
                v["private"] = json!("the file names media by their paths on this Mac, the user's name is in them; paths=names leaves them out");
            }
            if let (true, Some(t)) = (captions, seq.subs.iter().find(|t| track.map_or(!t.clips.is_empty(), |id| id == t.id))) {
                v["track"] = json!(seq.track_label(t.id));
                // those that are in the file: of a range what lies in it, cut where it begins and ends
                let (from, to) = crate::there::range(app, a, &seq)?;
                let (from, to) = (from.unwrap_or(Time::ZERO), to.unwrap_or(Time::MAX));
                let inside: Vec<&ClipRef> = t.clips.iter().filter(|c| c.enabled && c.start < to && c.end() > from).collect();
                v["count"] = json!(inside.len());
                let cut: Vec<String> = inside.iter().filter(|c| c.start < from || c.end() > to).map(|c| cid(c.id)).collect();
                if !cut.is_empty() {
                    v["cut_at_edges"] = json!(cut)
                }
                if inside.is_empty() && pn_model::actor() != "person" {
                    crate::value::warn(format!("no caption of {} lies in the range: there is none in the file", seq.track_label(t.id)))
                }
            }
            Ok(v.into())
        }
    }
}
