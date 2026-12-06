// SPDX-License-Identifier: LGPL-2.1-or-later. After files of FFmpeg, see NOTICE.md.
use crate::tables::{CIDS, Cid};
use crate::{Chroma, Error, Info};

/// Largest picture side that is accepted.
const MAX_SIDE: u32 = 16384;

/// Header of one coding unit (a frame, or one field of an interlaced frame).
pub(crate) struct Header {
    pub cid: &'static Cid,
    pub width: u32,
    /// Of the whole picture.
    pub height: u32,
    pub header_width: u32,
    pub bits: u8,
    pub is_444: bool,
    pub is_420: bool,
    /// Macroblocks may be coded as YCbCr; without it 4:4:4 is RGB.
    pub act: bool,
    /// Two coding units, one for each field.
    pub fields: bool,
    /// This unit is the bottom field.
    pub bottom_field: bool,
    /// The lines were scanned as two fields, even if they are coded as one unit.
    pub interlaced: bool,
    /// Macroblocks choose between frame and field lines.
    pub mbaff: bool,
    /// Behind the video of every row of macroblocks lies its alpha; it is coded without loss; the colours were multiplied with it.
    pub alpha: bool,
    pub lossless_alpha: bool,
    pub premultiplied: bool,
    pub color_volume: u8,
    /// Macroblock rows the unit says it has.
    pub rows: usize,
    /// Where the macroblock data starts; the row table ends before.
    pub data_offset: usize,
}
fn be16(d: &[u8], i: usize) -> u32 {
    u16::from_be_bytes([d[i], d[i + 1]]) as u32
}
fn be32(d: &[u8], i: usize) -> u32 {
    be16(d, i) << 16 | be16(d, i + 2)
}

pub(crate) const ROW_TABLE: usize = 0x170;

impl Header {
    pub fn parse(d: &[u8]) -> Result<Header, Error> {
        if d.len() < 5 {
            return Err(Error::Truncated { need: ROW_TABLE, have: d.len() });
        }
        let size = be32(d, 0);
        let hr = d[4] == 3 && (0x280..=0x2170).contains(&size) && size & 3 == 0;
        // (4: HD with alpha, ST 2019-1:2016 amendment 1)
        if !hr && !(size == 0x280 && matches!(d[4], 1 | 2 | 4)) {
            return Err(Error::NotDnx);
        }
        if d.len() < ROW_TABLE {
            return Err(Error::Truncated { need: ROW_TABLE, have: d.len() });
        }
        let id = be32(d, 0x28);
        let cid = CIDS.iter().find(|c| c.cid == id).ok_or(Error::UnknownCid(id))?;
        let bits = match d[0x21] >> 5 {
            1 => 8,
            2 => 10,
            3 => 12,
            _ => return Err(Error::Invalid("bit depth")),
        };
        if cid.bits != bits && (cid.bits != 0 || bits == 8) {
            return Err(Error::Invalid("bit depth of this compression id"));
        }
        let is_444 = d[0x2c] & 0x40 != 0;
        if is_444 && bits == 8 {
            return Err(Error::Unsupported("8 bit 4:4:4"));
        }
        // (SSC of coding control B, SMPTE ST 2019-1:2016 7.2.5: 01b is 4:2:0, of header version 3 and more)
        let is_420 = d[4] >= 3 && d[0x2c] >> 5 & 3 == 1;
        let fields = d[5] & 2 != 0;
        if fields && (!cid.interlaced || is_420) {
            return Err(Error::Unsupported("interlaced pictures with this compression id"));
        }
        let (mut height, header_width) = (be16(d, 0x18), be16(d, 0x1a));
        let width = if cid.width != 0 { cid.width } else { header_width };
        let rows = be16(d, 0x16c) as usize;
        // a field unit states the lines of its field
        if fields && height.div_ceil(16) as usize == rows {
            height *= 2;
        }
        if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) || header_width == 0 {
            return Err(Error::Invalid("picture size"));
        }
        if rows == 0 || rows << u32::from(fields) > height.div_ceil(16) as usize {
            return Err(Error::Invalid("number of macroblock rows"));
        }
        let data_offset = if rows <= 68 {
            0x280
        } else if hr {
            ROW_TABLE + rows * 4
        } else {
            return Err(Error::Invalid("number of macroblock rows"));
        };
        Ok(Header {
            cid,
            width,
            height,
            header_width,
            bits,
            is_444,
            is_420,
            act: d[0x2c] & 1 != 0,
            fields,
            bottom_field: fields && d[5] & 1 != 0,
            interlaced: fields || d[0x22] & 4 != 0,
            mbaff: d[6] & 0x20 != 0,
            // (header versions 1 and 2 have none)
            alpha: d[4] >= 3 && d[7] & 1 != 0,
            lossless_alpha: d[4] >= 3 && d[7] & 3 == 3,
            premultiplied: d[4] >= 3 && d[7] & 5 == 5,
            color_volume: d[0x2c] >> 1 & 3,
            rows,
            data_offset,
        })
    }
    pub fn info(&self) -> Info {
        let (primaries, matrix) = match self.color_volume {
            0 => (1, 1),
            1 => (9, 9),
            2 => (9, 10),
            _ => (2, 2),
        };
        let chroma = match (self.is_444, self.act) {
            (false, _) if self.is_420 => Chroma::C420,
            (false, _) => Chroma::C422,
            (true, true) => Chroma::C444,
            (true, false) => Chroma::Rgb444,
        };
        Info {
            width: self.width,
            height: self.height,
            pixel_aspect: reduce(self.header_width, self.width),
            bits: self.bits,
            chroma,
            alpha: self.alpha,
            premultiplied: self.premultiplied,
            interlaced: self.interlaced,
            top_field_first: self.interlaced && !self.bottom_field,
            cid: self.cid.cid,
            profile: self.cid.name,
            primaries,
            matrix: if chroma == Chroma::Rgb444 { 0 } else { matrix },
        }
    }
}
fn reduce(a: u32, b: u32) -> (u32, u32) {
    let (mut x, mut y) = (a, b);
    while y != 0 {
        (x, y) = (y, x % y);
    }
    (a / x, b / x)
}
