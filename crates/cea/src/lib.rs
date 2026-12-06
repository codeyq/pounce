//! Closed captions of CEA-608 (line 21) and CEA-708 (DTVCC): their codes, what stands on the screen, the bytes of every frame, and how those lie in pictures
//! of H.264, HEVC and MPEG-2, in ancillary data and in Scenarist files.
//!
//! Line 21 is written from 47 CFR 15.119 (2007), which has its codes and what they do. Of CEA-708 47 CFR 15.122 (2007) has the styles, the colours and the
//! letters that have to be there.
#![forbid(unsafe_code)]
pub mod carry;
pub mod digital;
pub mod line21;
pub mod scc;
pub mod stream;

/// The colours of line 21, in the order of its codes (47 CFR 15.119(i), mid-row codes).
pub const COLOURS: [[u8; 3]; 7] = [[255, 255, 255], [0, 255, 0], [0, 0, 255], [0, 255, 255], [255, 0, 0], [255, 255, 0], [255, 0, 255]];
pub const ROWS: usize = 15;
pub const COLS: usize = 32;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    /// '\0': nothing is here.
    pub c: char,
    /// Of `COLOURS`.
    pub colour: u8,
    pub italic: bool,
    pub underline: bool,
}
impl Cell {
    pub const EMPTY: Cell = Cell { c: '\0', colour: 0, italic: false, underline: false };
    pub fn look(self) -> (u8, bool, bool) {
        (self.colour, self.italic, self.underline)
    }
    pub fn plain(c: char) -> Cell {
        Cell { c, ..Cell::EMPTY }
    }
    pub fn blank(self) -> bool {
        matches!(self.c, '\0' | ' ')
    }
}
/// A line of a caption: where it begins on the grid of 15 rows and 32 columns (from 0), and its letters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub row: usize,
    pub col: usize,
    pub cells: Vec<Cell>,
}
impl Row {
    pub fn text(&self) -> String {
        self.cells.iter().map(|c| if c.c == '\0' { ' ' } else { c.c }).collect()
    }
}
/// What is seen from a frame to another.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Caption {
    pub from: i64,
    pub to: i64,
    pub rows: Vec<Row>,
}
/// What of some captions could not be sent as it is said.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// Which caption comes how many frames late.
    pub late: Vec<(usize, i64)>,
    /// Captions for which there was no time at all.
    pub gone: Vec<usize>,
}
/// The letters that a caption of both kinds can have. (Accents that stand by themselves, and wide letters, have none.)
pub fn has(c: char) -> bool {
    line21::code(c).is_some()
}
