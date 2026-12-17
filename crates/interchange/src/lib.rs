//! Timeline, subtitle and list interchange. Readers build a draft of the project and hand it over only when it is complete and valid; writers are
//! deterministic. Whatever one side has and the other cannot express is in the warnings, never silently lost (E-3).
#![forbid(unsafe_code)]

#[cfg(test)]
extern crate self as pn_interchange;
#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod common;

mod aaf;
mod audit;
mod build;
mod bundle;
pub mod amf;
pub mod cdl;
mod clock;
pub mod crs;
mod edl;
mod exact;
mod fcpxml;
mod format;
pub mod gpx;
mod ids;
mod jianying;
mod labels;
#[cfg(test)]
mod matrix;
mod media;
mod notes;
mod otio;
pub mod report;
pub mod review;
pub mod screenplay;
mod resolved;
pub mod subtitle;
mod table;
mod text;
mod transitions;
mod url;
mod vivid;
mod walk;
mod xmeml;
mod xml;
pub mod xmp;

pub use aaf::{AafOptions, Inside, Piece, export_aaf, inside, take_out};
pub use bundle::SourceFile;
pub use clock::Clock;
pub use edl::edl_counts;
pub use fcpxml::FcpxmlVersion;
pub use format::{Class, FORMATS, Format, FormatInfo};
pub use media::Unresolved;
pub use notes::{Outcome, Warning};
pub use pn_cea::stream::Stream as ClosedCaptions;
pub use text::{Encoding, How, ReadAs};
pub use vivid::{vivid_from_xml, vivid_to_xml};

use build::Import;
use notes::Notes;
use pn_base::*;
use pn_model::*;
use std::path::{Path, PathBuf};

/// Reads a media file's properties; supplied by the caller because this crate does not open media.
pub type Probe<'a> = &'a dyn Fn(&Path) -> Result<MediaInfo>;

