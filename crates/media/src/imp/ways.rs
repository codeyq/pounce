//! In which way the lines of a picture run (DPX, Cineon): what a file has first is not always what is shown on the left and on top.
use crate::Image;

/// How a file scans a picture: its lines are columns of what is shown; a line runs from its end (the right, or the bottom), the lines begin at the last one (the
/// bottom, or the right).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Way {
    pub columns: bool,
    pub ends_first: bool,
    pub last_first: bool,
}
impl Way {
    /// SMPTE ST 268:2014, table 2 (image orientation code: line direction, frame direction). What is reserved or not stated is the core set's 0.
    pub fn dpx(code: u16) -> Way {
        let [columns, ends_first, last_first] = match code {
            1 => [false, true, false],
            2 => [false, false, true],
            3 => [false, true, true],
            4 => [true, false, false],
            5 => [true, false, true],
            6 => [true, true, false],
            7 => [true, true, true],
            _ => [false; 3],
        };
        Way { columns, ends_first, last_first }
    }
    /// Kodak, Image File Format Proposal for Digital Pictures (Cineon 4.5), field 1.12 (line scan direction, page scan direction): the same words in another order.
    pub fn cineon(code: u8) -> Way {
        match code {
            1 => Way::dpx(2),
            2 => Way::dpx(1),
            c => Way::dpx(c as u16),
        }
    }
    /// The size that is shown, of lines and how many there are.
    pub fn shown(self, line: u32, lines: u32) -> (u32, u32) {
        if self.columns { (lines, line) } else { (line, lines) }
    }
    /// A picture as it is shown, of one whose lines are as they lie in the file.
    pub fn turn(self, img: Image) -> Image {
        if self == Way::default() {
            return img;
        }
        let (line, lines) = (img.w as usize, img.h as usize);
        let (w, h) = self.shown(img.w, img.h);
        let from = |n: usize, all: usize, turned: bool| if turned { all - 1 - n } else { n };
        let px = (0..h as usize)
            .flat_map(|y| (0..w as usize).map(move |x| if self.columns { (x, y) } else { (y, x) }))
            .map(|(l, p)| img.px[from(l, lines, self.last_first) * line + from(p, line, self.ends_first)])
            .collect();
        Image { w, h, px, ..img }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Two lines of three: what is shown of each code of the two tables, by hand.
    #[test]
    fn every_way() {
        let img = Image { w: 3, h: 2, px: (1..=6).map(|n| [n as f32; 4]).collect(), color_space: "cineon".into() };
        for (code, w, want) in [
            (0, 3, [1, 2, 3, 4, 5, 6]),
            (1, 3, [3, 2, 1, 6, 5, 4]),
            (2, 3, [4, 5, 6, 1, 2, 3]),
            (3, 3, [6, 5, 4, 3, 2, 1]),
            (4, 2, [1, 4, 2, 5, 3, 6]),
            (5, 2, [4, 1, 5, 2, 6, 3]),
            (6, 2, [3, 6, 2, 5, 1, 4]),
            (7, 2, [6, 3, 5, 2, 4, 1]),
            (8, 3, [1, 2, 3, 4, 5, 6]),
            (0xffff, 3, [1, 2, 3, 4, 5, 6]),
        ] {
            let o = Way::dpx(code).turn(img.clone());
            assert_eq!((o.w, o.px.iter().map(|p| p[0] as i32).collect::<Vec<_>>()), (w, want.to_vec()), "{code}");
            if code < 256 {
                let same = [0, 2, 1, 3, 4, 5, 6, 7, 8][code as usize];
                assert_eq!(Way::cineon(same), Way::dpx(code), "{code}");
            }
        }
    }
}
