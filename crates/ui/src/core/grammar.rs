//! The interaction grammar (ui-spec chapter G) in one place. Every behaviour of the toolkit reads its thresholds and modifier meanings
//! from here, so the whole application changes together and no page can deviate.
use super::command::{CmdDef, cmd};
use super::input::Mods;
use pn_base::{Vec2, vec2};

// ---- G-39 constants
/// Pointer travel that turns a press into a drag (points).
pub const DRAG_THRESHOLD: f32 = 3.0;
/// A key held longer than this acts only while it is held (quasimode); shorter is a tap.
pub const HOLD: f32 = 0.25;
/// ⇧: careful.
pub const FINE: f32 = 0.1;
/// ⌘: values move about this much faster, landing on targets only.
pub const STEPPED: f32 = 10.0;
/// Shortest pointer travel between two targets of a stepped drag.
pub const STEP_TRAVEL: f32 = 4.0;
pub const SNAP_IN: f32 = 8.0;
pub const SNAP_OUT: f32 = 12.0;
/// Mouse wheel notch in points of panning, and its zoom factor.
pub const WHEEL_PAN: f32 = 48.0;
pub const WHEEL_ZOOM: f32 = 1.15;
/// Zoom step of ⌘= and ⌘-.
pub const KEY_ZOOM: f32 = 1.5;
/// Auto-scroll zone at the edges of scrollable areas during drags, and its speed range (points per second).
pub const AUTOSCROLL_EDGE: f32 = 24.0;
pub const AUTOSCROLL_MIN: f32 = 200.0;
pub const AUTOSCROLL_MAX: f32 = 1200.0;
/// So far towards an edge something is dragged that means to scroll there.
pub const AUTOSCROLL_TOWARDS: f32 = 12.0;
/// Closed containers under a drag open after this.
pub const SPRING_OPEN: f32 = 0.6;
pub const TOOLTIP: f64 = 0.5;
/// Number scrubbing: points for the whole slider range (G-42).
pub const SCRUB_RANGE: f32 = 400.0;
/// Smallest hit target, dense and normal (2.18).
pub const HIT_DENSE: f32 = 20.0;
/// The first travel of a drag that changes two things decides which one it changes, and how far the hand goes off that axis before it is free (G-20).
pub const KEEP_FROM: f32 = 4.0;
pub const KEEP_OFF: f32 = 12.0;

/// One axis of a drag that changes two things (a keyframe: time and value). Level first changes time, upright first value; off the kept axis by more
/// than 12 points both follow the hand, which is then the pointer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Keep {
    /// Level (time) or upright (value) is kept; None: nothing yet, or free.
    pub axis: Option<bool>,
    pub free: bool,
}
impl Keep {
    /// What of the motion since the press counts. `hand` is the motion of the hand, unslowed.
    pub fn step(&mut self, hand: Vec2) -> Vec2 {
        if self.free {
            return hand;
        }
        match self.axis {
            None if hand.len() < KEEP_FROM => return vec2(0.0, 0.0),
            None => self.axis = Some(hand.x.abs() >= hand.y.abs()),
            _ => {}
        }
        // (also in the first event: a quick hand is off both axes at once)
        match self.axis {
            Some(true) if hand.y.abs() > KEEP_OFF => (self.axis, self.free) = (None, true),
            Some(false) if hand.x.abs() > KEEP_OFF => (self.axis, self.free) = (None, true),
            _ => {}
        }
        match self.axis {
            Some(true) => vec2(hand.x, 0.0),
            Some(false) => vec2(0.0, hand.y),
            None => hand,
        }
    }
}

