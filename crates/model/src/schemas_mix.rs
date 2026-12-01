//! Parameters of sends and fader groups (`crate::mixing`).
use crate::params::{ParamDef, ParamSchema};
use crate::schemas::{f, on};

static SEND: [ParamDef; sp::COUNT] = [
    f("level", "Level", "电平", 0., [-100., 12.], [-60., 12.], "dB", "send"),
    f("pan", "Pan", "声像", 0., [-100., 100.], [-100., 100.], "", "send"),
    on("pre", "Pre Fader", "推子前", false, "send"),
    on("on", "On", "启用", true, "send"),
];
/// Indices of `send`.
pub mod sp {
    pub const LEVEL: usize = 0;
    pub const PAN: usize = 1;
    pub const PRE: usize = 2;
    pub const ON: usize = 3;
    pub const COUNT: usize = 4;
}
static VCA: [ParamDef; 1] = [f("volume", "Volume", "音量", 0., [-100., 12.], [-60., 12.], "dB", "fader")];
pub fn send() -> &'static ParamSchema {
    static S: ParamSchema = ParamSchema { id: "send", en: "Send", zh: "发送", category: "audio", defs: &SEND, flags: 0 };
    &S
}
pub fn vca() -> &'static ParamSchema {
    static S: ParamSchema = ParamSchema { id: "vca", en: "Fader group", zh: "推子编组", category: "audio", defs: &VCA, flags: 0 };
    &S
}
