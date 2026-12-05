//! Buses, sends, fader groups and where the sound of a track goes. The program bus is `Sequence::master`; id 0 stands for it.
use crate::model::*;
use crate::params::ParamSet;
use pn_base::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::Arc;

/// How the channels of the clips on a track are read; everything is folded to stereo (see `pn_audio::formats` for the matrices).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum ChannelFormat {
    /// What the file says; more than two channels are folded down.
    #[default] Stereo,
    /// One channel on both sides.
    Mono,
    /// L R C LFE Ls Rs, whatever the file says.
    Surround51,
    /// L R C LFE Lss Rss Lrs Rrs, whatever the file says.
    Surround71,
    /// Discrete channels without positions: odd ones left, even ones right.
    Adaptive,
    /// Of a bus: a sound field. It is decoded for the loudspeakers of what it goes into (`pn_audio::field_bus`).
    Ambisonic,
}
pub const CHANNEL_FORMATS: [ChannelFormat; 6] =
    [ChannelFormat::Stereo, ChannelFormat::Mono, ChannelFormat::Surround51, ChannelFormat::Surround71, ChannelFormat::Adaptive, ChannelFormat::Ambisonic];
impl ChannelFormat {
    pub fn id(self) -> &'static str {
        match self {
            ChannelFormat::Stereo => "stereo",
            ChannelFormat::Mono => "mono",
            ChannelFormat::Surround51 => "5.1",
            ChannelFormat::Surround71 => "7.1",
            ChannelFormat::Adaptive => "adaptive",
            ChannelFormat::Ambisonic => "ambisonic",
        }
    }
    /// Channels of a main output or a bus of this format (one that has no loudspeakers of its own is stereo).
    pub fn channels(self) -> usize {
        match self {
            ChannelFormat::Mono => 1,
            ChannelFormat::Surround51 => 6,
            ChannelFormat::Surround71 => 8,
            _ => 2,
        }
    }
    /// The same as pairs: L R, C LFE, Ls Rs, Lrs Rrs.
    pub fn pairs(self) -> usize {
        self.channels().div_ceil(2)
    }
    /// What a main output can be.
    pub fn of_main(self) -> bool {
        !matches!(self, ChannelFormat::Adaptive | ChannelFormat::Ambisonic)
    }
    pub fn parse(s: &str) -> Option<ChannelFormat> {
        CHANNEL_FORMATS.into_iter().find(|f| f.id() == s || s == "surround51" && *f == ChannelFormat::Surround51 || s == "surround71" && *f == ChannelFormat::Surround71)
    }
}
/// Which channels of a main output (or bus) of more than two a strip goes to.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum BedChannels {
    /// Where its panner puts it.
    #[default] Panned,
    /// L and R.
    Front,
    /// The centre alone, as one channel.
    Center,
    /// The LFE alone, as one channel.
    Lfe,
    /// The surrounds (of 7.1 those at the sides).
    Surround,
    /// The surrounds behind (of 5.1 the surrounds).
    Rear,
}
pub const BED_CHANNELS: [BedChannels; 6] = [BedChannels::Panned, BedChannels::Front, BedChannels::Center, BedChannels::Lfe, BedChannels::Surround, BedChannels::Rear];
impl BedChannels {
    pub fn id(self) -> &'static str {
        match self {
            BedChannels::Panned => "panned",
            BedChannels::Front => "front",
            BedChannels::Center => "center",
            BedChannels::Lfe => "lfe",
            BedChannels::Surround => "surround",
            BedChannels::Rear => "rear",
        }
    }
    pub fn parse(s: &str) -> Option<BedChannels> {
        BED_CHANNELS.into_iter().find(|c| c.id() == s)
    }
}
/// What moving a control of a strip does while the timeline plays.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum AutoMode {
    /// Keyframes are followed; a move changes them as everywhere else.
    #[default] Read,
    /// Writes while the control is held and goes back to what was there.
    Touch,
    /// Writes from the first move until playback stops.
    Latch,
    /// Writes from the start of playback until it stops.
    Write,
    /// As touch, but moves what is there up and down.
    Trim,
}
pub const AUTO_MODES: [AutoMode; 5] = [AutoMode::Read, AutoMode::Touch, AutoMode::Latch, AutoMode::Write, AutoMode::Trim];
impl AutoMode {
    pub fn id(self) -> &'static str {
        match self {
            AutoMode::Read => "read",
            AutoMode::Touch => "touch",
            AutoMode::Latch => "latch",
            AutoMode::Write => "write",
            AutoMode::Trim => "trim",
        }
    }
    pub fn parse(s: &str) -> Option<AutoMode> {
        AUTO_MODES.into_iter().find(|m| m.id() == s)
    }
}
crate::foreign::lenient!(ChannelFormat, BedChannels, AutoMode);