// ---- modifiers (G-20 to G-23)
/// ⇧ while dragging: ×0.1, one axis, no snapping.
pub fn careful(m: Mods) -> bool {
    m.shift()
}
/// ⌘ while dragging: lands only on targets (GT-7).
pub fn stepped(m: Mods) -> bool {
    m.cmd() && !m.shift()
}
/// ⌥ makes a new one: a copy of what is dragged, a point on a path, a copy of a value.
pub fn makes_copy(m: Mods) -> bool {
    m.alt()
}
/// Pinch and ⌘-scroll zoom at the pointer.
pub fn scroll_zooms(m: Mods) -> bool {
    m.cmd()
}
/// ⌥-scroll changes the size of the items of a surface.
pub fn scroll_sizes(m: Mods) -> bool {
    m.alt() && !m.cmd()
}
/// What a click does to a selection.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SelMode {
    Replace,
    /// ⌘: toggle one.
    Toggle,
    /// ⇧: extend from the anchor.
    Extend,
}
pub fn select_mode(m: Mods) -> SelMode {
    if m.cmd() {
        SelMode::Toggle
    } else if m.shift() {
        SelMode::Extend
    } else {
        SelMode::Replace
    }
}
/// Accumulates a two-dimensional drag: ⇧ slows it down to a tenth and keeps it on one axis; pressing or releasing it never jumps.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Travel {
    pub total: Vec2,
    since: Vec2,
    axis: Option<bool>,
}
impl Travel {
    pub fn add(&mut self, d: Vec2, m: Mods) {
        if !careful(m) {
            self.since = vec2(0.0, 0.0);
            self.axis = None;
            self.total = self.total + d;
            return;
        }
        self.since = self.since + d;
        if self.axis.is_none() && self.since.len() >= 2.0 {
            self.axis = Some(self.since.x.abs() >= self.since.y.abs());
        }
        match self.axis {
            Some(true) => self.total.x += d.x * FINE,
            Some(false) => self.total.y += d.y * FINE,
            None => {}
        }
    }
}

// ---- targets of stepped drags (GT-7)
/// Kind of value, deciding where ⌘ lands.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Steps {
    /// Multiples of the 1-2-5 step nearest to a twentieth of the slider range.
    Round(f32),
    /// 15°.
    Angle,
    /// 3 dB.
    Decibel,
    /// ISO third-octave centers.
    Frequency,
    /// 25 (pan, percent).
    Quarter,
    /// Every integer.
    Unit,
}
/// 1-2-5 step nearest to a twentieth of a range.
pub fn round_step(range: f32) -> f32 {
    let t = (range.abs() / 20.0).max(1e-9);
    let p = 10f32.powf(t.log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|k| k * p).min_by(|a, b| (a / t).ln().abs().total_cmp(&(b / t).ln().abs())).unwrap_or(p)
}
const THIRD_OCTAVES: [f32; 31] = [
    20.0, 25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0, 500.0, 630.0, 800.0, 1000.0, 1250.0, 1600.0,
    2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0, 8000.0, 10000.0, 12500.0, 16000.0, 20000.0,
];
impl Steps {
    /// Nearest target.
    pub fn land(self, v: f32) -> f32 {
        match self {
            Steps::Frequency => {
                THIRD_OCTAVES.into_iter().min_by(|a, b| (a / v.max(1e-3)).ln().abs().total_cmp(&(b / v.max(1e-3)).ln().abs())).unwrap_or(v)
            }
            s => {
                let k = s.size();
                (v / k).round() * k
            }
        }
    }
    /// Typical distance between targets.
    pub fn size(self) -> f32 {
        match self {
            Steps::Round(r) => round_step(r),
            Steps::Angle => 15.0,
            Steps::Decibel => 3.0,
            Steps::Quarter => 25.0,
            Steps::Unit | Steps::Frequency => 1.0,
        }
    }
}

