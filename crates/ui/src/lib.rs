//! Pounce UI toolkit: macOS shell, GPU renderer, immediate-mode core and widgets. See docs/UI_TOOLKIT.md.
#![deny(unsafe_code)]

pub mod color;
pub mod core;
pub mod i18n;
pub mod presented;
pub mod render;
pub mod shell;
pub mod text;
pub mod theme;
pub mod turns;
pub mod widgets;

pub use color::{Color, rgb, rgba};

/// Everything a page needs.
pub mod prelude {
    pub use crate::color::{Color, rgb, rgba};
    pub use crate::core::layout::{Flex, Fr, Px};
    pub use crate::core::*;
    pub use crate::i18n::{Lang, pick, tr, trf};
    pub use crate::num;
    pub use crate::render::{Align, BoxStyle, Fill, ImageOpts, Radii, Sampling, Shader, Shadow, UiFrame};
    pub use crate::text::{Elide, Font};
    pub use crate::theme::*;
    pub use crate::widgets::*;
    pub use pn_base::{Rect, Vec2, rect, vec2};
}