/// A copy of a signal that goes to a bus with its own level.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SendTo {
    pub id: Id,
    pub bus: Id,
    /// schemas::send(): level, pan, pre, on.
    #[serde(skip_serializing_if = "dflt")] pub params: ParamSet,
}
/// Where the sound of a track or bus goes.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Feed {
    /// Bus behind the fader, 0 = the main output.
    #[serde(skip_serializing_if = "dflt")] pub out: Id,
    /// Goes nowhere but through its sends.
    #[serde(skip_serializing_if = "dflt")] pub sends_only: bool,
    #[serde(skip_serializing_if = "dflt")] pub sends: Vec<SendTo>,
    /// Fader group, 0 = none.
    #[serde(skip_serializing_if = "dflt")] pub vca: Id,
    /// Of a track how the channels of its clips are read, of a bus what it is: stereo, mono, 5.1, 7.1 or a sound field.
    #[serde(skip_serializing_if = "dflt")] pub format: ChannelFormat,
    /// Where it goes in a main output or bus of more than two channels.
    #[serde(skip_serializing_if = "dflt")] pub channels: BedChannels,
    #[serde(skip_serializing_if = "dflt")] pub auto: AutoMode,
    /// Of a track of sound: it is a layer of that track (another recording of the same), 0 = none. A layer is not heard; parts of it are promoted.
    #[serde(skip_serializing_if = "dflt")] pub layer_of: Id,
}
/// Tracks that are kept together: they are shown small while it is closed, and switched as one.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Folder {
    pub id: Id,
    pub name: String,
    #[serde(skip_serializing_if = "dflt")] pub label: LabelColor,
    #[serde(skip_serializing_if = "dflt")] pub closed: bool,
}
impl Folder {
    pub const MOST: usize = 256;
}
/// A sum of tracks and other buses with a strip of its own: a submix, or the return of an effect.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Bus {
    pub id: Id,
    pub name: String,
    #[serde(skip_serializing_if = "dflt")] pub label: LabelColor,
    #[serde(skip_serializing_if = "dflt")] pub muted: bool,
    #[serde(skip_serializing_if = "dflt")] pub solo: bool,
    /// schemas::track_audio().
    #[serde(skip_serializing_if = "dflt")] pub audio: ParamSet,
    #[serde(skip_serializing_if = "dflt")] pub afx: Vec<Effect>,
    #[serde(skip_serializing_if = "dflt")] pub feed: Feed,
}
/// A fader that stands for the faders of its members (nothing is summed).
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Vca {
    pub id: Id,
    pub name: String,
    #[serde(skip_serializing_if = "dflt")] pub label: LabelColor,
    #[serde(skip_serializing_if = "dflt")] pub muted: bool,
    #[serde(skip_serializing_if = "dflt")] pub solo: bool,
    /// schemas::vca(): volume.
    #[serde(skip_serializing_if = "dflt")] pub params: ParamSet,
    /// The group it is in itself, 0 = none: its members follow that one too.
    #[serde(skip_serializing_if = "dflt")] pub vca: Id,
}
pub type BusRef = Arc<Bus>;
/// What a track is for, by its name.
pub const ROLES: [&str; 4] = ["dialogue", "music", "sfx", "ambience"];
pub fn role(name: &str) -> Option<&'static str> {
    let n = name.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| n.contains(w));
    if has(&["music", "bgm", "音乐", "配乐", "score"]) {
        Some("music")
    } else if has(&["dialog", "dx", "vo", "voice", "人声", "对白", "旁白", "口播", "speech"]) {
        Some("dialogue")
    } else if has(&["sfx", "fx", "音效", "effect"]) {
        Some("sfx")
    } else if has(&["amb", "环境", "room", "atmo"]) {
        Some("ambience")
    } else {
        None
    }
}
/// Buses of one timeline, and sends of one strip.
pub const MAX_BUSES: usize = 64;
pub const MAX_SENDS: usize = 16;
/// Fader groups of one timeline.
pub const MAX_VCAS: usize = 64;