// ---- commands the toolkit itself understands (ui-spec 7.2). The application registers the full list; these make the toolkit complete
// by itself (gallery, tests).
pub const CMDS: &[CmdDef] = &[
    cmd("selection.all", "Select all", "全选").key("cmd+a").icon("select_all"),
    cmd("selection.none", "Deselect", "取消选择").key("cmd+shift+a"),
    cmd("selection.up", "Cancel / one level up", "取消 / 上一级").key("esc"),
    cmd("selection.prev", "Previous", "上一个").key("up").icon("prev_edit").repeat(),
    cmd("selection.next", "Next", "下一个").key("down").icon("next_edit").repeat(),
    cmd("selection.first", "First", "第一个").key("cmd+up").icon("go_start"),
    cmd("selection.last", "Last", "最后一个").key("cmd+down").icon("go_end"),
    cmd("selection.extendPrev", "Extend to previous", "向前扩选").key("shift+up").repeat(),
    cmd("selection.extendNext", "Extend to next", "向后扩选").key("shift+down").repeat(),
    cmd("param.next", "Next parameter", "下一个参数").key("tab").icon("chevron_right").repeat(),
    cmd("param.prev", "Previous parameter", "上一个参数").key("shift+tab").icon("chevron_left").repeat(),
    cmd("object.edit", "Rename / edit value", "重命名 / 编辑值").key("enter").icon("rename"),
    cmd("object.open", "Open", "打开").key("cmd+enter").icon("viewer_single"),
    cmd("object.remove", "Remove", "移除").key("backspace, delete").icon("trash"),
    cmd("object.removeClose", "Remove and close", "移除并闭合").key("shift+backspace, shift+delete").icon("extract"),
    cmd("object.enable", "Enable / disable", "启用 / 停用").key("d").icon("power"),
    cmd("object.solo", "Solo", "独奏").key("s").icon("solo"),
    cmd("object.reset", "Reset", "重置").key("r").icon("reset"),
    cmd("object.cut", "Cut", "剪切").key("cmd+x").icon("cut"),
    cmd("object.copy", "Copy", "拷贝").key("cmd+c").icon("copy"),
    cmd("object.paste", "Paste", "粘贴").key("cmd+v").icon("paste"),
    cmd("object.pasteInsert", "Paste insert", "插入粘贴").key("shift+cmd+v").icon("paste"),
    cmd("object.pasteOnto", "Paste onto", "粘贴到所选").key("cmd+alt+v").icon("paste"),
    cmd("object.duplicate", "Duplicate", "复制一份").key("cmd+d").icon("duplicate"),
    cmd("object.nudgeBack", "Nudge back", "微移向后").key("[").icon("step_back").repeat(),
    cmd("object.nudgeForward", "Nudge forward", "微移向前").key("]").icon("step_forward").repeat(),
    cmd("object.nudgeBackFine", "Nudge back, careful", "精细后移").key("shift+[").repeat(),
    cmd("object.nudgeForwardFine", "Nudge forward, careful", "精细前移").key("shift+]").repeat(),
    cmd("object.nudgeBackStepped", "Nudge back, stepped", "步进后移").key("cmd+[").repeat(),
    cmd("object.nudgeForwardStepped", "Nudge forward, stepped", "步进前移").key("cmd+]").repeat(),
    cmd("menu.subject", "Menu of the subject", "主体的菜单").key("ctrl+enter").icon("list_view"),
    cmd("object.why", "Why", "为什么").key("cmd+shift+/").icon("info"),
    cmd("object.address", "Copy address", "拷贝地址").key("cmd+alt+c").icon("mcp"),
    cmd("keyframe.set", "Set keyframe", "设定关键帧").key("a").icon("keyframe_add"),
    cmd("keyframe.next", "Next keyframe", "下一个关键帧").key("shift+a").icon("keyframe_next"),
    cmd("keyframe.prev", "Previous keyframe", "上一个关键帧").key("alt+a").icon("keyframe_prev"),
    cmd("view.fit", "Zoom to fit", "适合窗口").key("z").icon("zoom_fit").hold(),
    cmd("view.actual", "Actual size", "实际大小").key("alt+z").icon("zoom_actual"),
    cmd("view.zoomIn", "Zoom in", "放大").key("cmd+=").icon("zoom").repeat(),
    cmd("view.zoomOut", "Zoom out", "缩小").key("cmd+-").icon("zoom_out").repeat(),
    cmd("app.palette", "Command palette", "命令面板").key("cmd+k").icon("command"),
];
/// The object verbs of GT-3 in menu order: every context menu starts with them (G-24).
pub const VERBS: &[&str] = &[
    "object.remove",
    "object.removeClose",
    "object.enable",
    "object.reset",
    "object.edit",
    "object.copy",
    "object.paste",
    "object.pasteOnto",
    "object.duplicate",
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steps_land_on_round_numbers() {
        assert_eq!(round_step(100.0), 5.0);
        assert_eq!(round_step(2.0), 0.1);
        assert_eq!(round_step(7680.0), 500.0);
        assert_eq!(Steps::Round(100.0).land(43.2), 45.0);
        assert_eq!(Steps::Angle.land(22.0), 15.0);
        assert_eq!(Steps::Decibel.land(-7.0), -6.0);
        assert_eq!(Steps::Frequency.land(1100.0), 1000.0);
        assert_eq!(Steps::Quarter.land(-40.0), -50.0);
    }
    #[test]
    fn careful_travel_never_jumps() {
        let mut t = Travel::default();
        t.add(vec2(10.0, 4.0), Mods::NONE);
        let before = t.total;
        // Pressing shift alone changes nothing; then x moves at a tenth and y stays.
        t.add(vec2(0.0, 0.0), Mods::SHIFT);
        assert_eq!(t.total, before);
        for _ in 0..10 {
            t.add(vec2(3.0, 1.0), Mods::SHIFT);
        }
        assert_eq!(t.total.y, before.y);
        assert!((t.total.x - before.x - 3.0).abs() < 0.2);
        let mid = t.total;
        t.add(vec2(0.0, 0.0), Mods::NONE);
        assert_eq!(t.total, mid);
    }
}
