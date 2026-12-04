//! Nothing silent (E-3): what a timeline uses and a format loses is in the report, for every format, on random timelines.
use crate::audit::{Feature, inventory};
use crate::common::{Can, Rng, check, project, seeds};
use crate::{ExportOptions, Format, ImportOptions, Warning, export, import};
use pn_model::*;
use std::collections::BTreeMap;

const FORMATS: [Format; 6] = [Format::Otio, Format::Edl, Format::Xmeml, Format::Fcpxml, Format::ClipCsv, Format::Aaf];
/// Losses that the writers describe more closely than by the feature's name.
const CLOSER: &[(Feature, &str)] = &[
    (Feature::Links, "links between"),
    (Feature::Links, "sound that is not linked"),
    (Feature::Titles, "title"),
    (Feature::TitleStyle, "title"),
    (Feature::SubtitleStyle, "caption"),
    (Feature::Compounds, "nested timelines"),
    (Feature::Compounds, "timelines"),
    (Feature::Multicams, "multicam"),
    (Feature::Multicams, "nested timelines"),
    (Feature::Position, "position"),
    (Feature::SpeedRamps, "ramp"),
    (Feature::Speed, "ramp"),
    (Feature::Reverse, "ramp"),
    (Feature::VideoFades, "fade"),
    (Feature::MutedTracks, "hidden or muted tracks"),
    (Feature::MutedTracks, "hidden tracks"),
    (Feature::Wipes, "transitions other than dissolves"),
    (Feature::OtherTransitions, "transitions other than dissolves"),
    (Feature::Dissolves, "without source frames"),
    (Feature::Wipes, "without source frames"),
    (Feature::OtherTransitions, "without source frames"),
    (Feature::AudioCrossfades, "without source frames"),
    (Feature::AudioCrossfades, "sound clips of nested timelines"),
    (Feature::AudioTracks, "sound clips of nested timelines"),
    (Feature::AudioFades, "sound clips of nested timelines"),
    (Feature::Volume, "sound clips of nested timelines"),
    (Feature::Pan, "sound clips of nested timelines"),
    (Feature::Links, "sound clips of nested timelines"),
    (Feature::TransitionPlacement, "source frames"),
    (Feature::TransitionPlacement, "sound clips of nested timelines"),
    (Feature::MutedTracks, "subtitle tracks"),
    (Feature::TimelineMarkers, "markers of a multicam"),
    (Feature::MarkerNotes, "markers of a multicam"),
    (Feature::MarkerRanges, "markers of a multicam"),
    (Feature::Chapters, "markers of a multicam"),
    (Feature::Blend, "blend mode"),
    (Feature::TimelineMarkers, "timeline markers"),
    (Feature::TimelineMarkers, "markers of a timeline without clips"),
    (Feature::MarkerColors, "markers of a timeline without clips"),
    (Feature::ClipNotes, "notes of"),
    (Feature::SubFrameEdits, "between two frames"),
    (Feature::Grades, "grades: only what a CDL"),
    (Feature::AudioTracks, "sounds that stand still"),
    (Feature::AudioFades, "sounds that stand still"),
    (Feature::AudioCrossfades, "sounds that stand still"),
    (Feature::Volume, "sounds that stand still"),
    (Feature::Pan, "sounds that stand still"),
    (Feature::MarkerColors, "clip markers"),
    (Feature::MarkerNotes, "clip markers"),
    (Feature::MarkerRanges, "clip markers"),
    (Feature::MarkerKeywords, "clip markers"),
    (Feature::SpeedRamps, "speeds that change"),
    (Feature::Subtitles, "subtitles"),
    (Feature::SubtitleTrackNames, "subtitles"),
    (Feature::SubtitleStyle, "subtitles"),
    (Feature::TrackStrip, "faders of tracks"),
];
fn reported(f: Feature, warnings: &[Warning]) -> bool {
    warnings.iter().any(|w| w.what == f.text() || CLOSER.iter().any(|(g, text)| *g == f && w.what.contains(text)))
}
#[test]
fn carried_or_reported() {
    let mut silent = BTreeMap::new();
    for seed in seeds(120) {
        for f in FORMATS {
            let mut rng = Rng(seed);
            let flat = matches!(f, Format::Edl | Format::ClipCsv);
            // a clip that is left out takes what it has with it
            let can = Can {
                multicam: seed % 2 == 0 && !flat,
                nested: !flat,
                disabled: !matches!(f, Format::Edl | Format::Aaf),
                titles: f != Format::Aaf,
                switched_off: f == Format::Otio,
                ..Can::ALL
            };
            let (mut p, id) = project(&mut rng, can);
            // (an AAF has no hidden and muted tracks: what lies on them is left out with them)
            for s in p.sequences.values_mut().filter(|_| f == Format::Aaf) {
                std::sync::Arc::make_mut(s).tracks_mut().for_each(|t| std::sync::Arc::make_mut(t).muted = false)
            }
            let before = inventory(&p, &p.sequences[&id], true);
            let Ok((files, out)) = export(&p, id, f, &ExportOptions::default()) else { panic!("seed {seed} {f:?}") };
            let mut q = Project { sequences: Default::default(), active_sequence: 0, ..p.clone() };
            let mut warnings = out;
            let mut after = vec![];
            for (_, bytes) in &files {
                let r = import(&mut q, bytes, f.id(), &ImportOptions::default()).unwrap_or_else(|e| panic!("seed {seed} {f:?}: {e:#}"));
                warnings.extend(r.warnings);
                after.extend(r.sequences.iter().map(|s| inventory(&q, &q.sequences[s], true)));
            }
            check(&q);
            for x in Feature::ALL.iter().filter(|x| before.has(**x) && !after.iter().any(|a| a.has(**x))) {
                if !reported(*x, &warnings) {
                    silent
                        .entry(format!("{f:?} loses {x:?}"))
                        .or_insert((seed, warnings.iter().map(|w| w.to_string()).collect::<Vec<_>>()));
                }
            }
        }
    }
    assert!(silent.is_empty(), "{silent:#?}");
}