impl Feed {
    /// Where it goes: (send id or 0 for the strip's own output, bus or 0 for the main output).
    pub fn edges(&self) -> impl Iterator<Item = (Id, Id)> + '_ {
        (!self.sends_only).then_some((0, self.out)).into_iter().chain(self.sends.iter().map(|x| (x.id, x.bus)))
    }
    pub fn goes_to(&self, bus: Id) -> bool {
        self.edges().any(|e| e.1 == bus)
    }
    /// It goes the same way, whatever the ids of its sends are.
    pub fn same_way(&self, o: &Feed) -> bool {
        (self.out, self.sends_only, self.vca, self.channels) == (o.out, o.sends_only, o.vca, o.channels)
            && self.sends.len() == o.sends.len()
            && self.sends.iter().zip(&o.sends).all(|(a, b)| a.bus == b.bus && a.params == b.params)
    }
    /// To the main output, and nowhere else.
    pub fn straight(&self) -> bool {
        self.same_way(&Feed::default())
    }
    /// Some of it is taken before the fader.
    pub fn early(&self) -> bool {
        self.sends.iter().any(|x| x.params.keys("pre").is_some() || x.params.float(crate::schemas::send(), "pre", Time::ZERO) > 0.5)
    }
    /// Removes every connection to `bus`; its output goes to `instead`.
    pub fn leave(&mut self, bus: Id, instead: Id) {
        if self.out == bus {
            self.out = instead;
        }
        self.sends.retain(|x| x.bus != bus);
    }
}
impl Sequence {
    /// What the output of a strip goes into: a bus, or the main output.
    pub fn goes_into(&self, id: Id) -> ChannelFormat {
        match self.feed(id) {
            Some(f) if f.sends_only => ChannelFormat::Stereo,
            Some(f) if f.out != 0 => self.bus(f.out).map_or(ChannelFormat::Stereo, |b| b.feed.format),
            _ => self.main_format,
        }
    }
    /// As how many pairs of channels an audio track is played: one of 5.1 or 7.1 that goes, channel by channel, into an output of more than two keeps its
    /// own; anywhere else it is folded to the two of the mix.
    pub fn keeps(&self, track: Id) -> usize {
        match self.audio.iter().find(|t| t.id == track).map(|t| &t.feed) {
            Some(f) if f.channels == BedChannels::Panned && self.goes_into(track).pairs() > 1 => f.format.pairs(),
            _ => 1,
        }
    }
    /// The panner of more than two channels places a strip: it is two channels itself, goes through its panner, and into more than two.
    pub fn placed(&self, id: Id) -> bool {
        let Some(f) = self.feed(id) else { return false };
        let own = self.bus(id).is_some() && f.format.pairs() > 1 || self.keeps(id) > 1;
        !own && f.channels == BedChannels::Panned && self.goes_into(id).pairs() > 1
    }
    /// Its main output or a bus has more than two channels.
    pub fn beds(&self) -> bool {
        self.main_format.pairs() > 1 || self.buses.iter().any(|b| b.feed.format.pairs() > 1)
    }
    pub fn folder(&self, id: Id) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }
    /// Layers of a track of sound, in their order.
    pub fn layers(&self, track: Id) -> impl Iterator<Item = &TrackRef> {
        self.audio.iter().filter(move |t| track != 0 && t.feed.layer_of == track)
    }
    pub fn bus(&self, id: Id) -> Option<&BusRef> {
        self.buses.iter().find(|b| b.id == id)
    }
    pub fn bus_mut(&mut self, id: Id) -> Option<&mut Bus> {
        self.buses.iter_mut().find(|b| b.id == id).map(Arc::make_mut)
    }
    pub fn vca(&self, id: Id) -> Option<&Vca> {
        self.vcas.iter().find(|v| v.id == id)
    }
    /// A fader group and those it is in, from the inside out.
    pub fn groups(&self, id: Id) -> impl Iterator<Item = &Vca> {
        // (one that is in itself is refused; here it would only end)
        std::iter::successors(self.vca(id).filter(|_| id != 0), |v| self.vca(v.vca).filter(|_| v.vca != 0)).take(MAX_VCAS)
    }
    /// Tracks, buses and groups right under a fader group.
    pub fn members(&self, group: Id) -> impl Iterator<Item = Id> + '_ {
        let strips = self.feeds().filter(move |(_, f)| f.vca == group).map(|x| x.0);
        strips.chain(self.vcas.iter().filter(move |v| v.vca == group).map(|v| v.id))
    }
    pub fn vca_mut(&mut self, id: Id) -> Option<&mut Vca> {
        self.vcas.iter_mut().find(|v| v.id == id)
    }
    /// "B1", "B2", ...
    pub fn bus_label(&self, id: Id) -> String {
        self.buses.iter().position(|b| b.id == id).map(|i| format!("B{}", i + 1)).unwrap_or_default()
    }
    /// The feed of a track or bus.
    pub fn feed(&self, id: Id) -> Option<&Feed> {
        self.audio.iter().find(|t| t.id == id).map(|t| &t.feed).or_else(|| self.bus(id).map(|b| &b.feed))
    }
    pub fn feed_mut(&mut self, id: Id) -> Option<&mut Feed> {
        if self.buses.iter().any(|b| b.id == id) {
            return self.bus_mut(id).map(|b| &mut b.feed);
        }
        self.audio.iter_mut().find(|t| t.id == id).map(|t| &mut Arc::make_mut(t).feed)
    }
    /// The strip and the effects of a track or bus, 0 = the program bus.
    pub fn strip(&self, id: Id) -> Option<(&ParamSet, &Vec<Effect>)> {
        if id == 0 {
            return Some((&self.master, &self.master_fx));
        }
        let t = self.audio.iter().find(|t| t.id == id).map(|t| (&t.audio, &t.afx));
        t.or_else(|| self.bus(id).map(|b| (&b.audio, &b.afx)))
    }
    pub fn strip_mut(&mut self, id: Id) -> Option<(&mut ParamSet, &mut Vec<Effect>)> {
        if id == 0 {
            return Some((&mut self.master, &mut self.master_fx));
        }
        if let Some(i) = self.buses.iter().position(|b| b.id == id) {
            let b = Arc::make_mut(&mut self.buses[i]);
            return Some((&mut b.audio, &mut b.afx));
        }
        self.audio.iter_mut().find(|t| t.id == id).map(|t| {
            let t = Arc::make_mut(t);
            (&mut t.audio, &mut t.afx)
        })
    }
    /// Effects of the program bus and of the buses.
    pub fn mix_fx(&self) -> impl Iterator<Item = &Effect> {
        self.master_fx.iter().chain(self.buses.iter().flat_map(|b| b.afx.iter()))
    }
    /// The chain (program bus or bus) an effect is in.
    pub fn mix_fx_mut(&mut self, fx: Id) -> Option<&mut Vec<Effect>> {
        if self.master_fx.iter().any(|e| e.id == fx) {
            return Some(&mut self.master_fx);
        }
        let i = self.buses.iter().position(|b| b.afx.iter().any(|e| e.id == fx))?;
        Some(&mut Arc::make_mut(&mut self.buses[i]).afx)
    }
    /// Every feed of the mixer with its owner.
    pub fn feeds(&self) -> impl Iterator<Item = (Id, &Feed)> {
        self.audio.iter().map(|t| (t.id, &t.feed)).chain(self.buses.iter().map(|b| (b.id, &b.feed)))
    }
    /// Takes a bus away: what went to it goes where it went.
    pub fn remove_bus(&mut self, id: Id) -> bool {
        let Some(i) = self.buses.iter().position(|b| b.id == id) else { return false };
        let b = self.buses.remove(i);
        let to = if b.feed.sends_only { 0 } else { b.feed.out };
        for t in self.audio.iter_mut().filter(|t| t.feed.goes_to(id)) {
            Arc::make_mut(t).feed.leave(id, to)
        }
        for t in self.buses.iter_mut().filter(|t| t.feed.goes_to(id)) {
            Arc::make_mut(t).feed.leave(id, to)
        }
        true
    }
    /// Takes a group away: its members stand under the one it was in.
    pub fn remove_vca(&mut self, id: Id) -> bool {
        let Some(to) = self.vca(id).map(|v| v.vca) else { return false };
        self.vcas.retain(|v| v.id != id);
        for t in self.audio.iter_mut().filter(|t| t.feed.vca == id) {
            Arc::make_mut(t).feed.vca = to
        }
        for b in self.buses.iter_mut().filter(|b| b.feed.vca == id) {
            Arc::make_mut(b).feed.vca = to
        }
        self.vcas.iter_mut().filter(|v| v.vca == id).for_each(|v| v.vca = to);
        true
    }
}
/// Buses such that every one comes before those it feeds (indices into `buses`); None = a bus feeds itself.
pub fn bus_order(buses: &[BusRef]) -> Option<Vec<usize>> {
    let at = |id: Id| buses.iter().position(|b| b.id == id);
    let mut left: Vec<usize> = vec![0; buses.len()];
    for b in buses {
        b.feed.edges().filter_map(|e| at(e.1)).for_each(|d| left[d] += 1);
    }
    let mut out: Vec<usize> = Vec::with_capacity(buses.len());
    let mut open: Vec<usize> = (0..buses.len()).filter(|i| left[*i] == 0).rev().collect();
    while let Some(i) = open.pop() {
        out.push(i);
        for d in buses[i].feed.edges().filter_map(|e| at(e.1)) {
            left[d] -= 1;
            if left[d] == 0 {
                open.push(d);
            }
        }
    }
    (out.len() == buses.len()).then_some(out)
}
/// Would a connection from `from` to bus `to` close a circle?
pub fn closes_circle(s: &Sequence, from: Id, to: Id) -> bool {
    let (mut seen, mut todo) = (HashSet::new(), vec![to]);
    while let Some(id) = todo.pop() {
        if id == from {
            return true;
        }
        if seen.insert(id) {
            todo.extend(s.bus(id).into_iter().flat_map(|b| b.feed.edges()).map(|e| e.1).filter(|d| *d != 0));
        }
    }
    false
}

