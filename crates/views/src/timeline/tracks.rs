//! How tracks are shown: height, display mode, automation lanes. View state (7.6): remembered per project, never in the history.
use super::geom::{AUTO_H, GAP, H_MAX, H_MIN, HEIGHTS};
use super::prelude::*;
use pn_model::schemas::ta;

/// Pictures on video clips.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Pictures {
    #[default]
    Strip,
    HeadTail,
    Head,
    Off,
}
/// Waveform on audio clips.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Wave {
    #[default]
    Full,
    Small,
    Off,
    /// Its spectrogram instead.
    Spectrum,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Display {
    pub pictures: Pictures,
    pub wave: Wave,
    /// Waveform around a centre line.
    pub mirrored: bool,
    /// Automation and keyframe lanes are shown.
    pub lanes: bool,
    /// Layers of the track are as high as other tracks; else they are thin lanes.
    pub layers: bool,
}
impl Display {
    fn pack(self) -> f32 {
        (self.pictures as u8 as f32) + (self.wave as u8 as f32) * 4.0 + self.mirrored as u8 as f32 * 16.0 + self.lanes as u8 as f32 * 32.0 + self.layers as u8 as f32 * 64.0
    }
    fn unpack(v: f32) -> Display {
        let v = v as u8;
        Display {
            pictures: [Pictures::Strip, Pictures::HeadTail, Pictures::Head, Pictures::Off][(v & 3) as usize],
            wave: [Wave::Full, Wave::Small, Wave::Off, Wave::Spectrum][(v >> 2 & 3) as usize],
            mirrored: v & 16 != 0,
            lanes: v & 32 != 0,
            layers: v & 64 != 0,
        }
    }
}
#[derive(Copy, Clone, Debug, Default)]
struct View {
    height: Option<f32>,
    /// Height in the project when the view's own was set: a later change there (an agent, undo) wins.
    model: f32,
    display: Display,
}
#[derive(Default)]
pub struct TrackViews {
    /// Highest track where the panel is low and shows everything (Deliver); 0 = as they are.
    pub cap: f32,
    project: String,
    map: HashMap<Id, View>,
    /// Lanes that the mixer asked for: parameters of the track's table.
    extra: HashMap<Id, Vec<usize>>,
    /// Heights of the drawers with keyframe rows (6.14), kept apart from the heights of the tracks.
    pub rows: HashMap<Id, f32>,
    /// How far the rows of a drawer that does not hold all are scrolled.
    pub row_scroll: HashMap<Id, f32>,
    /// Tracks whose clips have keyframes.
    pub keyed: HashSet<Id>,
    /// Thin lanes: tracks in closed folders, and layers that are not shown.
    thin: HashSet<Id>,
}
pub fn default_height(k: TrackKind) -> f32 {
    if k == TrackKind::Subtitle { 36.0 } else { 56.0 }
}
impl TrackViews {
    /// Follows the open project.
    pub fn sync(&mut self, ui: &Ui, p: &Project) {
        let key: String = p.uuid.chars().take(12).collect();
        if self.project == key {
            return;
        }
        self.map.clear();
        let prefix = format!("track/{key}/");
        for k in ui.persist.keys().filter(|k| k.starts_with(&prefix)) {
            if let (Ok(id), Some(v)) = (k[prefix.len()..].parse::<Id>(), ui.persist.floats(k)) {
                if let [h, model, d] = v[..] {
                    self.map.insert(id, View { height: (h > 0.0).then_some(h), model, display: Display::unpack(d) });
                }
            }
        }
        self.project = key;
    }
    /// Which tracks are thin lanes now.
    pub fn fold(&mut self, s: &Sequence) {
        self.thin.clear();
        if !s.folders.is_empty() {
            self.thin.extend(s.tracks().filter(|t| t.folder != 0 && s.folder(t.folder).is_some_and(|f| f.closed)).map(|t| t.id));
        }
        for t in s.audio.iter().filter(|t| t.feed.layer_of != 0) {
            if s.track(t.feed.layer_of).is_none_or(|of| !self.display(of).layers) {
                self.thin.insert(t.id);
            }
        }
    }
    fn view(&self, t: &Track) -> View {
        let v = self.map.get(&t.id).copied().unwrap_or(View { height: None, model: t.height, display: Display::default() });
        if v.model != t.height { View { height: None, model: t.height, ..v } } else { v }
    }
    pub fn height(&self, t: &Track) -> f32 {
        if self.thin.contains(&t.id) {
            return H_MIN;
        }
        let own = if t.height > 0.0 { t.height } else { default_height(t.kind) };
        let h = self.view(t).height.unwrap_or(own).clamp(H_MIN, H_MAX);
        if self.cap > 0.0 { h.min(self.cap) } else { h }
    }
    /// Height with separators and automation lanes.
    pub fn pitch(&self, t: &Track) -> f32 {
        self.height(t) + GAP + self.auto_count(t) as f32 * (AUTO_H + GAP) + super::keyrows::KeyRows::pitch(self.drawer(t))
    }
    /// Height of the drawer under a track.
    pub fn drawer(&self, t: &Track) -> f32 {
        if self.cap > 0.0 || self.thin.contains(&t.id) { 0.0 } else { self.rows.get(&t.id).copied().unwrap_or(0.0) }
    }
    pub fn display(&self, t: &Track) -> Display {
        self.view(t).display
    }
    fn auto_count(&self, t: &Track) -> usize {
        if t.kind == TrackKind::Audio && !self.thin.contains(&t.id) && (self.display(t).lanes || self.extra.contains_key(&t.id)) { self.auto(t).len() } else { 0 }
    }
    /// Lanes that were asked for elsewhere.
    pub fn asked(&mut self, shown: &HashMap<Id, Vec<&'static str>>) {
        let s = schemas::track_audio();
        self.extra.retain(|k, _| shown.contains_key(k));
        for (k, v) in shown {
            let l: Vec<usize> = v.iter().filter_map(|p| s.find(p)).collect();
            if l.is_empty() { self.extra.remove(k) } else { self.extra.insert(*k, l) };
        }
    }
    /// Parameters of the track's table shown as automation lanes: volume, everything that moves, and what was asked for.
    pub fn auto(&self, t: &Track) -> Vec<usize> {
        if t.kind != TrackKind::Audio {
            return vec![];
        }
        let s = schemas::track_audio();
        let extra = self.extra.get(&t.id);
        let lanes = self.display(t).lanes;
        let mut v: Vec<usize> =
            (0..s.defs.len()).filter(|i| lanes && (*i == ta::VOLUME || t.audio.animated(s.defs[*i].id)) || extra.is_some_and(|e| e.contains(i))).collect();
        v.sort_by_key(|i| *i != ta::VOLUME);
        v.truncate(8);
        v
    }
    fn put(&mut self, ui: &mut Ui, t: &Track, f: impl FnOnce(&mut View)) {
        let mut v = self.view(t);
        f(&mut v);
        self.map.insert(t.id, v);
        ui.persist.set_floats(&format!("track/{}/{}", self.project, t.id), &[v.height.unwrap_or(0.0), v.model, v.display.pack()]);
        ui.relayout();
    }
    pub fn set_height(&mut self, ui: &mut Ui, t: &Track, h: f32) {
        self.put(ui, t, |v| v.height = Some(h.clamp(H_MIN, H_MAX).round()));
    }
    /// The height that the person gave it; None: as high as it comes.
    pub fn own_height_of(&self, t: &Track) -> Option<f32> {
        self.view(t).height
    }
    /// As high as it comes.
    pub fn own_height(&mut self, ui: &mut Ui, t: &Track) {
        self.put(ui, t, |v| v.height = None);
    }
    pub fn reset(&mut self, ui: &mut Ui, t: &Track) {
        self.put(ui, t, |v| *v = View { model: t.height, ..Default::default() });
    }
    pub fn set_display(&mut self, ui: &mut Ui, t: &Track, f: impl FnOnce(&mut Display)) {
        self.put(ui, t, |v| f(&mut v.display));
    }
    /// The next preset in a direction.
    pub fn step(h: f32, up: bool) -> f32 {
        if up { HEIGHTS.into_iter().find(|x| *x > h + 0.5).unwrap_or(H_MAX) } else { HEIGHTS.into_iter().rev().find(|x| *x < h - 0.5).unwrap_or(H_MIN) }
    }
    /// The preset closest to a height.
    pub fn nearest(h: f32) -> f32 {
        HEIGHTS.into_iter().min_by(|a, b| (a - h).abs().total_cmp(&(b - h).abs())).unwrap_or(56.0)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_round_trip() {
        for p in [Pictures::Strip, Pictures::HeadTail, Pictures::Head, Pictures::Off] {
            for w in [Wave::Full, Wave::Small, Wave::Off, Wave::Spectrum] {
                for (mirrored, lanes) in [(false, false), (true, false), (false, true), (true, true)] {
                    let d = Display { pictures: p, wave: w, mirrored, lanes, layers: lanes != mirrored };
                    assert_eq!(Display::unpack(d.pack()), d);
                }
            }
        }
        assert_eq!((TrackViews::step(56.0, true), TrackViews::step(56.0, false), TrackViews::step(128.0, true)), (84.0, 36.0, 240.0));
        assert_eq!(TrackViews::nearest(60.0), 56.0);
    }
}
