//! Residues (8): the spectrum under its floor.
use crate::Error;
use crate::bits::{Bits, End};
use crate::book::Book;

pub struct Residue {
    kind: u32,
    begin: usize,
    end: usize,
    part: usize,
    classes: usize,
    class_book: usize,
    books: Vec<[Option<usize>; 8]>,
}
impl Residue {
    /// 8.6.1.
    pub fn read(b: &mut Bits, books: &[Book]) -> Result<Residue, Error> {
        let kind = b.u(16)?;
        if kind > 2 {
            return Err(Error("a residue of another kind"));
        }
        let (begin, end, part, classes, class_book) = (b.u(24)? as usize, b.u(24)? as usize, b.u(24)? as usize + 1, b.u(6)? as usize + 1, b.u(8)? as usize);
        let mut cascade = vec![];
        for _ in 0..classes {
            let low = b.u(3)?;
            cascade.push(low | if b.flag()? { b.u(5)? << 3 } else { 0 });
        }
        let mut list = vec![[None; 8]; classes];
        for (c, l) in cascade.iter().zip(&mut list) {
            for (j, l) in l.iter_mut().enumerate().filter(|x| c >> x.0 & 1 == 1) {
                let k = b.u(8)? as usize;
                let book = books.get(k).filter(|x| x.has_vectors()).ok_or(Error("a residue of a book that it cannot be of"))?;
                if j < 8 && part % book.dims != 0 && kind != 0 || book.dims > part {
                    return Err(Error("a residue does not divide into its vectors"));
                }
                *l = Some(k);
            }
        }
        if books.get(class_book).is_none_or(|x| x.dims == 0) || begin > end {
            return Err(Error("a residue makes no sense"));
        }
        Ok(Residue { kind, begin, end, part, classes, class_book, books: list })
    }
    /// 8.6.2. `v`: a spectrum of each channel, zeros; those that are none are left alone. A packet that is over leaves the rest as it is.
    pub fn decode(&self, b: &mut Bits, books: &[Book], v: &mut [&mut [f32]], none: &[bool]) {
        if v.is_empty() || none.iter().all(|n| *n) {
            return;
        }
        if self.kind < 2 {
            let _ = self.run(b, books, v, none);
            return;
        }
        // all channels are one vector (8.6.5)
        let (ch, n) = (v.len(), v[0].len());
        let mut all = vec![0.0f32; ch * n];
        let _ = self.run(b, books, &mut [&mut all], &[false]);
        for (c, v) in v.iter_mut().enumerate() {
            for (o, x) in v.iter_mut().zip(all[c..].iter().step_by(ch)) {
                *o = *x;
            }
        }
    }
    fn run(&self, b: &mut Bits, books: &[Book], v: &mut [&mut [f32]], none: &[bool]) -> Result<(), End> {
        let n = v[0].len();
        let (begin, end) = (self.begin.min(n), self.end.min(n));
        let parts = (end - begin) / self.part;
        let class = &books[self.class_book];
        let mut of = vec![0u32; parts * v.len()];
        let mut temp = [0.0f32; 1 << 16];
        for pass in 0..8 {
            let mut at = 0;
            while at < parts {
                if pass == 0 {
                    for j in (0..v.len()).filter(|j| !none[*j]) {
                        let mut t = class.scalar(b)?;
                        for i in (0..class.dims).rev() {
                            if at + i < parts {
                                of[j * parts + at + i] = t % self.classes as u32;
                            }
                            t /= self.classes as u32;
                        }
                    }
                }
                for k in at..(at + class.dims).min(parts) {
                    for j in (0..v.len()).filter(|j| !none[*j]) {
                        let Some(book) = self.books[of[j * parts + k] as usize][pass].map(|b| &books[b]) else { continue };
                        let o = &mut v[j][begin + k * self.part..][..self.part];
                        let t = &mut temp[..book.dims];
                        if self.kind == 0 {
                            let step = self.part / book.dims;
                            for i in 0..step {
                                book.vector(b, t)?;
                                t.iter().enumerate().for_each(|(d, x)| o[i + d * step] += x);
                            }
                        } else {
                            for o in o.chunks_exact_mut(book.dims) {
                                book.vector(b, t)?;
                                o.iter_mut().zip(t.iter()).for_each(|(o, x)| *o += x);
                            }
                        }
                    }
                }
                at += class.dims;
            }
        }
        Ok(())
    }
}