/// Which connections carry sound, with mute and solo of tracks, buses and groups taken into account.
#[derive(Clone, Debug, Default)]
pub struct Heard {
    /// (track or bus, send or 0) of every open connection.
    open: HashSet<(Id, Id)>,
    sounding: HashSet<Id>,
}
impl Heard {
    pub fn of(s: &Sequence) -> Heard {
        let muted = |own: bool, f: &Feed| own || f.layer_of != 0 || s.groups(f.vca).any(|v| v.muted);
        let solo = |own: bool, f: &Feed| f.layer_of == 0 && (own || s.groups(f.vca).any(|v| v.solo));
        let order = bus_order(&s.buses).unwrap_or_default();
        // a bus that is heard itself, and whether it or something behind it is soloed
        let (mut live, mut feeds): (HashSet<Id>, HashSet<Id>) = (HashSet::from([0]), HashSet::new());
        for b in order.iter().rev().map(|i| &s.buses[*i]) {
            if !muted(b.muted, &b.feed) && b.feed.edges().any(|e| live.contains(&e.1)) {
                live.insert(b.id);
            }
            if solo(b.solo, &b.feed) || b.feed.edges().any(|e| feeds.contains(&e.1)) {
                feeds.insert(b.id);
            }
        }
        // what carries soloed sound
        let mut carries: HashSet<Id> = s.audio.iter().filter(|t| solo(t.solo, &t.feed)).map(|t| t.id).collect();
        let mut reached: HashSet<Id> = HashSet::new();
        let reach = |r: &mut HashSet<Id>, f: &Feed| r.extend(f.edges().map(|e| e.1));
        s.audio.iter().filter(|t| carries.contains(&t.id)).for_each(|t| reach(&mut reached, &t.feed));
        for b in order.iter().map(|i| &s.buses[*i]) {
            if solo(b.solo, &b.feed) || reached.contains(&b.id) {
                carries.insert(b.id);
                reach(&mut reached, &b.feed);
            }
        }
        let any = s.audio.iter().any(|t| solo(t.solo, &t.feed)) || s.buses.iter().any(|b| solo(b.solo, &b.feed));
        let mut h = Heard::default();
        let strips = s.audio.iter().map(|t| (t.id, t.muted, &t.feed)).chain(s.buses.iter().map(|b| (b.id, b.muted, &b.feed)));
        for (id, own, f) in strips.filter(|x| !muted(x.1, x.2)) {
            let _ = own;
            for (send, to) in f.edges().filter(|e| live.contains(&e.1)) {
                if !any || carries.contains(&id) || feeds.contains(&to) {
                    h.open.insert((id, send));
                    h.sounding.insert(id);
                }
            }
        }
        h
    }
    /// Something of this track or bus reaches the main output.
    pub fn sounds(&self, id: Id) -> bool {
        self.sounding.contains(&id)
    }
    pub fn open(&self, id: Id, send: Id) -> bool {
        self.open.contains(&(id, send))
    }
}

