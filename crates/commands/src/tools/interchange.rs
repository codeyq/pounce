use super::*;
use pn_interchange as ix;
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "interchange", title: "Exchange with other applications", zh: "与其他软件交换", core: false, ro: false, destr: true, idem: false, ops: &["formats", "import", "export"],
            desc: "Timelines, subtitles, markers and media lists from and for other applications. op=formats lists them (EDL, FCPXML, Final Cut 7 XML, OpenTimelineIO, SRT, VTT, ASS, TTML, iTT, EBU STL, marker and shot lists, ALE) ; import(path, kind?, name?, search?:[folders], rate?, offset?) reads a file into the project and reports what could not be taken over ; export(path, format?, timeline?, track?, overwrite?, version?) writes the timeline; format defaults to the file extension. paths=names writes file names only: the paths of this Mac, with the user's name in them, stay at home (default for lists and EDL; timelines for other applications name media by path so that they are found, paths=names leaves that out).",
            schema: || obj(json!({"path": st("File."), "format": st("Format id for export (see op=formats)."), "kind": st("Format id for import when the content is ambiguous."), "name": st("Name of the new timeline."), "search": strs("Folders searched for media."), "rate": st("Frame rate of documents that do not state one."), "offset": dur_s("Added to subtitle and marker times."), "track": st("Only this video or subtitle track."), "from": time_s(), "to": time_s(), "timed_for": st("Subtitles: frame rate they were (or will be) timed for, when it is not the timeline's."), "encoding": en(ENCODINGS, "Text encoding (import: detected)."), "plain_text": boolean("Subtitles without style tags."), "language": st("Subtitle language, e.g. zh-Hans."), "overwrite": boolean("Replace an existing file."), "paths": en(&["full", "names"], "Media by their paths on this Mac, or by name only."), "version": en(&["1.10", "1.11", "1.12", "1.13", "1.14"], "FCPXML: for applications that read it (default 1.10, Final Cut Pro 10.6 and later)."), "timeline": tl_s()})), run: interchange }.into(),
    ]
}
fn warnings(w: &[ix::Warning]) -> Vec<String> {
    w.iter().map(|w| w.to_string()).collect()
}
const ENCODINGS: &[&str] = &["utf8", "utf8_bom", "utf16le", "utf16be", "gb18030", "euc_kr", "big5", "shift_jis", "euc_jp", "windows1252"];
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
/// In which encoding a text was read, for the answer: how that was known, how sure it is, and what else it can be (said with `encoding`).
pub(super) fn read_as(r: &ix::ReadAs) -> Value {
    let id = |e: ix::Encoding| ENCODINGS.iter().find(|n| encoding(n).is_ok_and(|x| x == e)).copied().unwrap_or("");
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
    let home = home_dir().to_string_lossy().into_owned();
    let mut told = !names && pn_model::places::list(&p).keys().any(|(k, s)| k.read() && home.len() > 1 && with_tilde(s).starts_with('~') && s.starts_with('/'));
    if names {
        pn_model::places::rename(&mut p, |_, s| s.starts_with('/').then(|| format!("{}{}", if list { "" } else { "/" }, file_name(s))));
    }
    let (files, notes) = ix::export(&p, seq.id, f.format, &o)?;
    told &= files.iter().any(|x| String::from_utf8_lossy(&x.1).contains(&home));
    Ok((files, notes, told))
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
        "ttml" | "itt" => &["track", "from", "to", "offset", "timed_for", "language"],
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
        (ix::Class::Subtitles, _) => &["name", "offset", "timed_for", "encoding"],
        (ix::Class::Markers, _) => &["offset", "encoding"],
        _ => &["name", "search", "rate", "encoding"],
    }
}
fn only(a: &Args, f: &ix::FormatInfo, takes: &[&str], what: &str) -> Result<()> {
    const ALL: [&str; 11] = ["track", "from", "to", "offset", "timed_for", "plain_text", "language", "encoding", "search", "rate", "version"];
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
fn interchange(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "formats" => {
            let l: Vec<Value> = ix::FORMATS
                .iter()
                .map(|f| json!({"id": f.id, "name": f.en, "name_zh": f.zh, "extensions": f.exts, "about": f.class, "import": f.import, "export": f.export}))
                .collect();
            Ok(json!({"formats": l}).into())
        }
        "import" => {
            let path = abs_path(a.need("path")?);
            let src = ix::SourceFile::open(&path)?;
            let kind = a.str("kind").map(str::to_string).unwrap_or(src.kind);
            let bytes = src.bytes;
            let mut whole = true;
            if let Some(f) = ix::Format::detect(&kind, &bytes) {
                only(a, f.info(), in_takes(f.info()), "import")?;
                whole = !matches!(f.info().class, ix::Class::Subtitles | ix::Class::Markers)
            }
            if whole {
                pn_model::fence::spelled(&bytes)?
            }
            let rate = a.str("rate").map(|r| crate::reasons::frame_rate(r, "rate")).transpose()?;
            let r = rate.unwrap_or(app.project().default_rate);
            let target = match a.get("timeline") {
                Some(_) => Some(app.seq(a)?.id),
                None => None,
            };
            let probe = |p: &std::path::Path| pn_media::probe(p);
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
                ..Default::default()
            };
            let (rep, info) = app.mutate(a, &format!("Import {}", file_name(&path.to_string_lossy())), |p| {
                let rep = ix::import(p, &bytes, &kind, &opts)?;
                if let Some(id) = rep.sequences.first() {
                    p.active_sequence = *id;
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
            Ok(with(info, json!({"active": rep.sequences.first().map(|i| format!("timeline:{i}")), "timelines": rep.sequences.iter().map(|i| format!("timeline:{i}")).collect::<Vec<_>>(), "media_created": rep.media_created.len(), "media_updated": rep.media_updated.len(), "offline": rep.unresolved, "tracks": rep.tracks, "markers": rep.markers + own, "warnings": warnings(&rep.warnings)})).into())
        }
        _ => {
            let path = abs_path(a.need("path")?);
            let seq = app.seq(a)?;
            let want = a.str("format").map(str::to_string).unwrap_or_else(|| file_ext(&path.to_string_lossy()));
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
            let dir = path.parent().context("path needs a folder")?;
            let overwrite = a.bool("overwrite").unwrap_or(false);
            let named: Vec<(std::path::PathBuf, &Vec<u8>)> = named(&path, dir, files.iter().map(|x| &*x.0).collect()).into_iter().zip(files.iter().map(|x| &x.1)).collect();
            for (p, _) in &named {
                crate::files::allowed(app, p, overwrite)?;
            }
            if a.bool("dry_run") != Some(true) {
                // they are one document
                life::whole(|| {
                    std::fs::create_dir_all(dir)?;
                    for (p, b) in &named {
                        if let Some(d) = p.parent() {
                            std::fs::create_dir_all(d)?;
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
