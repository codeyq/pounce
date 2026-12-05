//! A timeline as an AAF composition ("AAF Edit Protocol", AMWA): a composition package with a slot for every picture track and for every channel of a sound
//! track, a master package for every medium, file packages with where the files are (or the sound itself), and tapes where a medium says its timecode.
use super::cfb::{self, Content, Guid};
use super::model::{class_id, dictionary, model, type_id};
use super::read::{AMPLITUDE, OFFSETS, PAN_VALUE, RATIO};
use super::store::{Obj, Path, Prop, Table, auid, indirect, ratio, storage};
use crate::exact::time_ratio;
use crate::audit::{Feature, inventory};
use crate::notes::{Notes, Outcome};
use crate::walk::{joint_frames, joints, place};
use crate::{transitions, url};
use pn_base::*;
use pn_model::*;
use pn_model::crossfade::{self, Cross};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io::{Seek, Write};
use std::path::PathBuf;

/// What an AAF has a place for, and what is told by a closer word than that of the list.
const CARRIED: &[Feature] = {
    use Feature::*;
    &[
        StartTimecode, TimelineMarkers, MarkerRanges, MarkerNotes, MarkerColors, MarkerKeywords, MarkerDrawings, Chapters, Cues, Subtitles, SubtitleStyle, SubtitleTrackNames, TrackNames, SoundTrackNames, MutedTracks, TrackStrip, AudioTracks,
        DisabledClips, Titles, TitleStyle, TitleStroke, TitleShadow, TitleBox, TitleLine, TitleAnimation, Generators, Adjustments, Compounds, Multicams, Streams, ChannelModes, ChannelOrder, Speed, Reverse, Freeze, SpeedRamps, VolumeKeys,
        PanKeys, EasedKeys, HoldKeys, Volume, Pan, AudioFades, FadeCurves, AudioEffects, Dissolves, Wipes, OtherTransitions, AudioCrossfades, TransitionParams, TransitionPlacement, SubFrameEdits,
    ]
};
/// What Pounce says beside what others read: the slots of a track of several channels, kinds and settings of transitions, markers, mixes.
pub(super) const TRACK: &str = "Pounce Track";
pub(super) const TRANSITION: &str = "Pounce Transition";
pub(super) const MARKER: &str = "Pounce Marker";
pub(super) const MIX: &str = "Pounce Mix";
pub(super) const CLIP: &str = "Pounce Clip";
/// Where the source of a clip begins, to the tick, where it lies between two units.
pub(super) const SOURCE: &str = "Pounce Source";
/// A transition of sound that is the fade of a clip.
pub(super) const FADE: &str = "fade";
/// Where a clip of sound begins and ends, and where its source begins, to the tick, where they lie between two units.
pub(super) const PLACE: &str = "Pounce Place";
/// A transition of sound at the head of a clip that meets another inside the clip before, with no room left for it in the document at all.
pub(super) const HEAD: &str = "Pounce Head";
fn tagged(name: &str, text: &str) -> Obj {
    let mut t = new("TaggedValue");
    t.put_text(0x5001, name).put(0x5003, indirect(type_id("aafString"), &super::store::words(text)));
    t
}
/// A component with something that is said beside it.
fn said(mut o: Obj, name: &str, v: &Value) -> Obj {
    let mut all = o.list(0x0205).to_vec();
    all.push(tagged(name, &v.to_string()));
    o.put_prop(0x0205, Prop::List(all));
    o
}
/// What one slot plays of a sound: of its file which sound, and which channel.
#[derive(Copy, Clone)]
struct Heard {
    of: (u32, u32),
    /// The first slot of its track: what is said of the clip is said there.
    first: bool,
    silent: bool,
    mix: bool,
}
/// What the slots of a sound play: of each the sound of its file and the channel.
struct Sides {
    places: Vec<Option<(u32, u32)>>,
    /// The first of them on both sides.
    both: bool,
    /// All of them in one, half as loud on both sides.
    mix: bool,
}
impl Sides {
    fn width(&self) -> usize {
        if self.both { 1 } else { self.places.len() }
    }
    fn at(&self, k: u32) -> Option<(u32, u32)> {
        if self.both { self.places.first().copied().flatten().filter(|_| k < 2) } else { self.places.get(k as usize).copied().flatten() }
    }
}

// where definitions lie: Header, Dictionary, then the set
const DATA: Path = &[0x0002, 0x3b04, 0x2605];
const OPERATIONS: Path = &[0x0002, 0x3b04, 0x2603];
const CONTAINERS: Path = &[0x0002, 0x3b04, 0x2608];
const CODECS: Path = &[0x0002, 0x3b04, 0x2607];
const INTERPOLATIONS: Path = &[0x0002, 0x3b04, 0x2609];
const TYPES: Path = super::model::TYPES;
// Data, container, codec, interpolation and operation definitions: AAF Object Specification, appendices.
const PICTURE: Guid = auid("01030202-0100-0000-060e-2b3404010101");
const SOUND: Guid = auid("01030202-0200-0000-060e-2b3404010101");
const TIMECODE: Guid = auid("01030201-0100-0000-060e-2b3404010101");
const EXTERNAL: Guid = auid("4313b572-d8ba-11d2-809b-006008143e6f");
const INSIDE: Guid = auid("4313b571-d8ba-11d2-809b-006008143e6f");
const PCM: Guid = auid("90ac17c8-e3e2-4596-9e9e-a6dd1c70c892");
const LINEAR: Guid = auid("5b6c85a4-0ede-11d3-80a9-006008143e6f");
const CONSTANT: Guid = auid("5b6c85a5-0ede-11d3-80a9-006008143e6f");
const TOP: Guid = auid("0d010102-0101-0700-060e-2b3404010101");
const EDIT_PROTOCOL: Guid = auid("0d011201-0100-0000-060e-2b3404010105");
/// (id, name, of sound, how many inputs, it is a change of time)
const OPS: [(Guid, &str, bool, i32, bool); 8] = [
    (auid("0c3bea40-fc05-11d2-8a29-0050040ef7d2"), "Video Dissolve", false, 2, false),
    (auid("0c3bea41-fc05-11d2-8a29-0050040ef7d2"), "Mono Audio Dissolve", true, 2, false),
    (auid("0c3bea44-fc05-11d2-8a29-0050040ef7d2"), "SMPTE Video Wipe", false, 2, false),
    (auid("0c3bea43-fc05-11d2-8a29-0050040ef7d2"), "Video Fade To Black", false, 1, false),
    (auid("9d2ea890-0968-11d3-8a38-0050040ef7d2"), "Video Speed Control", false, 1, true),
    (auid("9d2ea891-0968-11d3-8a38-0050040ef7d2"), "Video Repeat", false, 1, true),
    (auid("9d2ea894-0968-11d3-8a38-0050040ef7d2"), "Mono Audio Gain", true, 1, false),
    (auid("9d2ea893-0968-11d3-8a38-0050040ef7d2"), "Mono Audio Pan", true, 1, false),
];
const DISSOLVE: usize = 0;
const SOUND_DISSOLVE: usize = 1;
const WIPE: usize = 2;
const DIP: usize = 3;
const SPEED: usize = 4;
const REPEAT: usize = 5;
const GAIN: usize = 6;
const PAN: usize = 7;