/// What is wrong with the mixer of a timeline.
pub(crate) fn errors(s: &Sequence, next: Id) -> Vec<String> {
    let mut kept = vec![];
    for t in s.tracks() {
        if t.folder != 0 && s.folder(t.folder).is_none() {
            kept.push(format!("timeline {}: track {} is in a missing folder", s.id, t.id));
        }
        let of = t.feed.layer_of;
        if of != 0 && (t.kind != TrackKind::Audio || s.audio.iter().all(|x| x.id != of || x.feed.layer_of != 0)) {
            kept.push(format!("timeline {}: track {} is a layer of {of}, which is no track of sound of its own", s.id, t.id));
        }
    }
    if !kept.is_empty() {
        return kept;
    }
    if s.buses.is_empty() && s.vcas.is_empty() && s.linked.is_empty() && s.feeds().all(|f| *f.1 == Feed::default()) {
        return vec![];
    }
    let mut out = vec![];
    let known = |id: Id| id == 0 || s.buses.iter().any(|b| b.id == id);
    if s.buses.len() > MAX_BUSES {
        out.push(format!("timeline {}: more than {MAX_BUSES} buses", s.id));
        return out;
    }
    for (id, f) in s.feeds() {
        if !known(f.out) || f.sends.iter().any(|x| x.bus == 0 || !known(x.bus)) {
            out.push(format!("timeline {}: {id} goes to a missing bus", s.id));
        }
        if f.sends.len() > MAX_SENDS {
            out.push(format!("timeline {}: {id} has more than {MAX_SENDS} sends", s.id));
            continue;
        }
        if f.sends.iter().enumerate().any(|(i, x)| x.id == 0 || x.id >= next || f.sends[..i].iter().any(|y| y.id == x.id)) {
            out.push(format!("timeline {}: bad send id in {id}", s.id));
        }
        if f.vca != 0 && s.vca(f.vca).is_none() {
            out.push(format!("timeline {}: {id} is in a missing group", s.id));
        }
    }
    if bus_order(&s.buses).is_none() {
        out.push(format!("timeline {}: a bus feeds itself", s.id));
    }
    if s.vcas.len() > MAX_VCAS {
        out.push(format!("timeline {}: more than {MAX_VCAS} fader groups", s.id));
    }
    for v in &s.vcas {
        if v.vca != 0 && s.vca(v.vca).is_none() {
            out.push(format!("timeline {}: group {} is in a missing group", s.id, v.id));
        }
        if s.groups(v.vca).any(|x| x.id == v.id) {
            out.push(format!("timeline {}: group {} is in itself", s.id, v.id));
        }
    }
    out
}
/// Ids that `validate` counts.
pub(crate) fn ids(s: &Sequence) -> impl Iterator<Item = Id> + '_ {
    let linked = s.linked.iter().map(|l| l.id);
    s.buses.iter().map(|b| b.id).chain(s.vcas.iter().map(|v| v.id)).chain(s.feeds().flat_map(|f| f.1.sends.iter().map(|x| x.id))).chain(linked).chain(s.folders.iter().map(|f| f.id))
}
/// Every id of the mixer, effects of buses included.
pub(crate) fn all_ids(s: &Sequence) -> impl Iterator<Item = Id> + '_ {
    ids(s).chain(s.buses.iter().flat_map(|b| b.afx.iter().map(|e| e.id)))
}
/// Makes the mixer sound; `claim` gives an id that is nobody else's. Call when the tracks have their final ids.
pub(crate) fn repair(s: &mut Sequence, claim: &mut dyn FnMut(&mut Id)) {
    let mut folder = vec![];
    for f in &mut s.folders {
        let old = f.id;
        claim(&mut f.id);
        folder.push((old, f.id));
    }
    let home = |id: Id| folder.iter().find(|x: &&(Id, Id)| x.0 == id).map_or(0, |x| x.1);
    for t in s.tracks_mut().filter(|t| t.folder != 0) {
        Arc::make_mut(t).folder = home(t.folder);
    }
    // (where their tracks get their ids they are followed: `linked::follow`; a layer of nothing is a track that is not heard)
    let own: HashSet<Id> = s.audio.iter().filter(|t| t.feed.layer_of == 0).map(|t| t.id).collect();
    for t in s.audio.iter_mut().filter(|t| t.feed.layer_of != 0 && !own.contains(&t.feed.layer_of)) {
        let t = Arc::make_mut(t);
        (t.feed.layer_of, t.muted) = (0, true);
    }
    if s.buses.is_empty() && s.vcas.is_empty() && s.linked.is_empty() && s.feeds().all(|f| *f.1 == Feed::default()) {
        return;
    }
    s.buses.truncate(MAX_BUSES);
    s.vcas.truncate(MAX_VCAS);
    let (mut bus, mut vca) = (vec![], vec![]);
    for b in &mut s.buses {
        let b = Arc::make_mut(b);
        let old = b.id;
        claim(&mut b.id);
        bus.push((old, b.id));
    }
    for v in &mut s.vcas {
        let old = v.id;
        claim(&mut v.id);
        vca.push((old, v.id));
    }
    let to = |m: &[(Id, Id)], id: Id| m.iter().find(|x| x.0 == id).map(|x| x.1);
    for i in 0..s.vcas.len() {
        s.vcas[i].vca = to(&vca, s.vcas[i].vca).unwrap_or(0);
    }
    // a group that is in itself stands alone
    for i in 0..s.vcas.len() {
        if s.groups(s.vcas[i].vca).any(|x| x.id == s.vcas[i].id) {
            s.vcas[i].vca = 0
        }
    }
    for l in &mut s.linked {
        claim(&mut l.id);
        // (tracks are followed where they get their ids: `Linked::follow`)
        l.members.iter_mut().for_each(|m| *m = to(&bus, *m).unwrap_or(*m));
        l.tidy();
    }
    let mut fix = |f: &mut Feed| {
        f.out = to(&bus, f.out).unwrap_or(0);
        f.vca = to(&vca, f.vca).unwrap_or(0);
        f.sends.retain_mut(|x| to(&bus, x.bus).map(|b| x.bus = b).is_some());
        f.sends.truncate(MAX_SENDS);
        f.sends.iter_mut().for_each(|x| claim(&mut x.id));
    };
    for t in s.audio.iter_mut().filter(|t| t.feed != Feed::default()) {
        fix(&mut Arc::make_mut(t).feed)
    }
    for b in s.buses.iter_mut().filter(|b| b.feed != Feed::default()) {
        fix(&mut Arc::make_mut(b).feed)
    }
    // keep every connection that does not close a circle
    let feeds: Vec<Feed> = s.buses.iter().map(|b| b.feed.clone()).collect();
    if bus_order(&s.buses).is_none() {
        s.buses.iter_mut().for_each(|b| {
            let f = &mut Arc::make_mut(b).feed;
            f.out = 0;
            f.sends.clear();
        });
        for (i, f) in feeds.into_iter().enumerate() {
            let id = s.buses[i].id;
            if f.out != 0 && !closes_circle(s, id, f.out) {
                Arc::make_mut(&mut s.buses[i]).feed.out = f.out;
            }
            for x in f.sends {
                if !closes_circle(s, id, x.bus) {
                    Arc::make_mut(&mut s.buses[i]).feed.sends.push(x);
                }
            }
        }
    }
}
/// New ids for a copied mixer.
/// Gives the buses, sends and groups of a copied timeline the ids that `to` makes of theirs.
pub fn rename(s: &mut Sequence, to: &mut dyn FnMut(&mut Id)) {
    repair(s, to)
}
/// Folders without a track, and layers whose track is gone.
pub(crate) fn settle(s: &mut Sequence) {
    if !s.folders.is_empty() {
        let used: HashSet<Id> = s.tracks().map(|t| t.folder).collect();
        s.folders.retain(|f| used.contains(&f.id));
    }
    if s.audio.iter().any(|t| t.feed.layer_of != 0) {
        let own: HashSet<Id> = s.audio.iter().filter(|t| t.feed.layer_of == 0).map(|t| t.id).collect();
        for t in s.audio.iter_mut().filter(|t| t.feed.layer_of != 0 && !own.contains(&t.feed.layer_of)) {
            let t = Arc::make_mut(t);
            (t.feed.layer_of, t.muted) = (0, true);
        }
    }
}
pub(crate) fn fresh(p: &mut Project, s: &mut Sequence) {
    let mut new = |id: &mut Id| *id = p.new_id();
    repair(s, &mut new);
    for b in &mut s.buses {
        Arc::make_mut(b).afx.iter_mut().for_each(|e| new(&mut e.id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn bus(id: Id, out: Id, sends: &[Id]) -> BusRef {
        let sends = sends.iter().enumerate().map(|(i, b)| SendTo { id: id * 10 + i as Id, bus: *b, ..Default::default() }).collect();
        Arc::new(Bus { id, name: format!("b{id}"), feed: Feed { out, sends, ..Default::default() }, ..Default::default() })
    }
    fn track(id: Id, out: Id, sends: &[Id]) -> TrackRef {
        Arc::new(Track { id, kind: TrackKind::Audio, feed: bus(id, out, sends).feed.clone(), ..Default::default() })
    }
    fn set(s: &mut Sequence, id: Id, f: impl Fn(&mut bool, &mut bool)) {
        match s.bus_mut(id) {
            Some(b) => f(&mut b.muted, &mut b.solo),
            None => {
                let t = s.track_mut(id).unwrap();
                f(&mut t.muted, &mut t.solo)
            }
        }
    }
    #[test]
    fn order_and_circles() {
        let b = [bus(1, 2, &[]), bus(2, 0, &[3]), bus(3, 0, &[])];
        assert_eq!(bus_order(&b).unwrap(), [0, 1, 2]);
        let s = Sequence { buses: b.to_vec(), ..Default::default() };
        assert!(closes_circle(&s, 1, 1) && closes_circle(&s, 1, 3) == false && closes_circle(&s, 3, 1) && !closes_circle(&s, 3, 0));
        assert!(bus_order(&[bus(1, 2, &[]), bus(2, 1, &[])]).is_none());
        assert!(bus_order(&[bus(1, 0, &[1])]).is_none());
        // repair keeps the first of two connections
        let mut s = Sequence { buses: vec![bus(1, 2, &[]), bus(2, 1, &[])], ..Default::default() };
        repair(&mut s, &mut |_| {});
        assert_eq!((s.buses[0].feed.out, s.buses[1].feed.out), (2, 0));
        assert!(errors(&s, 100).is_empty());
    }
    #[test]
    fn solo_and_mute_follow_the_connections() {
        // 10 → bus 1 → main, send to the reverb 2; 11 → main, send to 2; 12 → main
        let mut s = Sequence {
            id: 5,
            audio: vec![track(10, 1, &[2]), track(11, 0, &[2]), track(12, 0, &[])],
            buses: vec![bus(1, 0, &[]), bus(2, 0, &[])],
            ..Default::default()
        };
        let open = |s: &Sequence| {
            let h = Heard::of(s);
            [(10, 0), (10, 100), (11, 0), (11, 110), (12, 0), (1, 0), (2, 0)].map(|(a, b)| h.open(a, b) as u8)
        };
        assert_eq!(open(&s), [1; 7]);
        // a soloed track keeps its bus and its reverb, and only its part of it
        set(&mut s, 10, |_, x| *x = true);
        assert_eq!(open(&s), [1, 1, 0, 0, 0, 1, 1]);
        set(&mut s, 10, |_, x| *x = false);
        // a soloed return: the sends to it and nothing else
        set(&mut s, 2, |_, x| *x = true);
        assert_eq!(open(&s), [0, 1, 0, 1, 0, 0, 1]);
        set(&mut s, 2, |_, x| *x = false);
        // a soloed submix
        set(&mut s, 1, |_, x| *x = true);
        assert_eq!(open(&s), [1, 0, 0, 0, 0, 1, 0]);
        set(&mut s, 1, |_, x| *x = false);
        // a muted submix silences what only goes there
        set(&mut s, 1, |m, _| *m = true);
        assert_eq!(open(&s), [0, 1, 1, 1, 1, 0, 1]);
        // a group mutes its members
        s.vcas.push(Vca { id: 9, muted: true, ..Default::default() });
        Arc::make_mut(&mut s.audio[1]).feed.vca = 9;
        assert_eq!(open(&s), [0, 1, 0, 0, 1, 0, 1]);
        s.vcas[0].muted = false;
        s.vcas[0].solo = true;
        assert!(Heard::of(&s).sounds(11) && !Heard::of(&s).sounds(12));
    }
    #[test]
    fn the_file_keeps_everything_and_nothing_more() {
        let mut s = Sequence { id: 5, audio: vec![track(10, 1, &[2]), track(11, 0, &[])], buses: vec![bus(1, 0, &[]), bus(2, 0, &[])], script: "line".into(), ..Default::default() };
        Arc::make_mut(&mut s.audio[0]).feed.format = ChannelFormat::Surround51;
        Arc::make_mut(&mut s.audio[0]).feed.auto = AutoMode::Latch;
        s.bus_mut(2).unwrap().feed.sends_only = true;
        s.vcas.push(Vca { id: 9, name: "g".into(), ..Default::default() });
        let v = serde_json::to_value(&s).unwrap();
        let back: Sequence = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(back, s);
        // a track without anything special writes nothing about it
        assert!(v["audio"][1].get("feed").is_none() && v["audio"][0]["feed"]["format"] == "surround51" && v["audio"][0]["feed"]["sends"][0]["bus"] == 2);
        // copies get ids of their own, with the same connections
        let mut p = Project { next_id: 500, ..Default::default() };
        let mut c = s.clone();
        fresh(&mut p, &mut c);
        assert!(all_ids(&c).all(|i| i >= 500) && c.audio[0].feed.out == c.buses[0].id && c.audio[0].feed.sends[0].bus == c.buses[1].id);
        assert!(errors(&c, p.next_id).is_empty());
    }
    #[test]
    fn removing_a_bus_keeps_its_tracks_audible() {
        let mut s = Sequence { audio: vec![track(10, 1, &[2]), track(11, 0, &[1])], buses: vec![bus(1, 2, &[]), bus(2, 0, &[])], ..Default::default() };
        assert!(s.remove_bus(1) && !s.remove_bus(1));
        assert_eq!((s.audio[0].feed.out, s.audio[1].feed.sends.len()), (2, 0));
        assert!(errors(&s, 1000).is_empty());
        Arc::make_mut(&mut s.audio[0]).feed.out = 77;
        assert_eq!(errors(&s, 1000).len(), 1);
    }
}