#[derive(Clone, Default)]
pub struct ImportOptions<'a> {
    /// Folder that relative media paths count from.
    pub base_dir: Option<PathBuf>,
    /// Folders searched for media that is not where the document says.
    pub search_roots: Vec<PathBuf>,
    pub probe: Option<Probe<'a>>,
    /// Frame rate of documents that do not state one (EDL, lists); None = the project's.
    pub rate: Option<FrameRate>,
    /// Timeline that receives subtitles and markers; None = the active one, created when there is none.
    pub target: Option<Id>,
    /// Added to subtitle and marker times.
    pub offset: Time,
    /// Frame rate subtitle times were made for, when it is not the timeline's: they are rescaled.
    pub timed_for: Option<FrameRate>,
    /// Files of 29.97 that do not say how they count (EBU STL) leave out numbers.
    pub drop_frame: bool,
    /// Text encoding; None = detect.
    pub encoding: Option<Encoding>,
    /// Bin for new media and timelines.
    pub bin: Id,
    /// Name for the new timeline; "" = the document's.
    pub name: String,
    /// Folder that sound which the document holds itself was taken out to (`inside`).
    pub taken_out: Option<PathBuf>,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct ImportReport {
    /// Timelines created, or the one that received subtitles or markers. Nested timelines are not listed.
    pub sequences: Vec<Id>,
    /// New media items, found or offline.
    pub media_created: Vec<Id>,
    /// Offline media among them.
    pub unresolved: Vec<Unresolved>,
    /// Media that were there already and got metadata.
    pub media_updated: Vec<Id>,
    /// Subtitle tracks created.
    pub tracks: Vec<Id>,
    /// Markers created.
    pub markers: usize,
    /// Folders in which a draft says that its media lie and that were not looked into: they are outside of its own, and nobody named them (`search_roots`).
    pub outside: Vec<String>,
    pub warnings: Vec<Warning>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExportOptions {
    /// Base of the file names; "" = the timeline's name.
    pub name: String,
    /// EDL: one video track. Subtitles: one subtitle track. None = all video tracks, the first subtitle track.
    pub track: Option<Id>,
    pub fcpxml: FcpxmlVersion,
    /// Lists: separated by tabs instead of commas.
    pub tabs: bool,
    /// Subtitles: only this range of the timeline, counted from its start.
    pub range: Option<(Time, Time)>,
    /// Subtitles: added to all times.
    pub offset: Time,
    /// Subtitles: frame rate of the copy they are for, when it is not the timeline's: times are rescaled.
    pub timed_for: Option<FrameRate>,
    /// Subtitles: the time code that the movie they lie beside begins with; None = what the timeline shows there.
    pub timecode: Option<Clock>,
    /// Subtitles and lists.
    pub encoding: Encoding,
    /// Subtitles: without style tags.
    pub plain_text: bool,
    /// SCC: time code of 29.97 that leaves out numbers; None = as the timeline counts.
    pub drop_frame: Option<bool>,
    /// Subtitles: BCP 47 language tag.
    pub language: String,
}

/// The document of a draft of JianYing or CapCut: a file that is called as it is, or the one in a folder.
pub fn draft_in(path: &Path) -> Option<PathBuf> {
    jianying::document(path)
}
/// The cells of a table (CSV, TSV and other separators), its names first.
pub fn cells(bytes: &[u8]) -> Result<Vec<Vec<String>>> {
    cells_as(bytes, None)
}
/// The same of a table in an encoding that somebody said.
pub fn cells_as(bytes: &[u8], stated: Option<Encoding>) -> Result<Vec<Vec<String>>> {
    table::cells(bytes, stated)
}
/// The text of a document in whatever encoding it is.
pub fn decode(bytes: &[u8]) -> Result<String> {
    Ok(text::decode(bytes, None)?.text)
}
/// In which encoding the text of a document is read.
pub fn read_as(bytes: &[u8], stated: Option<Encoding>) -> Result<ReadAs> {
    Ok(text::decode(bytes, stated)?.read)
}
/// Reads a document into the project. `kind` is a format id or a file extension, "" to go by the content. On error the project is unchanged.
pub fn import(project: &mut Project, bytes: &[u8], kind: &str, opts: &ImportOptions) -> Result<ImportReport> {
    let format = Format::detect(kind, bytes).with_context(|| format!("'{kind}' is not a known interchange format"))?;
    ensure!(format.info().import, "{} cannot be imported", format.info().en);
    ensure!(opts.bin == 0 || project.bins.iter().any(|b| b.id == opts.bin), "no bin with id {}", opts.bin);
    let mut draft = project.clone();
    let mut report = read(&mut draft, bytes, format, opts).with_context(|| format!("cannot import {}", format.info().en))?;
    // a document may say what no project can hold: it is put right by the rules of opening, and said
    if !load::beyond(project, &draft).is_empty() {
        for what in load::settle(&mut draft, project.minor <= FORMAT_MINOR).context("the document does not make a valid timeline")? {
            report.warnings.push(Warning { outcome: Outcome::Repaired, what: "a value that no project can hold".into(), count: 1, first: what });
        }
    }
    let before = validate::validate(project);
    let broken: Vec<String> = validate::validate(&draft).into_iter().filter(|e| !before.contains(e)).collect();
    ensure!(broken.is_empty(), "the document does not make a valid timeline: {}", broken.join("; "));
    ensure!(report.sequences.iter().all(|id| draft.sequences.contains_key(id)), "the document does not make a valid timeline");
    *project = draft;
    Ok(report)
}
fn read(p: &mut Project, bytes: &[u8], format: Format, opts: &ImportOptions) -> Result<ImportReport> {
    let mut imp = Import::new(p, opts);
    match format {
        Format::Otio | Format::Otiod => otio::read(bytes, &mut imp)?,
        Format::Otioz => otio::read(&bundle::content(bytes)?, &mut imp)?,
        Format::Edl => edl::read(bytes, &mut imp)?,
        Format::Aaf => aaf::read(bytes, &mut imp)?,
        Format::Xmeml => xmeml::read(bytes, &mut imp)?,
        Format::Fcpxml => fcpxml::read(bytes, &mut imp)?,
        Format::ClipCsv => table::read_clips(bytes, &mut imp)?,
        Format::Ale => return table::read_ale(p, bytes, imp),
        Format::Jianying => {
            // what it does not find by its place is looked for in its own folder by name
            let roots = opts.base_dir.iter().chain(&opts.search_roots).cloned().collect();
            let own = ImportOptions { search_roots: roots, ..opts.clone() };
            let mut imp = Import::new(p, &own);
            imp.places = jianying::Places::new(opts.base_dir.as_deref(), &opts.search_roots);
            jianying::read(bytes, &mut imp)?;
            return imp.finish(p);
        }
        Format::MarkerEdl | Format::MarkerCsv => {
            let (id, mut report) = target(p, &imp)?;
            let s = p.seq(id).context("no timeline")?.clone();
            let found = match format {
                Format::MarkerCsv => table::read_markers(bytes, &s, &mut imp)?,
                _ => edl::read_markers(bytes, &s, &mut imp)?,
            };
            report.markers = add_markers(p, id, found, opts.offset, &mut imp.notes)?;
            report.warnings = imp.notes.into_vec();
            return Ok(report);
        }
        _ if format.info().class == Class::Subtitles => {
            let (id, mut report) = target(p, &imp)?;
            let clock = p.seq(id).map(|s| Clock::of(s)).context("no timeline")?;
            // (what counts 30 frames counts those of the timeline, where it is of 29.97, and as it does)
            let own = Some(clock).filter(|c| format == Format::Stl && clock::can_drop(c.rate));
            let own = ImportOptions { rate: opts.rate.or(own.map(|c| c.rate)), drop_frame: opts.drop_frame || own.is_some_and(|c| c.drop), ..opts.clone() };
            let (mut list, mut found) = subtitle::parse(bytes, format, &own)?;
            // time codes that are those of the programme count from its own: where the timeline shows the same, the caption is seen
            let start = list.labels.map_or(Time::ZERO, |(rate, drop)| rate.from_frame(clock.counted(rate, drop).start));
            if start > Time::ZERO && list.cues.iter().all(|c| c.start >= start) {
                list.cues.iter_mut().for_each(|c| (c.start, c.end) = (c.start - start, c.end - start));
                found.push(Warning { outcome: Outcome::Assumed, what: "time codes are those of the timeline".into(), count: 1, first: clock.label(0) });
            }
            // formats that count frames say for which rate
            let (tracks, placed) = subtitle::to_track(p, id, &list, &opts.name, opts.offset, opts.timed_for)?;
            report.tracks = tracks;
            report.warnings = found.into_iter().chain(placed).collect();
            return Ok(report);
        }
        _ => bail!("{} cannot be imported", format.info().en),
    }
    imp.finish(p)
}
/// The timeline that receives subtitles or markers, with a report that names it.
fn target(p: &mut Project, imp: &Import) -> Result<(Id, ImportReport)> {
    let id = match imp.opts.target {
        Some(id) => id,
        None if p.active().is_some() => p.active_sequence,
        None => {
            let (width, height) = imp.size;
            let name = if imp.opts.name.is_empty() { "Timeline 1".to_string() } else { imp.opts.name.clone() };
            let video = Track { id: p.new_id(), name: "V1".into(), ..Default::default() };
            p.add_sequence(Sequence {
                name,
                rate: imp.rate,
                width,
                height,
                bin: imp.opts.bin,
                video: vec![video.into()],
                ..Default::default()
            })
        }
    };
    ensure!(p.seq(id).is_some(), "no timeline with id {id}");
    Ok((id, ImportReport { sequences: vec![id], ..Default::default() }))
}
fn add_markers(p: &mut Project, seq: Id, mut list: Vec<Marker>, offset: Time, notes: &mut Notes) -> Result<usize> {
    let rate = p.seq(seq).context("no timeline")?.rate;
    for m in &mut list {
        m.t = rate.snap(m.t + offset);
    }
    let before = list.len();
    list.retain(|m| m.t.0 >= 0);
    if list.len() < before {
        notes.add_many(Outcome::Dropped, "markers before the timeline", before - list.len(), "");
    }
    ids::renumber_markers(p, &mut list);
    let count = list.len();
    let s = p.seq_mut(seq)?;
    s.markers.extend(list);
    s.markers.sort_by_key(|m| m.t);
    Ok(count)
}
fn hides_markers(p: &Project, seq: Id) -> bool {
    let off = |s: &Sequence| s.markers.iter().chain(s.tracks().flat_map(|t| &t.clips).flat_map(|c| &c.markers)).any(|m| m.off);
    p.seq(seq).is_some_and(|s| off(s)) || p.sequences.values().any(|s| off(s))
}
fn without_hidden_markers(p: &Project) -> Project {
    let mut p = p.clone();
    let ids: Vec<Id> = p.sequences.keys().copied().collect();
    for id in ids {
        let Ok(s) = p.seq_mut(id) else { continue };
        s.markers.retain(|m| !m.off);
        for t in s.tracks_mut().filter(|t| t.clips.iter().any(|c| c.markers.iter().any(|m| m.off))) {
            for c in &mut std::sync::Arc::make_mut(t).clips {
                if c.markers.iter().any(|m| m.off) {
                    std::sync::Arc::make_mut(c).markers.retain(|m| !m.off)
                }
            }
        }
    }
    p
}
/// Writes a timeline as (file name, bytes) pairs, with what the format could not take.
pub fn export(project: &Project, seq: Id, format: Format, opts: &ExportOptions) -> Result<(Vec<(String, Vec<u8>)>, Vec<Warning>)> {
    ensure!(format.info().export, "{} cannot be exported", format.info().en);
    ensure!(project.seq(seq).is_some(), "no timeline with id {seq}");
    let mut notes = Notes::default();
    // hidden markers stay at home
    let shown;
    let project = if hides_markers(project, seq) {
        for s in walk::timelines(project, seq).into_iter().filter(|_| format.info().class != Class::Subtitles) {
            let off = s.markers.iter().chain(s.tracks().flat_map(|t| &t.clips).flat_map(|c| &c.markers)).filter(|m| m.off).count();
            if off > 0 {
                notes.add_many(Outcome::Dropped, "disabled markers", off, &s.name);
            }
        }
        shown = without_hidden_markers(project);
        &shown
    } else {
        project
    };
    // OpenTimelineIO takes everything as it is; other formats have no disabled parameters
    let seen;
    let project = if matches!(format, Format::Otio | Format::Otioz | Format::Otiod) {
        project
    } else {
        seen = resolved::resolved(project, seq, &mut notes);
        &seen
    };
    let s = project.seq(seq).context("no timeline")?;
    let name = file_base(if opts.name.is_empty() { &s.name } else { &opts.name });
    let files = match format {
        Format::Otio => vec![(format!("{name}.otio"), otio::write(project, s, &mut notes)?)],
        Format::Otioz | Format::Otiod => {
            notes.assumed("the bundle refers to the media files, it does not contain them", "");
            bundle::write(&name, format, otio::write(project, s, &mut notes)?)?
        }
        Format::Edl => edl::write(project, s, opts.track, &mut notes)?
            .into_iter()
            .map(|(part, text)| (format!("{name}{part}.edl"), text.into_bytes()))
            .collect(),
        Format::Xmeml => vec![(format!("{name}.xml"), xmeml::write(project, s, &mut notes)?)],
        Format::Aaf => vec![(format!("{name}.aaf"), aaf::bytes(project, s, &mut notes)?)],
        Format::Fcpxml => {
            let placed = s.subs.iter().flat_map(|t| &t.clips).filter(|c| c.enabled && subtitle::moved(c)).count();
            if placed > 0 {
                notes.add_many(Outcome::Dropped, "transforms of captions", placed, &s.name);
            }
            vec![(format!("{name}.fcpxml"), fcpxml::write(project, s, opts.fcpxml, &mut notes)?)]
        }
        Format::MarkerEdl => vec![(format!("{name}.edl"), edl::write_markers(s, &mut notes).into_bytes())],
        Format::MarkerCsv | Format::ClipCsv | Format::ShotCsv | Format::Ale => {
            let text = match format {
                Format::MarkerCsv => table::write_markers(s, opts.tabs, &mut notes),
                Format::ClipCsv => table::write_clips(project, s, opts.tabs, &mut notes),
                Format::ShotCsv => table::write_shots(project, s, opts.tabs, &mut notes),
                _ => table::write_ale(project, s, &mut notes),
            };
            let ext = if opts.tabs && format != Format::Ale { "tsv" } else { format.ext() };
            vec![(format!("{name}.{ext}"), text::encode(&text, opts.encoding)?)]
        }
        _ if format.info().class == Class::Subtitles => {
            let t = match opts.track {
                Some(id) => s.subs.iter().find(|t| t.id == id).with_context(|| format!("no subtitle track with id {id}"))?,
                None => s.subs.iter().find(|t| !t.clips.is_empty()).context("the timeline has no captions")?,
            };
            for o in s.subs.iter().filter(|o| o.id != t.id && !o.clips.is_empty() && opts.track.is_none()) {
                notes.add_many(Outcome::Dropped, "captions of other tracks", o.clips.len(), s.track_label(o.id));
            }
            if t.muted {
                notes.assumed("captions of a hidden track are meant", s.track_label(t.id));
            }
            let at = |c: &ClipRef| s.rate.timecode(s.rate.to_frame_round(c.start + s.start_tc), s.drop_frame);
            for c in &t.clips {
                if !c.enabled {
                    notes.dropped("disabled captions", at(c))
                } else if subtitle::moved(c) {
                    notes.dropped("transforms of captions", at(c))
                }
            }
            let mut list = subtitle::from_track(s, t);
            if !opts.language.is_empty() {
                list.language = opts.language.clone();
            }
            vec![(format!("{name}.{}", format.ext()), subtitle::write_noted(&list, format, opts, &mut notes)?)]
        }
        _ => bail!("{} cannot be exported", format.info().en),
    };
    Ok((files, notes.into_vec()))
}
/// A name that every file system takes.
fn file_base(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let clean = clean.trim().trim_matches('.');
    let end = (0..=clean.len().min(180)).rev().find(|i| clean.is_char_boundary(*i)).unwrap_or(0);
    if end == 0 { "timeline".into() } else { clean[..end].into() }
}
/// What is said of a file for others that has the recordings and not what covers somebody in them.
pub fn uncovered() -> &'static str {
    audit::Feature::Mosaics.text()
}