/// Sound that goes with the document, in place of the recording of a clip (or of a whole recording).
#[derive(Clone, Debug)]
pub struct Piece {
    /// The file that holds it, WAVE.
    pub path: PathBuf,
    /// Where its samples lie in it, and how many bytes they are.
    pub data: (u64, u64),
    pub channels: u32,
    pub rate: u32,
    pub bits: u32,
    /// Seconds of the recording at which it begins.
    pub from: Time,
}
/// How it is written beside what the timeline says.
#[derive(Clone, Debug, Default)]
pub struct AafOptions {
    /// Sound of clips that was taken out of their recordings, by the clip.
    pub pieces: HashMap<Id, Piece>,
    /// Those go into the document; else it says where they lie.
    pub embed: bool,
    /// Sound alone.
    pub sound_only: bool,
    /// What is heard as one mix: a movie or a sound, as a track of its own (the name, where it is, how long).
    pub reference: Option<(String, PathBuf, Time)>,
    /// Notes of the session, as comments of the composition.
    pub comments: Vec<(String, String)>,
    /// Which programme writes it.
    pub version: String,
    /// How the transitions of sound are played, by the clip whose head each is, as the mixer says it (a turnover asks it before its clips are made
    /// into pieces); else as `crossfade` finds it.
    pub heard: HashMap<Id, Cross>,
    /// Of clips whose place is another than what is written in units (a turnover writes them where they are heard): where they begin, how long they
    /// are and where their source begins, as they are. Said beside, for Pounce.
    pub exact: HashMap<Id, (Time, Time, Time)>,
}
/// The operation that stands for a transition of pictures.
pub(super) fn operation(kind: &str) -> Guid {
    OPS[op_of(kind)].0
}
fn op_of(kind: &str) -> usize {
    match () {
        _ if transitions::is_dissolve(kind) => DISSOLVE,
        _ if transitions::is_wipe(kind) => WIPE,
        _ if kind.starts_with("dip") || kind.starts_with("fade") => DIP,
        _ if schemas::transition(kind).is_some_and(|s| s.category == "wipe") => WIPE,
        _ => DISSOLVE,
    }
}
/// What a marker says where there is one text for it.
pub(super) fn marker_text(m: &Marker) -> String {
    if m.note.is_empty() { m.name.clone() } else if m.name.is_empty() { m.note.clone() } else { format!("{}: {}", m.name, m.note) }
}
fn new(class: &str) -> Obj {
    Obj::new(class_id(class))
}
/// A package id: the label of SMPTE 330 for one made of a number, and the number.
fn mob_id(of: &str) -> Vec<u8> {
    let h = [hash64(of.as_bytes(), 0x5043_4141_465f_4d4f), hash64(of.as_bytes(), 0x4249_4400_0000_0001)];
    let mut v = vec![0x06, 0x0a, 0x2b, 0x34, 0x01, 0x01, 0x01, 0x05, 0x01, 0x01, 0x0f, 0x10, 0x13, 0, 0, 0];
    h.iter().for_each(|x| v.extend(x.to_le_bytes()));
    v
}
/// The same day in every document: the same timeline is the same bytes.
fn day() -> Vec<u8> {
    vec![0xd0, 0x07, 1, 1, 0, 0, 0, 0]
}
fn component(class: &str, data: Guid, len: i64) -> Obj {
    let mut o = new(class);
    o.put_prop(0x0201, Prop::Weak(DATA, data.to_vec()));
    o.put(0x0202, len.to_le_bytes());
    o
}
fn clip(data: Guid, len: i64, mob: &[u8], slot: u32, start: i64) -> Obj {
    let mut o = component("SourceClip", data, len);
    o.put(0x1101, mob).put(0x1102, slot.to_le_bytes()).put(0x1201, start.to_le_bytes());
    o
}
fn slot(id: u32, name: &str, rate: (i64, i64), segment: Obj, track: Option<u32>) -> Obj {
    let mut o = new("TimelineMobSlot");
    o.put(0x4801, id.to_le_bytes()).put_ratio(0x4b01, rate.0, rate.1).put(0x4b02, 0i64.to_le_bytes());
    if !name.is_empty() {
        o.put_text(0x4802, name);
    }
    if let Some(t) = track {
        o.put(0x4804, t.to_le_bytes());
    }
    o.put_prop(0x4803, Prop::One(Box::new(segment)));
    o
}
fn mob(class: &str, id: &[u8], name: &str, slots: Vec<Obj>) -> Obj {
    let mut o = new(class);
    o.put(0x4401, id).put_text(0x4402, name).put(0x4404, day()).put(0x4405, day());
    o.put_prop(0x4403, Prop::List(slots));
    o
}
fn sequence(data: Guid, parts: Vec<Obj>) -> Obj {
    let len: i64 = parts.iter().map(|p| if p.class == class_id("Transition") { -p.int(0x0202).unwrap_or(0) } else { p.int(0x0202).unwrap_or(0) }).sum();
    let mut o = component("Sequence", data, len);
    o.put_prop(0x1001, Prop::List(parts));
    o
}
fn constant(id: Guid, v: (i64, i64)) -> Obj {
    let mut o = new("ConstantValue");
    o.put(0x4c01, id).put(0x4d01, indirect(type_id("Rational"), &ratio(v.0, v.1)));
    o
}
/// A number as two of 32 bits, to a millionth.
fn parts_of(x: f64) -> (i64, i64) {
    small_ratio(x).filter(|(n, d)| *n <= i32::MAX as i64 && *n >= i32::MIN as i64 && *d <= i32::MAX as i64 && (*n as f64 / *d as f64 - x).abs() < 1e-9).unwrap_or_else(|| {
        let d = if x.abs() < 2000.0 { 1_000_000 } else { 1000 };
        ((x * d as f64).round() as i64, d)
    })
}
fn varying(id: Guid, keys: &[(f64, f64)], hold: bool) -> Obj {
    let mut o = new("VaryingValue");
    o.put(0x4c01, id).put_prop(0x4e01, Prop::Weak(INTERPOLATIONS, if hold { CONSTANT } else { LINEAR }.to_vec()));
    let points = keys.iter().map(|(t, v)| {
        let mut c = new("ControlPoint");
        let ((tn, td), (vn, vd)) = (parts_of(*t), parts_of(*v));
        c.put(0x1a03, ratio(tn, td)).put(0x1a02, indirect(type_id("Rational"), &ratio(vn, vd)));
        c
    });
    let points = points.collect();
    o.put_prop(0x4e02, Prop::List(points));
    o
}
struct Writer<'p, 'n> {
    p: &'p Project,
    notes: &'n mut Notes,
    o: &'p AafOptions,
    mobs: Vec<(Vec<u8>, Obj)>,
    essence: Vec<(Vec<u8>, Obj)>,
    /// Packages of media that are made: the master package, its slots by (sound, stream, channel).
    media: HashMap<String, Master>,
    nested: HashMap<Id, Vec<u8>>,
    /// Of a timeline, its sound or its pictures, the track: the first of its slots.
    slots: HashMap<(Id, bool, usize), u32>,
    used: [bool; OPS.len()],
    /// A speed map was written.
    warped: bool,
    /// Transitions of sound that meet another inside a clip with no room left for them at all: said beside the clip whose head each is.
    heads: HashMap<Id, Value>,
}
#[derive(Clone, Default)]
struct Master {
    id: Vec<u8>,
    slots: BTreeMap<(bool, u32, u32), u32>,
    /// Seconds of the recording at which what it holds begins.
    from: Time,
}
pub(crate) fn write<W: Write + Seek>(w: &mut W, p: &Project, s: &Sequence, o: &AafOptions, notes: &mut Notes) -> Result<()> {
    // (a turnover says what it does with its clips itself)
    if o.pieces.is_empty() {
        inventory(p, s, true).report(CARRIED, Outcome::Dropped, notes)
    }
    let mut x = Writer { p, notes, o, mobs: vec![], essence: vec![], media: HashMap::new(), nested: HashMap::new(), slots: HashMap::new(), used: [false; OPS.len()], warped: false, heads: HashMap::new() };
    let top = x.composition(s, true)?;
    if let Some(m) = x.mobs.iter_mut().find(|m| m.0 == top) {
        m.1.put(0x4408, TOP);
    }
    let Writer { mobs, essence, used, warped, .. } = x;
    let def = |class: &str, id: Guid, name: &str| {
        let mut d = new(class);
        d.put(0x1b01, id).put_text(0x1b02, name);
        (id.to_vec(), d)
    };
    let mut dict = new("Dictionary");
    dict.put_prop(0x2605, Prop::Set(vec![def("DataDefinition", PICTURE, "Picture"), def("DataDefinition", SOUND, "Sound"), def("DataDefinition", TIMECODE, "Timecode")]));
    dict.put_prop(0x2608, Prop::Set(vec![def("ContainerDefinition", EXTERNAL, "External"), def("ContainerDefinition", INSIDE, "AAF")]));
    let mut codec = def("CodecDefinition", PCM, "PCM");
    codec.1.put_prop(0x2301, Prop::Weak(super::model::CLASSES, class_id("PCMDescriptor").to_vec()));
    codec.1.put_prop(0x2302, Prop::WeakList(DATA, vec![SOUND.to_vec()]));
    dict.put_prop(0x2607, Prop::Set(vec![codec]));
    dict.put_prop(0x2609, Prop::Set(vec![def("InterpolationDefinition", LINEAR, "Linear"), def("InterpolationDefinition", CONSTANT, "Constant")]));
    let number = |id: Guid, name: &str| {
        let mut d = def("ParameterDefinition", id, name);
        d.1.put_prop(0x1f01, Prop::Weak(TYPES, type_id("Rational").to_vec()));
        d
    };
    let mut params = vec![];
    if used[SPEED] {
        params.push(number(RATIO, "Speed Ratio"))
    }
    if warped {
        // (Media Composer's name of it)
        params.push(number(OFFSETS, "PARAM_SPEED_OFFSET_MAP_U"))
    }
    if used[GAIN] {
        params.push(number(AMPLITUDE, "Amplitude"))
    }
    if used[PAN] {
        params.push(number(PAN_VALUE, "Pan"))
    }
    if !params.is_empty() {
        dict.put_prop(0x2604, Prop::Set(params));
    }
    let ops: Vec<(Vec<u8>, Obj)> = OPS.iter().zip(used).filter(|x| x.1).map(|((id, name, sound, n, warp), _)| {
        let mut d = def("OperationDefinition", *id, name);
        d.1.put_prop(0x1e01, Prop::Weak(DATA, if *sound { SOUND } else { PICTURE }.to_vec()));
        d.1.put(0x1e02, vec![*warp as u8]).put(0x1e07, n.to_le_bytes()).put(0x1e08, u32::MAX.to_le_bytes());
        d.1.put(0x1e06, auid("0d010102-0101-0100-060e-2b3404010101"));
        d
    }).collect();
    if !ops.is_empty() {
        dict.put_prop(0x2603, Prop::Set(ops));
    }
    let mut content = new("ContentStorage");
    content.put_prop(0x1901, Prop::Set(mobs));
    content.put_prop(0x1902, Prop::Set(essence));
    let mut ident = new("Identification");
    ident.put_text(0x3c01, "Pounce").put_text(0x3c02, "Pounce").put_text(0x3c04, if o.version.is_empty() { "0" } else { &o.version });
    ident.put(0x3c05, auid("5a1f6c34-7d0e-4e0b-9b1e-70 6f 75 6e 63 65 61 61".replace(' ', "").as_str())).put(0x3c06, day()).put_text(0x3c08, "macOS");
    ident.put(0x3c09, auid("5a1f6c34-7d0e-4e0b-9b1e-706f756e63650001"));
    let mut header = new("Header");
    header.put(0x3b01, 0x4949u16.to_le_bytes()).put(0x3b02, day()).put(0x3b05, vec![1, 1]).put(0x3b07, 1u32.to_le_bytes()).put(0x3b09, EDIT_PROTOCOL);
    header.put_prop(0x3b06, Prop::List(vec![ident]));
    header.put_prop(0x3b03, Prop::One(Box::new(content)));
    header.put_prop(0x3b04, Prop::One(Box::new(dict)));
    let mut root = Obj::new(auid("b3b398a5-1c90-11d4-8053-080036210804"));
    root.put_prop(0x0002, Prop::One(Box::new(header)));
    root.put_prop(0x0001, Prop::One(Box::new(dictionary())));
    let mut t = Table::default();
    let m = model();
    let mut st = storage(&root, &mut t, &|pid| m.name(pid), &|pid| m.key(pid))?;
    st.items.push(("referenced properties".into(), cfb::Item::Stream(Content::Bytes(t.bytes()))));
    // (the class that says: AAF in sectors of 4096 bytes)
    cfb::write(w, &st, auid("0d010201-0200-0000-060e-2b3403020101"))
}
fn rate_of(r: FrameRate) -> (i64, i64) {
    (r.num as i64, r.den as i64)
}
/// Time in units of a rate.
/// Keys of a volume as points of a gain that goes straight from one to the next: as many as it takes to be within a twentieth of a decibel.
fn curve(ps: &ParamSet, all: &[Keyframe], origin: Time, lead: Time, len: Time, factor: &dyn Fn(f32) -> f64) -> Vec<(f64, f64)> {
    let s = schemas::clip_audio();
    let db = |t: Time| ps.float(s, "volume", t);
    let place = |t: Time| time_ratio(t - origin + lead, len);
    let mut at: Vec<Time> = all.iter().filter(|k| !k.off).map(|k| k.t).collect();
    at.sort();
    at.dedup();
    let hold = all.iter().all(|k| k.interp == Interp::Hold);
    let mut out: Vec<Time> = vec![];
    fn split(a: Time, b: Time, deep: u32, db: &dyn Fn(Time) -> f32, out: &mut Vec<Time>) {
        let m = Time((a.0 + b.0) / 2);
        let g = |x: f32| 10f64.powf(x as f64 / 20.0);
        let (x, y) = (g(db(a)), g(db(Time((b.0 - 1).max(a.0)))));
        let straight = 20.0 * ((x + y) * 0.5).max(1e-9).log10();
        if deep < 7 && (straight - db(m) as f64).abs() > 0.05 && (b - a).0 > 4 {
            split(a, m, deep + 1, db, out);
            out.push(m);
            split(m, b, deep + 1, db, out)
        }
    }
    for (i, t) in at.iter().enumerate() {
        out.push(*t);
        if let Some(n) = at.get(i + 1).filter(|_| !hold) {
            split(*t, *n, 0, &db, &mut out)
        }
    }
    // (what lies outside of the clip is what it is at its ends)
    let (a, b) = (origin - lead, origin - lead + len);
    let mut v: Vec<(f64, f64)> = out.iter().filter(|t| (a..=b).contains(*t)).map(|t| (place(*t), factor(db(*t)))).collect();
    if v.first().is_none_or(|x| x.0 > 0.0) {
        v.insert(0, (0.0, factor(db(a))))
    }
    if v.last().is_none_or(|x| x.0 < 1.0) {
        v.push((1.0, factor(db(b))))
    }
    v
}
fn units(t: Time, (n, d): (i64, i64)) -> i64 {
    let x = t.0 as i128 * n as i128;
    let y = FLICKS as i128 * d as i128;
    ((2 * x + y).div_euclid(2 * y)) as i64
}
fn exact(t: Time, (n, d): (i64, i64)) -> bool {
    (t.0 as i128 * n as i128) % (FLICKS as i128 * d as i128) == 0
}
/// On a unit to a few ticks: where a source is, behind a speed that is no exact number.
fn near(t: Time, (n, d): (i64, i64)) -> bool {
    let (x, m) = (t.0 as i128 * n as i128, FLICKS as i128 * d as i128);
    let r = x.rem_euclid(m);
    r <= 8 * n as i128 || m - r <= 8 * n as i128
}
/// The unit that a time is in, and the share of it that lies before the time: exact where the time is on a unit.
fn unit_of(t: Time, (n, d): (i64, i64)) -> (i64, f64) {
    let (x, m) = (t.0 as i128 * n as i128, FLICKS as i128 * d as i128);
    (x.div_euclid(m) as i64, x.rem_euclid(m) as f64 / m as f64)
}
fn in_units(t: Time, rate: (i64, i64)) -> f64 {
    let (k, f) = unit_of(t, rate);
    k as f64 + f
}
/// How far a speed map that is written as straight pieces may be from the source at a unit: a four-hundredth of a frame (what is read back is within a
/// hundredth, also twice).
const OFF: i64 = 400;
/// A speed map of a clip as AAF has it, as Media Composer writes it and reads it (`PARAM_SPEED_OFFSET_MAP_U`: a value that changes along the operation,
/// straight from point to point; measured in its files): where the source is at points of an operation of `n` units that begins at unit `first` of the
/// track, from its front. The points of the map that lie in it, where they lie, and its ends; along a hold the last unit before the hold ends; along an
/// ease (which no interpolation of AAF has) as many units as it takes for the source at every unit to be within `tol` of the straight pieces. Also whether
/// a hold or an ease lies in it (read back, those are straight pieces).
fn warp(c: &Clip, rate: (i64, i64), first: i64, n: i64, tol: Time) -> (Vec<(f64, Time)>, bool) {
    let r = &c.remap;
    let at = |k: i64| Time(((first + k) as i128 * rate.1 as i128 * FLICKS as i128 / rate.0 as i128) as i64);
    let local = |tl: Time| tl - c.start + c.key_origin;
    let place = |l: Time| in_units(l - c.key_origin + c.start, rate) - first as f64;
    // the curve of the map (what goes back shows the instant before each time, as a clip that goes back does: that is not the curve)
    let curve = |l: Time| -> Time {
        if l < r[0].t {
            return r[0].src + (l - r[0].t);
        }
        let i = r.partition_point(|p| p.t <= l);
        if i == r.len() {
            return r[i - 1].src + (l - r[i - 1].t);
        }
        let (a, b) = (&r[i - 1], &r[i]);
        match a.interp {
            Interp::Hold => a.src,
            Interp::Linear => a.src + Time(mul_div_ceil((l - a.t).0, (b.src - a.src).0, (b.t - a.t).0.max(1))),
            _ => c.source_time(l - c.key_origin + c.start) + Time((b.src < a.src) as i64),
        }
    };
    let src = |k: i64| curve(local(at(k)));
    let (lo, hi) = (local(at(0)), local(at(n)));
    let mut stops: Vec<(f64, Time, Time)> = r.iter().filter(|p| p.t > lo && p.t < hi).map(|p| (place(p.t), p.t, p.src)).collect();
    stops.push((n as f64, hi, src(n)));
    let mut out = vec![(0.0, src(0))];
    let mut last = (0.0, lo, src(0));
    let mut shaped = false;
    for (pos, l, s) in stops {
        // the stretch up to here goes as the point before it says (before the first and behind the last one, as the source does)
        let i = r.partition_point(|p| p.t <= last.1);
        let how = if i == 0 || i == r.len() { Interp::Linear } else { r[i - 1].interp };
        shaped |= how != Interp::Linear;
        match how {
            Interp::Linear => {}
            Interp::Hold => {
                let k = pos.ceil() as i64 - 1;
                if k as f64 > last.0 {
                    out.push((k as f64, src(k)))
                }
            }
            _ => along((last.0, last.2), (pos, s), &src, tol, &mut out, 0),
        }
        out.push((pos, s));
        last = (pos, l, s)
    }
    (out, shaped)
}
/// Whole units between two points of a curve, as many as it takes for the source at each to be within `tol` of the straight pieces between them.
fn along(a: (f64, Time), b: (f64, Time), src: &dyn Fn(i64) -> Time, tol: Time, out: &mut Vec<(f64, Time)>, deep: u32) {
    let (lo, hi) = (a.0.floor() as i64 + 1, b.0.ceil() as i64 - 1);
    if lo > hi || deep > 48 {
        return;
    }
    let line = |k: i64| a.1.0 as f64 + (b.1 - a.1).0 as f64 * (k as f64 - a.0) / (b.0 - a.0);
    // (every unit of up to 64, else 64 of them)
    let step = ((hi - lo) / 64).max(1) as usize;
    let off = (lo..=hi).step_by(step).chain([hi]).map(|k| (line(k) - src(k).0 as f64).abs()).fold(0.0, f64::max);
    if off > tol.0 as f64 {
        let m = lo + (hi - lo) / 2;
        let p = (m as f64, src(m));
        along(a, p, src, tol, out, deep + 1);
        out.push(p);
        along(p, b, src, tol, out, deep + 1)
    }
}
/// A number as two of 32 bits: a small fraction where it is one, else to a millionth, or as fine as 32 bits are for numbers that large.
fn fine(x: f64) -> (i64, i64) {
    if let Some(r) = small_ratio(x).filter(|(n, d)| n.abs() <= i32::MAX as i64 && *d <= i32::MAX as i64 && (*n as f64 / *d as f64 - x).abs() < 1e-9) {
        return r;
    }
    let mut d = 1_000_000i64;
    while d > 1 && (x * d as f64).abs() > i32::MAX as f64 {
        d /= 10
    }
    ((x * d as f64).round().clamp(i32::MIN as f64, i32::MAX as f64) as i64, d)
}
/// A speed map as a value that changes along the operation: of each point the unit, and where the source is, in units from the front of its clip.
fn offsets(points: &[(f64, f64)]) -> Obj {
    let mut o = new("VaryingValue");
    o.put(0x4c01, OFFSETS).put_prop(0x4e01, Prop::Weak(INTERPOLATIONS, LINEAR.to_vec()));
    let points = points.iter().map(|(t, v)| {
        let mut c = new("ControlPoint");
        let ((tn, td), (vn, vd)) = (fine(*t), fine(*v));
        c.put(0x1a03, ratio(tn, td)).put(0x1a02, indirect(type_id("Rational"), &ratio(vn, vd)));
        c
    });
    o.put_prop(0x4e02, Prop::List(points.collect()));
    o
}
impl Writer<'_, '_> {
    fn op(&mut self, i: usize, len: i64, inputs: Vec<Obj>, params: Vec<Obj>) -> Obj {
        self.used[i] = true;
        let mut g = component("OperationGroup", if OPS[i].2 { SOUND } else { PICTURE }, len);
        g.put_prop(0x0b01, Prop::Weak(OPERATIONS, OPS[i].0.to_vec()));
        if !inputs.is_empty() {
            g.put_prop(0x0b02, Prop::List(inputs));
        }
        if !params.is_empty() {
            g.put_prop(0x0b03, Prop::List(params));
        }
        g
    }
    fn composition(&mut self, s: &Sequence, top: bool) -> Result<Vec<u8>> {
        if let Some(id) = self.nested.get(&s.id) {
            return Ok(id.clone());
        }
        let id = mob_id(&format!("composition {} {}", s.id, s.name));
        self.nested.insert(s.id, id.clone());
        let rate = rate_of(s.rate);
        let mut slots: Vec<Obj> = vec![];
        let len = s.rate.to_frame_round(s.duration());
        // the timecode of the timeline
        let mut tc = component("Timecode", TIMECODE, len);
        tc.put(0x1501, s.rate.to_frame_round(s.start_tc).to_le_bytes()).put(0x1502, (s.rate.nominal() as u16).to_le_bytes()).put(0x1503, vec![s.drop_frame as u8]);
        slots.push(slot(1, "TC1", rate, tc, Some(1)));
        let mut next = 2u32;
        if !(top && self.o.sound_only) {
            for (i, t) in s.video.iter().enumerate() {
                if t.muted {
                    self.notes.dropped("hidden tracks", s.track_label(t.id));
                    continue;
                }
                let parts = self.track(s, t, rate, None)?;
                let name = if t.name.is_empty() { format!("V{}", i + 1) } else { t.name.clone() };
                self.slots.insert((s.id, false, i), next);
                slots.push(slot(next, &name, rate, sequence(PICTURE, parts), Some(i as u32 + 1)));
                next += 1
            }
        } else if s.video.iter().any(|t| !t.clips.is_empty()) {
            self.notes.assumed("sound alone was asked for", &s.name)
        }
        if let Some((name, path, dur)) = self.o.reference.clone().filter(|_| top) {
            let m = self.reference(&name, &path, dur, s);
            let n = s.rate.to_frame_round(dur);
            slots.push(slot(next, "Reference", rate, sequence(PICTURE, vec![clip(PICTURE, n, &m, 1, 0)]), Some(s.video.len() as u32 + 1)));
            next += 1
        }
        // sound: in frames where every cut of it and every end of a transition is on one, else in samples where they are on those; else where its cuts
        // are (what is between two of them is said beside)
        let samples = (s.sample_rate.max(8000) as i64, 1);
        let cuts_on = |r: (i64, i64)| s.audio.iter().flat_map(|t| &t.clips).all(|c| exact(c.start, r) && exact(c.dur, r) && near(self.origin(c), r) && exact(c.fade_in, r) && exact(c.fade_out, r));
        let ends: Vec<(Time, Time)> = s.audio.iter().flat_map(|t| {
            let at: HashMap<Id, Time> = t.clips.iter().map(|c| (c.id, c.start)).collect();
            let mut v: Vec<(Time, Time)> = self.crossfades(s, t).into_iter().filter_map(|(id, x)| at.get(&id).map(|a| (*a - x.before, *a + x.after))).collect();
            // (and those from and to nothing)
            let c = &t.clips;
            let one = |k: usize| k > 0 && crossfade::one(self.p, &c[k - 1], &c[k], s.sample_rate.max(8000));
            for (i, k) in c.iter().enumerate() {
                if k.head.as_ref().is_some_and(|h| h.dur.0 > 0 && !h.off) && t.adjacent_prev(i).is_none() {
                    v.extend(crossfade::from_nothing(c, i, &one).map(|n| (k.start, k.start + n)))
                }
                if t.adjacent_next(i).is_none() {
                    let mut j = i;
                    while j > 0 && one(j) {
                        j -= 1
                    }
                    v.extend(crossfade::to_nothing(c, j, i).map(|n| (k.end() - n, k.end())))
                }
            }
            v
        }).collect();
        let ends_on = |r: (i64, i64)| ends.iter().all(|(a, b)| exact(*a, r) && exact(*b, r));
        let sound_rate = match (cuts_on(rate), cuts_on(samples)) {
            (true, _) if ends_on(rate) => rate,
            (_, true) if ends_on(samples) => samples,
            (true, _) => rate,
            _ => samples,
        };
        let mut track = 1u32;
        for (i, t) in s.audio.iter().enumerate() {
            if t.muted {
                self.notes.dropped("muted tracks", s.track_label(t.id));
                continue;
            }
            if !t.audio.animated("volume") && t.audio.float(schemas::track_audio(), "volume", Time::ZERO) != 0.0 {
                self.notes.approximated("faders of tracks: in the levels of their clips", s.track_label(t.id))
            }
            let width = self.width(t);
            let name = if t.name.is_empty() { format!("A{}", i + 1) } else { t.name.clone() };
            self.slots.insert((s.id, true, i), next);
            for ch in 0..width {
                let parts = self.track(s, t, sound_rate, Some(ch))?;
                let label = match (width, ch) {
                    (1, _) => name.clone(),
                    (2, 0) => format!("{name} L"),
                    (2, _) => format!("{name} R"),
                    _ => format!("{name} {}", ch + 1),
                };
                let q = said(sequence(SOUND, parts), TRACK, &json!({"track": i + 1, "channel": ch + 1, "of": width}));
                slots.push(slot(next, &label, sound_rate, q, Some(track)));
                next += 1;
                track += 1
            }
        }
        if s.subs.iter().any(|t| !t.clips.is_empty()) {
            self.notes.dropped("subtitles", &s.name)
        }
        if !s.markers.is_empty() {
            slots.push(self.markers(s, next, rate));
        }
        let mut m = mob("CompositionMob", &id, &s.name, slots);
        if top && !self.o.comments.is_empty() {
            let v = self.o.comments.iter().map(|(k, x)| tagged(k, x));
            m.put_prop(0x4406, Prop::List(v.collect()));
        }
        self.mobs.push((id.clone(), m));
        Ok(id)
    }
    /// Markers of the timeline as comments along it.
    fn markers(&mut self, s: &Sequence, id: u32, rate: (i64, i64)) -> Obj {
        let list: Vec<Obj> = s.markers.iter().map(|m| {
            let mut o = component("CommentMarker", auid("01030201-1000-0000-060e-2b3404010101"), s.rate.to_frame_round(m.dur).max(1));
            o.put_prop(0x0201, Prop::Weak(DATA, PICTURE.to_vec()));
            o.put(0x0601, s.rate.to_frame_round(m.t).to_le_bytes());
            o.put_text(0x0602, &marker_text(m));
            // (what is drawn, the colour, words and the chapter have no place of their own)
            let mut own = serde_json::to_value(m).unwrap_or_default();
            if let Some(x) = own.as_object_mut() {
                ["id", "t", "others"].iter().for_each(|k| drop(x.shift_remove(*k)));
            }
            said(o, MARKER, &own)
        }).collect();
        let more = s.markers.iter().filter(|m| m.color != LabelColor::None || !m.keywords.is_empty() || !m.shapes.is_empty() || m.chapter.is_some() || m.cue.is_some()).count();
        if more > 0 {
            self.notes.add_many(Outcome::Private, "colors, keywords, drawings and chapters of markers", more, &s.name)
        }
        let mut q = component("Sequence", PICTURE, 0);
        q.props.remove(&0x0202);
        q.put_prop(0x1001, Prop::List(list));
        let mut o = new("EventMobSlot");
        o.put(0x4801, id.to_le_bytes()).put_ratio(0x4901, rate.0, rate.1).put_text(0x4802, "Markers").put_prop(0x4803, Prop::One(Box::new(q)));
        o
    }
    /// Where the source of a clip begins, as the document counts it.
    fn origin(&self, c: &Clip) -> Time {
        c.src_in - self.o.pieces.get(&c.id).map_or(Time::ZERO, |p| p.from)
    }
    /// For how long there is something to play before a clip and behind its end, of the recording or of the piece of it that goes along.
    fn beyond(&self, c: &Clip) -> (Time, Time) {
        let piece = self.o.pieces.get(&c.id);
        let (first, end) = match (piece, c.kind) {
            (Some(p), _) => {
                let frame = (p.channels * p.bits / 8).max(1) as u64;
                (p.from, p.from + Time::from_scale((p.data.1 / frame) as i64, p.rate.max(1) as i64))
            }
            (_, ClipKind::Media) => match self.p.media.get(&c.media) {
                Some(m) if !m.info.is_still() && m.info.duration.0 > 0 => (Time::ZERO, m.info.duration),
                _ => return (Time::MAX, Time::MAX),
            },
            (_, ClipKind::Compound | ClipKind::Multicam) => (Time::ZERO, self.p.seq(c.sequence).map_or(Time::MAX, |q| q.duration())),
            _ => return (Time::MAX, Time::MAX),
        };
        if c.freeze {
            return (Time::MAX, Time::MAX);
        }
        let (a, b) = c.source_range();
        let k = if c.remap.is_empty() { c.speed.abs() } else { time_ratio(b - a, c.dur) };
        if k < 1e-6 {
            return (Time::MAX, Time::MAX);
        }
        let of = |t: Time| t.max(Time::ZERO).mul_f64(1.0 / k);
        let (lead, tail) = (of(a - first), of(end - b));
        if c.reverse && c.remap.is_empty() { (tail, lead) } else { (lead, tail) }
    }
    /// The transitions of sound of a track as they are played, by the clip whose head each is.
    fn crossfades(&self, s: &Sequence, t: &Track) -> HashMap<Id, Cross> {
        if self.o.heard.is_empty() {
            crossfade::of_track(self.p, t, s.sample_rate.max(8000)).into_iter().collect()
        } else {
            t.clips.iter().filter_map(|c| self.o.heard.get(&c.id).map(|x| (c.id, *x))).collect()
        }
    }
    /// How many slots a sound track takes.
    fn width(&self, t: &Track) -> u32 {
        t.clips.iter().map(|c| self.sides(c).width()).max().unwrap_or(1).clamp(1, 64) as u32
    }
    /// What is heard of a clip, slot by slot: what it and its recording say of channels (`resolved`).
    fn sides(&self, c: &Clip) -> Sides {
        let one = |x: Option<(u32, u32)>| Sides { places: vec![x], both: true, mix: false };
        if let Some(p) = self.o.pieces.get(&c.id) {
            return match p.channels {
                0 | 1 => one(Some((0, 0))),
                n => Sides { places: (0..n).map(|k| Some((0, k))).collect(), both: false, mix: false },
            };
        }
        match c.kind {
            ClipKind::Media => {}
            ClipKind::Compound | ClipKind::Multicam => {
                return match self.heard_in(c).map(|(_, t)| self.width(t)) {
                    None => one(None),
                    Some(1) => one(Some((0, 0))),
                    Some(n) => Sides { places: (0..n).map(|k| Some((0, k))).collect(), both: false, mix: false },
                };
            }
            _ => return one(None),
        }
        let Some(m) = self.p.media.get(&c.media) else { return one(None) };
        let of = |s: u32| (0..m.info.audio.get(s as usize).map_or(0, |a| a.channels.max(1))).map(move |k| (s, k));
        let all: Vec<(u32, u32)> = if c.stream == ALL_STREAMS { m.info.heard().into_iter().flat_map(of).collect() } else { of(c.stream).collect() };
        // (a place may have another channel, or none)
        let at = |place: usize| match c.channel_order.get(place) {
            Some(0) => None,
            Some(n) => all.get(*n as usize - 1).copied(),
            None => all.get(place).copied(),
        };
        let wide = all.len().min(64);
        match c.channel_mode {
            _ if wide == 0 => one(None),
            0 | 3 if wide == 1 => one(at(0)),
            k @ (0 | 3) => Sides { places: (0..wide).map(at).collect(), both: false, mix: k == 3 },
            1 => one(at(0)),
            2 => one(at(1.min(all.len() - 1))),
            k => one(Some(k as usize - 4).filter(|k| *k < all.len()).and_then(at)),
        }
    }
    /// The track whose sound stands for a clip that holds a timeline.
    fn heard_in(&self, c: &Clip) -> Option<(usize, &TrackRef)> {
        let q = self.p.seq(c.sequence)?;
        let mut all = q.audio.iter().enumerate();
        if c.kind == ClipKind::Multicam { all.nth(c.angle as usize).filter(|x| !x.1.muted) } else { all.find(|x| !x.1.muted) }
    }
    /// A track as components; `ch`: which channel of a sound track.
    fn track(&mut self, s: &Sequence, t: &Track, rate: (i64, i64), ch: Option<u32>) -> Result<Vec<Obj>> {
        let data = if ch.is_some() { SOUND } else { PICTURE };
        let mut out: Vec<Obj> = vec![];
        // units that are filled so far
        let mut at = 0i64;
        let filler = |n: i64| component("Filler", data, n);
        let u = |t: Time| units(t, rate);
        let shown: Vec<usize> = (0..t.clips.len()).filter(|i| t.clips[*i].enabled).collect();
        let off = t.clips.len() - shown.len();
        if off > 0 && ch.is_none_or(|c| c == 0) {
            self.notes.add_many(crate::Outcome::Dropped, "disabled clips", off, s.track_label(t.id))
        }
        // the cuts that have a transition: over a clip that is off one comes from nothing; as much of it on either side as the mixer plays (sound,
        // `crossfade`) or as frames show (pictures), within what there is to play; where that is no whole unit, its exact place is said beside
        struct Over<'t> {
            tr: &'t Transition,
            left: Option<usize>,
            right: Option<usize>,
            before: i64,
            after: i64,
            straight: bool,
            told: Option<(Time, f32)>,
            /// Shorter than it is, where it meets another inside a short clip: what it is is said beside.
            short: bool,
            /// What is said beside is so where a reader finds what was written (it is not what the units say).
            sure: bool,
        }
        let heard = if ch.is_some() { self.crossfades(s, t) } else { HashMap::new() };
        let sounds = |i: usize| crossfade::heard(self.p, &t.clips[i]);
        let one = |k: usize| k > 0 && crossfade::one(self.p, &t.clips[k - 1], &t.clips[k], s.sample_rate.max(8000));
        let mut over: Vec<Over> = vec![];
        for x in joints(t).into_iter().filter(|x| x.right.is_none_or(|r| t.clips[r].enabled)) {
            let left = x.left.filter(|l| t.clips[*l].enabled);
            // (positions are rounded, not lengths: the cut stays where it is)
            let span = |b: Time, a: Time| (u(x.at) - u(x.at - b), u(x.at + a) - u(x.at));
            let whole = |b: Time, a: Time| exact(x.at - b, rate) && exact(x.at + a, rate);
            let mut o = Over { tr: x.tr, left, right: x.right, before: 0, after: 0, straight: false, told: None, short: false, sure: false };
            match (left, x.right, ch.is_some()) {
                // (the mixer has no transition where nothing is heard behind it)
                (_, Some(r), true) if !sounds(r) => continue,
                (Some(l), Some(r), true) if sounds(l) => {
                    let Some(c) = heard.get(&t.clips[r].id) else { continue };
                    (o.before, o.after, o.straight) = (span(c.before, c.after).0, span(c.before, c.after).1, c.straight);
                    let dur = c.before + c.after;
                    let bounded = dur != x.tr.dur || c.before != Time((x.tr.dur.0 as f64 * x.tr.align.clamp(0.0, 1.0) as f64).round() as i64);
                    if !whole(c.before, c.after) {
                        o.told = Some(if bounded { (dur, crate::exact::align_of(c.before, dur)) } else { (x.tr.dur, x.tr.align) })
                    }
                }
                (_, Some(r), true) => {
                    o.left = None;
                    let n = crossfade::from_nothing(&t.clips, r, &one).unwrap_or(x.tr.dur);
                    (o.before, o.after) = (0, span(Time::ZERO, n).1);
                    // (from nothing all of it lies behind the cut)
                    if !whole(Time::ZERO, n) {
                        (o.told, o.sure) = (Some((x.tr.dur, 0.0)), true)
                    }
                }
                (Some(l), None, true) => {
                    if !sounds(l) {
                        continue;
                    }
                    let mut k = l;
                    while k > 0 && one(k) {
                        k -= 1
                    }
                    let n = crossfade::to_nothing(&t.clips, k, l).unwrap_or(x.tr.dur);
                    (o.before, o.after) = (span(n, Time::ZERO).0, 0);
                    // (to nothing all of it lies before the cut)
                    if !whole(n, Time::ZERO) {
                        (o.told, o.sure) = (Some((x.tr.dur, 1.0)), true)
                    }
                }
                (None, Some(_), false) => (o.before, o.after) = (0, u(x.tr.dur)),
                (Some(_), Some(_), false) => {
                    // the frames that are shown: of an odd number around a cut the smaller half lies before it
                    let n = s.rate.to_frame_round(x.tr.dur);
                    let k = joint_frames(&x, s.rate).0;
                    (o.before, o.after) = (k, n - k);
                    if !whole(x.before, x.after) {
                        o.told = Some((x.tr.dur, x.tr.align))
                    }
                }
                (Some(_), None, false) => (o.before, o.after) = (u(x.before), 0),
                _ => continue,
            }
            if let (Some(l), Some(r)) = (o.left, o.right) {
                // (a speed is no exact number: a tick is none too few)
                let room = |t: Time| ((t.0 as i128 + 8) * rate.0 as i128).div_euclid(FLICKS as i128 * rate.1 as i128).clamp(0, 1 << 40) as i64;
                let (b, a) = (room(self.beyond(&t.clips[r]).0), room(self.beyond(&t.clips[l]).1));
                if (b < o.before || a < o.after) && ch.is_none_or(|c| c == 0) {
                    self.notes.approximated("transitions that reach beyond their recording: shorter, or left out", place(s, t, &t.clips[r]))
                }
                if b < o.before || a < o.after {
                    (o.before, o.after, o.told) = (o.before.min(b), o.after.min(a), None)
                }
            }
            if o.before + o.after > 0 {
                over.push(o)
            }
        }
        // two transitions that meet inside a clip: a document has no place for what three sounds or pictures do at once, the second one is shorter
        for &i in &shown {
            let (a, b) = (u(t.clips[i].start), u(t.clips[i].end()));
            let into = over.iter().find(|x| x.right == Some(i)).map_or(0, |h| h.after);
            if let Some(x) = over.iter_mut().find(|x| x.left == Some(i)) {
                let room = (b - a - into).max(0);
                if x.before > room {
                    if ch.is_none_or(|c| c == 0) {
                        let tail = &t.clips[x.right.unwrap_or(i)];
                        let at = format!("{}–{}", place(s, t, &t.clips[i]), crate::clock::Clock::of(s).label(s.rate.to_frame_round(tail.start + x.tr.dur)));
                        self.notes.add(Outcome::Private, "transitions that meet inside a clip shorter than both: for others the second one shorter", at)
                    }
                    // (Pounce reads it back as it is)
                    (x.before, x.told, x.short, x.sure) = (room, Some((x.tr.dur, x.tr.align)), true, true)
                }
            }
        }
        // (what has no room left at all is said beside its clip)
        for o in over.iter().filter(|o| o.short && o.before + o.after == 0) {
            if let Some(r) = o.right {
                self.heads.insert(t.clips[r].id, json!({"type": o.tr.kind, "params": o.tr.params, "dur": o.tr.dur.0, "align": o.tr.align}));
            }
        }
        over.retain(|o| o.before + o.after > 0);
        for (k, &i) in shown.iter().enumerate() {
            let c = &t.clips[i];
            let (a, b) = (u(c.start), u(c.end()));
            if ch.is_none() && !(exact(c.start, rate) && exact(c.end(), rate)) {
                self.notes.approximated("cuts of pictures between two frames: the nearest", place(s, t, c))
            }
            if a > at {
                out.push(filler(a - at));
                at = a
            }
            // over the cut to the one before: both sides go on under it
            let head = over.iter().find(|x| x.right == Some(i));
            let tail = over.iter().find(|x| x.left == Some(i));
            let before = head.filter(|h| h.left.is_some()).map_or(0, |h| h.before);
            let after = tail.filter(|x| x.right.is_some()).map_or(0, |x| x.after);
            // (where a transition lies there is no room for a fade)
            if ch == Some(0) && (head.is_some() && c.fade_in.0 > 0 || tail.is_some() && c.fade_out.0 > 0) {
                self.notes.dropped("audio fades", place(s, t, c))
            }
            if let Some(h) = head {
                let n = h.before + h.after;
                if h.left.is_none() {
                    // from nothing: it lies on something that is empty
                    out.push(filler(n));
                }
                let tr = self.transition(h.tr, n, h.before, ch, &place(s, t, c), h.straight, h.told, (h.short, h.sure));
                out.push(tr)
            } else if ch.is_some() && c.fade_in.0 > 0 && sounds(i) {
                let n = u(c.fade_in).min(b - a);
                if n > 0 {
                    let touching = k > 0 && t.clips[shown[k - 1]].end() == c.start;
                    if touching {
                        self.notes.approximated("fades between sounds that touch: the sound before ends under it", place(s, t, c))
                    }
                    out.push(filler(n));
                    let tr = self.sound_fade(n, 0);
                    let v = self.fade_said(c, true, ch == Some(0), &place(s, t, c), exact(c.fade_in, rate));
                    out.push(said(tr, TRANSITION, &v))
                }
            }
            let n = (b - a) + before + after;
            let x = match ch {
                None => self.piece(s, t, c, rate, n, before, None)?,
                Some(k) => {
                    let sides = self.sides(c);
                    let mix = sides.mix;
                    if mix && k == 0 {
                        self.notes.approximated("mono mixes: written as all channels", place(s, t, c))
                    }
                    // what is silent here goes on under a transition as it does on the other slots of the track
                    let joined = head.is_some_and(|h| h.left.is_some()) || tail.is_some_and(|x| x.right.is_some());
                    match sides.at(k) {
                        Some(x) => self.piece(s, t, c, rate, n, before, Some(Heard { of: x, first: k == 0, silent: false, mix }))?,
                        None => match sides.places.iter().flatten().next().filter(|_| joined) {
                            Some(x) => self.piece(s, t, c, rate, n, before, Some(Heard { of: *x, first: false, silent: true, mix }))?,
                            None => {
                                // (what has no sound at all is said once)
                                if k == 0 && !matches!(c.kind, ClipKind::Media | ClipKind::Compound | ClipKind::Multicam) {
                                    self.notes.dropped("titles, generators and adjustment clips", place(s, t, c))
                                }
                                filler(n)
                            }
                        },
                    }
                }
            };
            out.push(x);
            at = b;
            if let Some(x) = tail.filter(|x| x.right.is_none()) {
                let n = x.before + x.after;
                let tr = self.transition(x.tr, n, n, ch, &place(s, t, c), false, x.told, (false, x.sure));
                out.push(tr);
                out.push(filler(n))
            // (what is not heard has nothing that fades)
            } else if tail.is_none() && ch.is_some() && c.fade_out.0 > 0 && sounds(i) {
                let n = u(c.fade_out).min(b - a);
                if n > 0 {
                    let tr = self.sound_fade(n, n);
                    let v = self.fade_said(c, false, ch == Some(0), &place(s, t, c), exact(c.fade_out, rate));
                    out.push(said(tr, TRANSITION, &v));
                    out.push(filler(n))
                }
            }
        }
        if out.is_empty() {
            out.push(filler(u(s.duration()).max(0)))
        }
        Ok(out)
    }
    /// What is said beside the transition that stands for a fade: that it is one, and where its curve is not equal power or it goes on over a cut, those
    /// (what Pounce alone reads back).
    fn fade_said(&mut self, c: &Clip, rise: bool, first: bool, at: &str, whole: bool) -> Value {
        let k = c.audio.i(schemas::clip_audio(), if rise { schemas::ca::FADE_IN_CURVE } else { schemas::ca::FADE_OUT_CURVE }, c.key_origin);
        let part = if rise { c.fade_in_part } else { c.fade_out_part };
        if k == 1 && part == Beyond::default() && whole {
            return json!(FADE);
        }
        if first && (k != 1 || part != Beyond::default()) {
            self.notes.add(Outcome::Private, "curves of fades, and fades over cuts", at)
        }
        let len = if rise { c.fade_in } else { c.fade_out };
        json!({"type": FADE, "curve": k, "before": part.before.0, "after": part.after.0, "len": len.0})
    }
    fn sound_fade(&mut self, n: i64, cut: i64) -> Obj {
        let g = self.op(SOUND_DISSOLVE, n, vec![], vec![]);
        let mut o = component("Transition", SOUND, n);
        o.put_prop(0x1801, Prop::One(Box::new(g))).put(0x1802, cut.to_le_bytes());
        o
    }
    /// `straight`: one sound goes on through it, the mixer plays it at equal gain; `told`: its exact length and place, where they are no whole units.
    #[allow(clippy::too_many_arguments)]
    fn transition(&mut self, tr: &Transition, n: i64, cut: i64, ch: Option<u32>, at: &str, straight: bool, told: Option<(Time, f32)>, (short, sure): (bool, bool)) -> Obj {
        let own = !tr.params.is_empty() || !(transitions::is_dissolve(&tr.kind) || tr.kind == transitions::AUDIO_FADE || tr.kind == "wipe");
        // (a composition is of this project)
        let own = (own && tr.comp == 0).then(|| json!({"type": tr.kind, "params": tr.params}));
        let first = ch.is_none_or(|k| k == 0);
        if own.is_some() && first {
            self.notes.add(Outcome::Private, "kinds and settings of transitions", at)
        }
        let mut more = own.clone();
        if straight && ch.is_some() {
            let mut params = ParamSet::default();
            if let Some(s) = schemas::transition(transitions::AUDIO_FADE) {
                let _ = params.set(s, "curve", [0.0; 4], None);
            }
            more = Some(json!({"type": transitions::AUDIO_FADE, "params": params}));
            if first {
                self.notes.add(Outcome::Private, "dissolves over a sound that goes on: straight", at)
            }
        }
        if let Some((d, a)) = told {
            let v = more.get_or_insert_with(|| json!({"type": tr.kind, "params": tr.params}));
            (v["dur"], v["align"]) = (json!(d.0), json!(a));
            if sure {
                // (what was written in its place: where a reader finds that, it is this)
                v["as"] = json!([n, cut]);
            }
            if first && !short {
                self.notes.add(Outcome::Private, "transitions between two frames: their exact places", at)
            }
        }
        let keep = |o: Obj| match &more {
            Some(v) => said(o, TRANSITION, v),
            None => o,
        };
        if ch.is_some() {
            return keep(self.sound_fade(n, cut));
        }
        let op = op_of(&tr.kind);
        if op == DISSOLVE && !transitions::is_dissolve(&tr.kind) {
            self.notes.approximated("transitions of other kinds: a dissolve", at)
        } else if op == WIPE && !transitions::is_wipe(&tr.kind) {
            self.notes.approximated("wipes of other kinds: a plain one", at)
        }
        let g = self.op(op, n, vec![], vec![]);
        let mut o = component("Transition", PICTURE, n);
        o.put_prop(0x1801, Prop::One(Box::new(g))).put(0x1802, cut.to_le_bytes());
        keep(o)
    }
    /// A clip of `n` units, `lead` of them before where it begins on the timeline.
    #[allow(clippy::too_many_arguments)]
    fn piece(&mut self, s: &Sequence, t: &Track, c: &Clip, rate: (i64, i64), n: i64, lead: i64, ch: Option<Heard>) -> Result<Obj> {
        let data = if ch.is_some() { SOUND } else { PICTURE };
        let here = place(s, t, c);
        let first = ch.is_none_or(|h| h.first);
        let back = |x: i64| Time((x as i128 * rate.1 as i128 * FLICKS as i128 / rate.0 as i128) as i64);
        let speed = if c.freeze { 0.0 } else { c.speed };
        // where its source begins; what lies before under a dissolve comes out of the source too
        let turned = c.reverse && !c.freeze;
        // a speed that changes: where the source is along all of it, also under transitions
        let ramp = c.remap.len() > 1 && !c.freeze;
        let map = ramp.then(|| {
            let (v, shaped) = warp(c, rate, units(c.start, rate) - lead, n, s.rate.frame_dur() / OFF);
            if shaped && first {
                self.notes.approximated("eased or held speed changes: as straight pieces, the source at every frame as it was", &here)
            }
            v
        });
        let (src, k) = if c.remap.is_empty() {
            let used = c.dur.mul_f64(speed);
            (if turned { (c.src_in - back(0), speed) } else { (c.src_in, speed) }, used).0
        } else {
            let (x, y) = c.source_range();
            (x, time_ratio(y - x, c.dur))
        };
        let begin = if turned { src - back(n - units(c.dur, rate) - lead).mul_f64(k) } else { src - back(lead).mul_f64(k) };
        let (id, slot_id, from) = match c.kind {
            ClipKind::Media => match self.master(s, c, ch)? {
                Some(x) => x,
                None => {
                    if first {
                        self.notes.dropped("clips without a medium", &here)
                    }
                    return Ok(component("Filler", data, n));
                }
            },
            ClipKind::Compound | ClipKind::Multicam if self.p.seq(c.sequence).is_some() => {
                let q = self.p.seq(c.sequence).context("no such timeline")?.clone();
                let id = self.composition(&q, false)?;
                // (its first track, or that of the angle, is what is seen and heard of it)
                let shown = |l: &[TrackRef]| l.iter().filter(|t| !t.muted && !t.clips.is_empty()).count();
                let pos = match ch {
                    Some(h) => self.heard_in(c).map(|x| x.0).and_then(|i| self.slots.get(&(q.id, true, i))).map(|k| k + h.of.1),
                    None => {
                        let mut all = q.video.iter().enumerate();
                        let i = if c.kind == ClipKind::Multicam { all.nth(c.angle as usize).filter(|x| !x.1.muted) } else { all.find(|x| !x.1.muted) };
                        i.and_then(|x| self.slots.get(&(q.id, false, x.0))).copied()
                    }
                };
                if first && c.kind == ClipKind::Multicam {
                    self.notes.approximated("multicam clips: written as nested timelines that show the chosen angle", &here)
                } else if first && shown(if ch.is_some() { &q.audio } else { &q.video }) > 1 {
                    self.notes.approximated("compound clips: one track of what is in them", &here)
                }
                match pos {
                    Some(k) => (id, k, Time::ZERO),
                    None => return Ok(component("Filler", data, n)),
                }
            }
            _ => {
                if first {
                    self.notes.dropped("titles, generators and adjustment clips", &here)
                }
                return Ok(component("Filler", data, n));
            }
        };
        // (transitions reach as far as there is something to play: less than a unit is missing; of a speed map the unit where the lowest source is)
        let start = match &map {
            Some(v) => back(unit_of((v.iter().map(|x| x.1).min().unwrap_or_default() - from).max(Time::ZERO), rate).0),
            None => (begin - from).max(Time::ZERO),
        };
        let called = self.mobs.iter().find(|m| m.0 == id).and_then(|m| m.1.text(0x4402)).is_some_and(|n| n == c.name);
        // (where the source lies between two units, Pounce says where)
        let between = !exact(start, rate);
        // (where a sound begins or ends between two units, Pounce says where, and where its source is then)
        let exactly = self.o.exact.get(&c.id).copied().or_else(|| Some((c.start, c.dur, c.src_in)).filter(|_| !(exact(c.start, rate) && exact(c.end(), rate))));
        let place = exactly.filter(|(a, d, _)| ch.is_some() && !(exact(*a, rate) && exact(*a + *d, rate))).map(|(a, d, src)| json!({"start": a.0, "end": (a + d).0, "src": (src - self.o.pieces.get(&c.id).map_or(Time::ZERO, |p| p.from)).0}));
        let head = self.heads.get(&c.id).filter(|_| ch.is_some()).cloned();
        let one = |len: i64, at: i64| {
            let x = clip(data, len, &id, slot_id, at);
            let x = match &head {
                Some(v) => said(x, HEAD, v),
                None => x,
            };
            let x = if called { x } else { said(x, CLIP, &json!(c.name)) };
            let x = if between { said(x, SOURCE, &json!(start.0)) } else { x };
            let x = match &place {
                Some(v) => said(x, PLACE, v),
                None => x,
            };
            if ch.is_some_and(|h| h.mix) { said(x, MIX, &json!("mono")) } else { x }
        };
        if !exact(start, rate) && first && ch.is_none() {
            self.notes.approximated("sources between two frames: the nearest", &here)
        }
        let stretched = c.freeze || (k - 1.0).abs() > 1e-9 || turned;
        let mut x = if c.freeze {
            if ch.is_some() {
                if first {
                    self.notes.dropped("sounds that stand still", &here)
                }
                return Ok(component("Filler", data, n));
            }
            self.op(REPEAT, n, vec![one(1, units(start, rate))], vec![])
        } else if let Some(v) = &map {
            if ch.is_some() && first {
                self.notes.approximated("speed of sounds: as it is for pictures", &here)
            }
            // the source from the front of its clip, which is as long as all that it reaches; and as one speed, for those who read no map
            let (k, f) = unit_of(v.iter().map(|x| x.1).max().unwrap_or_default() - from - start, rate);
            let m = (k + (f > 0.0) as i64).max(1);
            let points: Vec<(f64, f64)> = v.iter().map(|(at, x)| (*at, in_units(*x - from - start, rate))).collect();
            self.warped = true;
            let mut g = self.op(SPEED, n, vec![one(m, units(start, rate))], vec![offsets(&points), constant(RATIO, parts_of(n as f64 / m as f64))]);
            g.put_prop(0x0201, Prop::Weak(DATA, data.to_vec()));
            g
        } else if stretched {
            let m = ((n as f64 * k).round() as i64).max(1);
            // (how long it is for how long its source is, which lies on whole units)
            let (a, b) = parts_of(if turned { -1.0 } else { 1.0 } / k.max(1e-6));
            if ch.is_some() {
                // (the operation is one of pictures: a sound that is stretched says its length)
                if first {
                    self.notes.approximated("speed of sounds: as it is for pictures", &here)
                }
            }
            let mut g = self.op(SPEED, n, vec![one(m, units(start, rate))], vec![constant(RATIO, (a, b))]);
            g.put_prop(0x0201, Prop::Weak(DATA, data.to_vec()));
            g
        } else {
            one(n, units(start, rate))
        };
        if let Some(h) = ch {
            x = if h.silent { self.op(GAIN, n, vec![x], vec![constant(AMPLITUDE, (0, 1))]) } else { self.levels(t, c, x, n, lead, rate, &here, first) }
        }
        Ok(x)
    }
    /// Volume and pan of a sound, as operations around it.
    #[allow(clippy::too_many_arguments)]
    fn levels(&mut self, t: &Track, c: &Clip, x: Obj, n: i64, lead: i64, rate: (i64, i64), here: &str, first: bool) -> Obj {
        let s = schemas::clip_audio();
        let mut x = x;
        // the fader of its track, where it stands still, is in the level of the clip
        let ts = schemas::track_audio();
        let fader = if t.audio.animated("volume") {
            if first {
                self.notes.dropped("faders that move", here)
            }
            0.0
        } else {
            t.audio.float(ts, "volume", Time::ZERO)
        };
        if first && (t.audio.iter().any(|p| &*p.id != "volume") || t.afx.iter().any(|e| e.enabled)) {
            self.notes.dropped("pans and effects of tracks", here)
        }
        let factor = |db: f32| if db <= -99.9 { 0.0 } else { 10f64.powf(db as f64 / 20.0) };
        let len = Time((n as i128 * rate.1 as i128 * FLICKS as i128 / rate.0 as i128) as i64);
        let lead = Time((lead as i128 * rate.1 as i128 * FLICKS as i128 / rate.0 as i128) as i64);
        if c.audio.animated("volume") {
            let all: Vec<Keyframe> = c.audio.keys("volume").map(|k| k.to_vec()).unwrap_or_default();
            let keys = curve(&c.audio, &all, c.key_origin, lead, len, &|db| factor(db + fader));
            let hold = all.iter().all(|k| k.interp == Interp::Hold);
            if first && !hold {
                self.notes.approximated("volume keyframes: the format interpolates gain, not decibels", here)
            }
            x = self.op(GAIN, n, vec![x], vec![varying(AMPLITUDE, &keys, hold)])
        } else {
            let v = c.audio.float(s, "volume", c.key_origin) + fader;
            if v.abs() > 1e-4 {
                x = self.op(GAIN, n, vec![x], vec![constant(AMPLITUDE, parts_of(factor(v)))])
            }
        }
        let pan = c.audio.float(s, "pan", c.key_origin);
        if pan.abs() > 1e-3 || c.audio.animated("pan") {
            if c.audio.animated("pan") && first {
                self.notes.approximated("pan keyframes: where they begin", here)
            }
            x = self.op(PAN, n, vec![x], vec![constant(PAN_VALUE, parts_of(pan as f64 / 200.0 + 0.5))])
        }
        if !c.afx.is_empty() && first {
            self.notes.dropped("effects of sound", here)
        }
        x
    }
    /// The master package of a clip: its id, the slot, and where what it holds begins in the recording.
    fn master(&mut self, s: &Sequence, c: &Clip, ch: Option<Heard>) -> Result<Option<(Vec<u8>, u32, Time)>> {
        let Some(m) = self.p.media.get(&c.media).cloned() else { return Ok(None) };
        let piece = self.o.pieces.get(&c.id).filter(|_| ch.is_some()).cloned();
        let key = match &piece {
            Some(p) => format!("piece {}", p.path.display()),
            None => format!("media {}", c.media),
        };
        if !self.media.contains_key(&key) {
            let made = match &piece {
                Some(p) => self.sound_piece(&m, p),
                None => self.medium(s, &m),
            };
            self.media.insert(key.clone(), made);
        }
        let x = &self.media[&key];
        let want = match ch {
            None => (false, c.stream, 0),
            Some(h) => (true, h.of.0, h.of.1),
        };
        let slot = x.slots.get(&want).or_else(|| x.slots.iter().find(|y| !want.0 && !y.0.0).map(|y| y.1));
        Ok(slot.map(|k| (x.id.clone(), *k, x.from)))
    }
    fn file(&mut self, name: &str, key: &str, mut desc: Obj, rate: (i64, i64), len: i64, path: &str, slots: Vec<Obj>, external: bool) -> Vec<u8> {
        desc.put_ratio(0x3001, rate.0, rate.1).put(0x3002, len.to_le_bytes());
        desc.put_prop(0x3004, Prop::Weak(CONTAINERS, if external { EXTERNAL } else { INSIDE }.to_vec()));
        if external {
            let mut l = new("NetworkLocator");
            l.put_text(0x4001, &url::from_path(path));
            desc.put_prop(0x2f01, Prop::List(vec![l]));
        }
        // (several items of one recording are of one file, unless something else is said of it: its tape, its timecode)
        let mut n = 0;
        loop {
            let id = mob_id(&if n == 0 { format!("file {key}") } else { format!("file {key} {n}") });
            let mut m = mob("SourceMob", &id, name, slots.clone());
            m.put_prop(0x4701, Prop::One(Box::new(desc.clone())));
            match self.mobs.iter().find(|x| x.0 == id) {
                Some(x) if x.1 == m => return id,
                Some(_) => n += 1,
                None => {
                    self.mobs.push((id.clone(), m));
                    return id;
                }
            }
        }
    }
    /// The packages of a recording: the master, a file for its picture and for each of its sounds, a tape where it says a timecode.
    fn medium(&mut self, s: &Sequence, m: &MediaItem) -> Master {
        let id = mob_id(&format!("master {} {}", m.id, m.path));
        let mut x = Master { id: id.clone(), ..Default::default() };
        let name = if m.path.is_empty() { m.name.clone() } else { file_name(&m.path).to_string() };
        let mut slots = vec![];
        let vrate = m.info.video.first().map_or(rate_of(s.rate), |v| rate_of(v.rate));
        let long = |r: (i64, i64)| units(m.info.duration, r).max(0);
        let tape = m.info.start_tc.map(|start| {
            let r = m.info.tc_rate.or(m.info.video.first().map(|v| v.rate)).unwrap_or(s.rate);
            let reel = if m.info.reel.is_empty() { m.name.clone() } else { m.field("reel").to_string() };
            (self.tape(&reel, r, m.info.drop_frame), r, start)
        });
        let origin = |data: Guid, rate: (i64, i64), len: i64| match &tape {
            // the tape runs from midnight: where the file begins on it is its timecode
            Some((t, r, start)) => clip(data, len, t, if data == PICTURE { 1 } else { 2 }, units(r.from_frame(*start), rate)),
            None => clip(data, len, &[0; 32], 0, 0),
        };
        for (i, v) in m.info.video.iter().enumerate().take(16) {
            let rate = rate_of(v.rate);
            let len = if v.frames > 0 { v.frames } else { long(rate) };
            let mut d = new("CDCIDescriptor");
            let (w, h) = (v.width, v.height);
            d.put(0x3202, h.to_le_bytes()).put(0x3203, w.to_le_bytes()).put(0x3204, h.to_le_bytes()).put(0x3205, w.to_le_bytes()).put(0x3208, h.to_le_bytes()).put(0x3209, w.to_le_bytes());
            d.put(0x320c, vec![0]).put(0x320d, [0i32, 0].iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>()).put_ratio(0x320e, w as i64, h.max(1) as i64);
            d.put(0x3301, (v.bit_depth as u32).to_le_bytes()).put(0x3302, if v.chroma == 444 { 1u32 } else { 2 }.to_le_bytes()).put(0x3308, if v.chroma == 420 { 2u32 } else { 1 }.to_le_bytes());
            let f = self.file(&name, &format!("v{i} {}", m.path), d, rate, len, &m.path, vec![slot(1, "V1", rate, origin(PICTURE, rate, len), Some(1))], true);
            let k = slots.len() as u32 + 1;
            slots.push(slot(k, &format!("V{}", i + 1), rate, clip(PICTURE, len, &f, 1, 0), Some(i as u32 + 1)));
            x.slots.insert((false, i as u32, 0), k);
        }
        let mut track = 1;
        for (i, a) in m.info.audio.iter().enumerate().take(64) {
            let rate = (a.sample_rate.max(1) as i64, 1);
            let (len, n) = (long(rate), a.channels.clamp(1, 64));
            let bits = 24u32;
            let mut d = new("PCMDescriptor");
            d.put_ratio(0x3d03, rate.0, rate.1).put(0x3d07, n.to_le_bytes()).put(0x3d01, bits.to_le_bytes()).put(0x3d0a, ((n * bits / 8) as u16).to_le_bytes()).put(0x3d09, (a.sample_rate * n * bits / 8).to_le_bytes());
            let f = self.file(&name, &format!("a{i} {}", m.path), d, rate, len, &m.path, vec![slot(1, "A1", rate, origin(SOUND, rate, len), Some(1))], true);
            for ch in 0..n {
                let k = slots.len() as u32 + 1;
                let mut c = clip(SOUND, len, &f, 1, 0);
                if n > 1 {
                    c.put(0x1103, (ch + 1).to_le_bytes());
                }
                slots.push(slot(k, &format!("A{track}"), rate, c, Some(track)));
                x.slots.insert((true, i as u32, ch), k);
                track += 1
            }
        }
        let _ = vrate;
        self.mobs.push((id.clone(), mob("MasterMob", &id, &m.name, slots)));
        x
    }
    /// Sound that was taken out of a recording.
    fn sound_piece(&mut self, m: &MediaItem, p: &Piece) -> Master {
        let name = file_stem(&p.path.to_string_lossy()).to_string();
        let key = format!("piece {}", file_name(&p.path.to_string_lossy()));
        let id = mob_id(&format!("master {key}"));
        let rate = (p.rate as i64, 1);
        let frame = (p.channels * p.bits / 8).max(1);
        let len = (p.data.1 / frame as u64) as i64;
        let mut d = new("PCMDescriptor");
        d.put_ratio(0x3d03, rate.0, rate.1).put(0x3d07, p.channels.to_le_bytes()).put(0x3d01, p.bits.to_le_bytes()).put(0x3d0a, (frame as u16).to_le_bytes()).put(0x3d09, (p.rate * frame).to_le_bytes());
        d.put_prop(0x3005, Prop::Weak(CODECS, PCM.to_vec()));
        let tape = m.info.start_tc.map(|start| {
            let r = m.info.tc_rate.or(m.info.video.first().map(|v| v.rate)).unwrap_or_default();
            let reel = if m.info.reel.is_empty() { m.name.clone() } else { m.field("reel").to_string() };
            (self.tape(&reel, r, m.info.drop_frame), r.from_frame(start) + p.from)
        });
        let origin = match &tape {
            Some((t, at)) => clip(SOUND, len, t, 2, units(*at, rate)),
            None => clip(SOUND, len, &[0; 32], 0, 0),
        };
        let path = p.path.to_string_lossy().into_owned();
        let f = self.file(&name, &key, d, rate, len, &path, vec![slot(1, "A1", rate, origin, Some(1))], !self.o.embed);
        if self.o.embed {
            let mut e = new("EssenceData");
            e.put(0x2701, f.clone()).put_prop(0x2702, Prop::Put(Content::File { path: p.path.clone(), from: p.data.0, len: p.data.1 }));
            self.essence.push((f.clone(), e))
        }
        let mut x = Master { id: id.clone(), from: p.from, ..Default::default() };
        let mut slots = vec![];
        for ch in 0..p.channels.max(1) {
            let mut c = clip(SOUND, len, &f, 1, 0);
            if p.channels > 1 {
                c.put(0x1103, (ch + 1).to_le_bytes());
            }
            slots.push(slot(ch + 1, &format!("A{}", ch + 1), rate, c, Some(ch + 1)));
            x.slots.insert((true, 0, ch), ch + 1);
        }
        self.mobs.push((id.clone(), mob("MasterMob", &id, &name, slots)));
        x
    }
    /// A tape that runs a day from midnight.
    fn tape(&mut self, reel: &str, r: FrameRate, drop: bool) -> Vec<u8> {
        let id = mob_id(&format!("tape {reel} {}/{} {drop}", r.num, r.den));
        if self.mobs.iter().any(|m| m.0 == id) {
            return id;
        }
        let rate = rate_of(r);
        let len = r.nominal() * 86_400;
        let mut tc = component("Timecode", TIMECODE, len);
        tc.put(0x1501, 0i64.to_le_bytes()).put(0x1502, (r.nominal() as u16).to_le_bytes()).put(0x1503, vec![drop as u8]);
        let none = |data| clip(data, len, &[0; 32], 0, 0);
        let mut m = mob("SourceMob", &id, reel, vec![slot(1, "V1", rate, none(PICTURE), Some(1)), slot(2, "A1", rate, none(SOUND), Some(1)), slot(3, "TC1", rate, tc, Some(1))]);
        m.put_prop(0x4701, Prop::One(Box::new(new("TapeDescriptor"))));
        self.mobs.push((id.clone(), m));
        id
    }
    /// A movie (or a sound) of the whole, to work against.
    fn reference(&mut self, name: &str, path: &std::path::Path, dur: Time, s: &Sequence) -> Vec<u8> {
        let rate = rate_of(s.rate);
        let len = s.rate.to_frame_round(dur);
        let mut d = new("CDCIDescriptor");
        let (w, h) = s.stored();
        d.put(0x3202, h.to_le_bytes()).put(0x3203, w.to_le_bytes()).put(0x320c, vec![0]).put(0x320d, [0i32, 0].iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>()).put_ratio(0x320e, w as i64, h.max(1) as i64);
        d.put(0x3301, 8u32.to_le_bytes()).put(0x3302, 2u32.to_le_bytes());
        let p = path.to_string_lossy().into_owned();
        let f = self.file(name, &format!("reference {name}"), d, rate, len, &p, vec![slot(1, "V1", rate, clip(PICTURE, len, &[0; 32], 0, 0), Some(1))], true);
        let id = mob_id(&format!("master reference {name}"));
        self.mobs.push((id.clone(), mob("MasterMob", &id, name, vec![slot(1, "V1", rate, clip(PICTURE, len, &f, 1, 0), Some(1))])));
        id
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ImportOptions, import};
    use std::sync::Arc;
    const R: FrameRate = FrameRate::new(25, 1);
    /// A document in which the two slots of a sound are one, whose clip combines them.
    fn combined(order: [usize; 2], off: i64, name: &str) -> (Project, Sequence, Vec<String>) {
        let mut p = Project::default();
        let dur = R.from_frame(1000);
        let a = AudioStream { codec: "pcm".into(), channels: 2, sample_rate: 48_000, duration: dur, ..Default::default() };
        let m = p.add_media(MediaItem { name: "two.wav".into(), path: "/x/two.wav".into(), info: MediaInfo { audio: vec![a], duration: dur, ..Default::default() }, ..Default::default() });
        let c = Clip { id: p.new_id(), media: m, name: "two.wav".into(), start: R.from_frame(10), dur: R.from_frame(50), src_in: R.from_frame(100), ..Default::default() };
        let t = Track { id: p.new_id(), name: "Both".into(), kind: TrackKind::Audio, clips: vec![Arc::new(c)], ..Default::default() };
        let s = p.add_sequence(Sequence { name: "S".into(), rate: R, width: 320, height: 180, audio: vec![Arc::new(t)], ..Default::default() });
        let mut notes = Notes::default();
        let b = super::super::bytes(&p, p.seq(s).unwrap(), &mut notes).unwrap();
        let c = cfb::Cfb::open(&b).unwrap();
        let mut root = super::super::store::read(&c, &[0x0001]).unwrap();
        // into the composition
        fn at<'o>(o: &'o mut Obj, pid: u16) -> &'o mut Obj {
            match o.props.get_mut(&pid) {
                Some(Prop::One(x)) => x,
                _ => panic!("{pid:x}"),
            }
        }
        {
            let header = at(&mut root, 0x0002);
            let dict = at(header, 0x3b04);
            let op = auid("11112222-0000-0000-0000-000000000001");
            let mut d = new("OperationDefinition");
            d.put(0x1b01, op).put_text(0x1b02, name);
            dict.put_prop(0x2603, Prop::Set(vec![(op.to_vec(), d)]));
            let content = at(header, 0x3b03);
            let Some(Prop::Set(mobs)) = content.props.get_mut(&0x1901) else { panic!("mobs") };
            let comp = &mut mobs.iter_mut().find(|m| m.1.class == class_id("CompositionMob")).unwrap().1;
            let Some(Prop::List(slots)) = comp.props.get_mut(&0x4403) else { panic!("slots") };
            let clips: Vec<Obj> = slots.iter().filter(|s| s.text(0x4802).is_some_and(|n| n.starts_with("Both"))).map(|s| s.one(0x4803).unwrap().list(0x1001)[1].clone()).collect();
            assert_eq!(clips.len(), 2);
            let mut inputs: Vec<Obj> = order.iter().map(|k| clips[*k].clone()).collect();
            let from = inputs[1].int(0x1201).unwrap();
            inputs[1].put(0x1201, (from + off).to_le_bytes());
            slots.retain(|s| s.text(0x4802).is_none_or(|n| !n.starts_with("Both")));
            let mut g = component("OperationGroup", SOUND, 50);
            g.put_prop(0x0b01, Prop::Weak(OPERATIONS, op.to_vec())).put_prop(0x0b02, Prop::List(inputs));
            slots.push(slot(9, "Both", (25, 1), sequence(SOUND, vec![component("Filler", SOUND, 10), g]), Some(1)))
        }
        root.put_prop(0x0001, Prop::One(Box::new(dictionary())));
        let mut t = Table::default();
        let k = model();
        let mut st = storage(&root, &mut t, &|pid| k.name(pid), &|pid| k.key(pid)).unwrap();
        st.items.push(("referenced properties".into(), cfb::Item::Stream(Content::Bytes(t.bytes()))));
        let mut w = std::io::Cursor::new(vec![]);
        cfb::write(&mut w, &st, auid("0d010201-0200-0000-060e-2b3403020101")).unwrap();
        let mut q = Project::default();
        let r = import(&mut q, &w.into_inner(), "aaf", &ImportOptions::default()).unwrap();
        let s = (**q.seq(r.sequences[0]).unwrap()).clone();
        (q, s, r.warnings.iter().map(|w| w.to_string()).collect())
    }
    /// The units that sound is written in: frames where every cut and every end of a transition (from and to nothing too) lies on one, else samples
    /// (judge19's weak test: sound written in samples also where all is on frames was seen by nothing, as Pounce's own trip reads both).
    #[test]
    fn sound_in_frames_where_all_is_on_frames() {
        let units = |tail: Time| {
            let mut p = Project::default();
            let dur = R.from_frame(1000);
            let a = AudioStream { codec: "pcm".into(), channels: 2, sample_rate: 48_000, duration: dur, ..Default::default() };
            let m = p.add_media(MediaItem { name: "a.wav".into(), path: "/x/a.wav".into(), info: MediaInfo { audio: vec![a], duration: dur, ..Default::default() }, ..Default::default() });
            let d = |n: i64, al: f32| Some(Transition { kind: "audio_fade".into(), dur: R.from_frame(n), align: al, ..Default::default() });
            let c1 = Clip { id: p.new_id(), media: m, name: "a".into(), start: R.from_frame(10), dur: R.from_frame(50), src_in: R.from_frame(100), head: d(6, 0.0), ..Default::default() };
            let c2 = Clip { id: p.new_id(), media: m, name: "b".into(), start: R.from_frame(60), dur: R.from_frame(40), src_in: R.from_frame(300), head: d(8, 0.5), tail: Some(Transition { dur: tail, ..d(1, 0.5).unwrap() }), ..Default::default() };
            let t = Track { id: p.new_id(), name: "Snd".into(), kind: TrackKind::Audio, clips: vec![Arc::new(c1), Arc::new(c2)], ..Default::default() };
            let s = p.add_sequence(Sequence { name: "S".into(), rate: R, width: 320, height: 180, sample_rate: 48_000, audio: vec![Arc::new(t)], ..Default::default() });
            let b = super::super::bytes(&p, p.seq(s).unwrap(), &mut Notes::default()).unwrap();
            let c = cfb::Cfb::open(&b).unwrap();
            let f = super::super::read::File::open(&c).unwrap();
            let comp = f.mobs().into_iter().find(|m| m.1.class == class_id("CompositionMob")).unwrap().1;
            comp.list(0x4403).iter().filter(|s| s.text(0x4802).is_some_and(|n| n.starts_with("Snd"))).map(|s| s.ratio(0x4b01).unwrap()).collect::<Vec<_>>()
        };
        assert_eq!(units(R.from_frame(5)), vec![(25, 1), (25, 1)], "all on frames");
        assert_eq!(units(R.from_frame(5) + Time::from_scale(7, 48_000)), vec![(48_000, 1), (48_000, 1)], "a transition to nothing that ends between frames");
    }
    /// Sounds side by side in one clip: channels of one recording at one place are a clip of these, in their order; other ones, or what adds them up, are said.
    #[test]
    fn sounds_combined_in_one_clip() {
        for (order, want) in [([0, 1], vec![]), ([1, 0], vec![2, 1])] {
            let (_, s, said) = combined(order, 0, "Audio Channel Combiner");
            let c = &s.audio[0].clips[0];
            assert_eq!((s.audio.len(), s.audio[0].clips.len(), c.channel_mode, c.channel_order.clone(), R.to_frame_round(c.start), R.to_frame_round(c.src_in)), (1, 1, 0, want, 10, 100));
            assert!(said.is_empty(), "{said:?}");
        }
        for (off, name, order) in [(3, "Audio Channel Combiner", [0, 1]), (0, "Mono Audio Mixdown", [0, 1]), (0, "Audio Channel Combiner", [1, 1])] {
            let (_, s, said) = combined(order, off, name);
            assert_eq!((s.audio[0].clips.len(), s.audio[0].clips[0].channel_mode), (1, order[0] as u8 + 1), "{name} {off}");
            assert!(said.iter().any(|n| n.contains("the first of them")), "{said:?}");
        }
    }
}
