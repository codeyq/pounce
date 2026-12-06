//! The one parameter component (G-41 to G-52): every numeric, vector, color, choice, bool and text value of the application is shown and
//! edited through it, in the same order (modified dot, label, editor, number, unit, link glyph, keyframe cluster) and with the same gestures.
mod cols;
mod desc;
mod editors;
mod grid;
mod number;
mod parts;
mod row;

pub(crate) use cols::ColsRec;
pub use cols::RowGrid;
pub use desc::*;
pub use grid::*;
pub(crate) use number::*;
pub use row::*;
