//! What the viewer shows and how (G-09: it belongs to the viewer, not to a page). Lives in the session, so that commands, agents and other
//! panels (browser: reference; timeline: trim frames, skimmer; tracker: points) read and set the same.
use crate::session::Axis;
use pn_base::*;
use pn_render::viewer::{Channel, FalseColor, Peaking};
use pn_ui::prelude::WipeGeom;
use serde::{Deserialize, Serialize};

/// What the target is compared with (`C`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reference {
    /// The same frame without grades and effects.
    #[default]
    Ungraded,
    Still(Id),
    /// Version of the target clip.
    Version(u32),
    /// The same frame without the subject's node.
    Node,
}
/// Several pictures beside each other instead of the one.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tiles {
    #[default]
    Off,
    /// What the target is compared with (`with`).
    Compare,
    /// A picture of every clip that the filter of Shots keeps.
    Lightbox,
    /// Photos of an album where they were taken.
    Map,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wipe {
    #[default]
    Vertical,
    Horizontal,
    Diagonal,
    Mix,
    Difference,
    SideBySide,
    Grid,
}
impl Wipe {
    pub const ALL: [Wipe; 7] = [Wipe::Vertical, Wipe::Horizontal, Wipe::Diagonal, Wipe::Mix, Wipe::Difference, Wipe::SideBySide, Wipe::Grid];
    pub fn icon(self) -> &'static str {
        ["wipe", "wipe_h", "wipe_diag", "contrast", "difference", "side_by_side", "split_screen"][self as usize]
    }
    /// (key of the string table)
    pub fn key(self) -> &'static str {
        ["viewer.wipe_v", "viewer.wipe_h", "viewer.wipe_d", "viewer.wipe_mix", "viewer.wipe_diff", "viewer.wipe_side", "viewer.wipe_grid"][self as usize]
    }
    /// A line divides the picture.
    pub fn line(self) -> bool {
        matches!(self, Wipe::Vertical | Wipe::Horizontal | Wipe::Diagonal)
    }
    /// Angle of the line when the style is chosen.
    pub fn angle(self) -> f32 {
        match self {
            Wipe::Horizontal => 90.0,
            Wipe::Diagonal => 45.0,
            _ => 0.0,
        }
    }
}
/// Which safe areas `viewer.safe` draws.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Safe {
    /// Action 93 %, title 90 % (SMPTE ST 2046-1).
    #[default]
    Broadcast,
    /// Action 90 %, title 80 %.
    Legacy,
    /// Parts of a vertical frame that short-video apps leave free.
    Social,
    /// 4:3 protection.
    CenterCut,
}
/// What `viewer.guides` draws.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Guides {
    pub aspect: Option<f32>,
    /// Opacity of the mask outside the aspect: 0, 0.5, 0.75, 1.
    pub mask: f32,
    pub thirds: bool,
    pub grid: bool,
    pub diagonals: bool,
    pub center: bool,
}
impl Default for Guides {
    fn default() -> Self {
        Guides { aspect: None, mask: 0.5, thirds: true, grid: false, diagonals: false, center: true }
    }
}
/// Style of the key view (`H`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyStyle {
    /// Outside the key luminance only, darkened.
    #[default]
    Highlight,
    BlackWhite,
    /// Key on the left, picture on the right.
    Split,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GamutLimit {
    /// The output's own.
    #[default]
    Output,
    Rec709,
    P3,
}
/// What the warning of limits marks.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    /// A channel outside of what the output can have.
    pub illegal: bool,
    pub crushed: bool,
    pub clipped: bool,
}
impl Default for Limits {
    fn default() -> Self {
        Limits { illegal: true, crushed: true, clipped: true }
    }
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Surround {
    Black,
    #[default]
    Dim,
    Grey10,
    Grey18,
    /// Two greys in squares.
    Checker,
}
/// Playback resolution: how much of the visible size is rendered while playing.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    /// Chosen by load.
    #[default]
    Auto,
    Full,
    Half,
    Quarter,
}
impl Resolution {
    pub const ALL: [Resolution; 4] = [Resolution::Auto, Resolution::Full, Resolution::Half, Resolution::Quarter];
    pub fn divisor(self) -> Option<u32> {
        [None, Some(1), Some(2), Some(4)][self as usize]
    }
}
/// What a tracker is following, in fractions of the frame; the tracker sets it while it runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackDots {
    /// Window that is being tracked; it has no handles until the run is over.
    pub window: pn_base::Id,
    /// The region as it lies in the frame that was tracked last, closed.
    pub outline: Vec<Vec2>,
    /// False: lost, or not part of the motion.
    pub points: Vec<(Vec2, bool)>,
    /// Pattern and search box (centre, half sizes) of a point track.
    pub boxes: Vec<(Vec2, Vec2, Vec2)>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub reference: Reference,
    pub wipe: Wipe,
    /// Middle of the wipe line and its angle.
    pub line: WipeLine,
    /// 0 = target, 1 = reference.
    pub mix: f32,
    #[serde(skip)]
    pub nodes: super::nodes::NodeViews,
    #[serde(skip)]
    pub tiles: Tiles,
    pub with: pn_commands::tiles::With,
    /// Photos of an album that are beside each other, in their order.
    #[serde(skip)]
    pub beside: Vec<Id>,
    /// A photo is looked at as it will be elsewhere, and where that is: a colour space, or the file of a printer's profile.
    #[serde(skip)]
    pub proofed: bool,
    pub proof: String,
    /// Parts of one picture instead of a grid.
    pub parts: bool,
    /// Which frame of a clip the lightbox shows: first, middle, last.
    pub lightbox_at: u8,
    pub channel: Channel,
    pub safe: Safe,
    pub guides: Guides,
    pub false_color: FalseColor,
    pub peaking: Peaking,
    pub zebra_high: Option<f32>,
    /// Centre and half width.
    pub zebra_mid: Option<[f32; 2]>,
    pub gamut: GamutLimit,
    pub limits: Limits,
    pub key: KeyStyle,
    /// The output of the node that is the subject, instead of the whole grade.
    #[serde(skip)]
    pub node: bool,
    pub surround: Surround,
    pub resolution: Resolution,
    /// Readout under the pointer; pixels on every side of it that are averaged with it; what is read.
    pub probe: bool,
    pub probe_radius: u32,
    pub probe_side: Side,
    /// Divisor in use while playing (1, 2, 4).
    #[serde(skip)]
    pub divisor: u32,
    /// The picture is not final (G-79).
    #[serde(skip)]
    pub draft: bool,
    /// Passes for which the picture has every pixel of the timeline, however small it is shown (the scopes measure them).
    #[serde(skip)]
    pub fine: u32,
    /// Why playback has fewer pixels: what it came to at full size.
    #[serde(skip)]
    pub reached: Option<pn_engine::adaptive::Reached>,
    /// The picture was kept on disk.
    #[serde(skip)]
    pub kept: bool,
    #[serde(skip)]
    pub track: TrackDots,
    /// A title being typed in the picture.
    #[serde(skip)]
    pub text: Option<super::text::Typing>,
    /// Characters of a title that were selected in the picture: what the Inspector's characters section styles.
    #[serde(skip)]
    pub chars: Option<super::text::Chars>,
    /// Where the caret stood last in a title.
    #[serde(skip)]
    pub caret: Option<crate::verbs::title::Caret>,
    /// Copied characters with their looks.
    #[serde(skip)]
    pub copied: Option<(String, Vec<pn_model::TextRun>)>,
    /// `play.around`: where the playhead returns, the axis, and the last frame of the stretch.
    #[serde(skip)]
    pub around: Option<(Time, Axis, Time)>,
    /// An outline that is being drawn.
    #[serde(skip)]
    pub pen: Option<super::controls::pen::Drawing>,
    /// A shape that is being drawn on a marker.
    #[serde(skip)]
    pub annotate: Option<super::annotate::Making>,
    /// Every recording of the moment beside each other.
    #[serde(skip)]
    pub synced: bool,
    /// A guide that is being dragged.
    #[serde(skip)]
    pub guide: Option<super::rulers::Drag>,
    /// Rulers count in hundredths of the frame, else in its pixels.
    pub ruler_percent: bool,
    /// Cells of a page of the angle grid: 0 (as many as there are angles, up to 25), 2, 4, 9, 16 or 25.
    pub grid: u8,
    #[serde(skip)]
    pub grid_page: u32,
    /// The whole display shows the grid.
    #[serde(skip)]
    pub grid_full: bool,
    /// `play.loopEdit`: the edit that is played around, where it was when that began or began again, and whether looping was on before.
    #[serde(skip)]
    pub edit_loop: Option<(Id, crate::objects::Edge, Time, bool)>,
}
/// What the readout reads: the picture that is shown, or the recording under it in the camera's own code values.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    #[default]
    Output,
    Source,
}
/// Serializable twin of the toolkit's wipe geometry.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WipeLine {
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    /// How far to both sides one picture becomes the other, as a share of the picture's height.
    #[serde(default)]
    pub soft: f32,
}
impl Default for WipeLine {
    fn default() -> Self {
        WipeLine { x: 0.5, y: 0.5, angle: 0.0, soft: 0.0 }
    }
}
impl From<WipeLine> for WipeGeom {
    fn from(l: WipeLine) -> Self {
        WipeGeom { pos: vec2(l.x, l.y), angle: l.angle, soft: l.soft }
    }
}
impl From<WipeGeom> for WipeLine {
    fn from(g: WipeGeom) -> Self {
        WipeLine { x: g.pos.x, y: g.pos.y, angle: g.angle, soft: g.soft }
    }
}
impl Default for State {
    fn default() -> Self {
        State {
            fine: 0,
            annotate: None,
            synced: false,
            guide: None,
            ruler_percent: false,
            reference: Reference::default(),
            wipe: Wipe::default(),
            line: WipeLine::default(),
            mix: 0.5,
            nodes: Default::default(),
            tiles: Tiles::default(),
            with: Default::default(),
            beside: vec![],
            proofed: false,
            proof: "srgb".into(),
            parts: false,
            lightbox_at: 1,
            channel: Channel::default(),
            safe: Safe::default(),
            guides: Guides::default(),
            false_color: FalseColor::default(),
            peaking: Peaking::default(),
            zebra_high: Some(0.95),
            zebra_mid: None,
            gamut: GamutLimit::default(),
            limits: Limits::default(),
            key: KeyStyle::default(),
            node: false,
            surround: Surround::default(),
            resolution: Resolution::default(),
            probe: false,
            probe_radius: 0,
            probe_side: Side::default(),
            divisor: 1,
            draft: false,
            reached: None,
            kept: false,
            track: TrackDots::default(),
            chars: None,
            caret: None,
            copied: None,
            text: None,
            around: None,
            pen: None,
            grid: 0,
            grid_page: 0,
            grid_full: false,
            edit_loop: None,
        }
    }
}
impl State {
    /// Of the readout, when it is on.
    pub fn readout_radius(&self) -> u32 {
        if self.probe { self.probe_radius.min(pn_commands::tools::pixel::RADIUS) } else { 0 }
    }
    /// Shown or not; what else fills the viewer goes.
    pub fn toggle_tiles(&mut self, t: Tiles) {
        self.tiles = if self.tiles == t { Tiles::Off } else { t };
    }
    pub fn set_wipe(&mut self, w: Wipe) {
        self.wipe = w;
        self.line.angle = w.angle();
    }
    /// `R` on the line: back to the middle.
    pub fn center_line(&mut self) {
        self.line = WipeLine { angle: self.wipe.angle(), ..Default::default() };
    }
    pub fn next_wipe(&mut self) {
        let i = Wipe::ALL.iter().position(|w| *w == self.wipe).unwrap_or(0);
        self.set_wipe(Wipe::ALL[(i + 1) % Wipe::ALL.len()]);
    }
}
