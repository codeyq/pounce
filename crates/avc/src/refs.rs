//! Reference pictures: their order of showing (8.2.1), the lists of a slice (8.2.4), what is kept (8.2.5).
use crate::head::{Head, Sps, Type};
use crate::mb::Motion;
use std::sync::Arc;

/// Planes of a whole frame, and what moved in it.
pub struct Frame {
    pub planes: Arc<[Vec<u16>; 3]>,
    /// Of both fields, or of the frame.
    pub motion: Arc<Vec<Motion>>,
    /// The fields were coded apart.
    pub apart: bool,
    pub mixed: bool,
    pub poc: [i32; 2],
    /// Told apart from every other frame.
    pub id: u32,
}
impl Frame {
    /// What it takes.
    pub fn bytes(&self) -> usize {
        self.planes.iter().map(|p| p.len() * 2).sum::<usize>() + self.motion.len() * size_of::<Motion>()
    }
}
/// A picture that is referred to: a frame (3) or a field of one (1 the upper, 2 the lower).
#[derive(Clone)]
pub struct Ref {
    pub frame: Arc<Frame>,
    pub parity: u8,
    pub long: bool,
    /// Of the frame, or of the field.
    pub poc: i32,
}
impl Ref {
    /// What is the same picture.
    pub fn key(&self) -> i32 {
        (self.frame.id as i32) << 2 | self.parity as i32
    }
    /// A field of the frame.
    pub fn field(&self, parity: u8) -> Ref {
        Ref { parity, poc: self.frame.poc[parity as usize - 1], ..self.clone() }
    }
}
/// What is kept of a frame.
#[derive(Clone)]
struct Kept {
    frame: Arc<Frame>,
    num: u32,
    wrap: i32,
    /// Fields (bits 1 and 2) that are for short and for long use, those that are there.
    short: u8,
    long: u8,
    there: u8,
    long_idx: u32,
}
#[derive(Default)]
pub struct Dpb {
    kept: Vec<Kept>,
    prev_num: u32,
    prev_num_offset: i32,
    prev_poc_msb: i32,
    prev_poc_lsb: i32,
    /// The picture before was one whose numbers began anew (memory management 5), a lower field.
    cleared: Option<bool>,
    max_long: Option<u32>,
    ids: u32,
    /// A frame went that the stream would have kept: no level keeps so many.
    pub short: bool,
}
/// What the first slice of a picture says of it.
#[derive(Copy, Clone, Debug)]
pub struct Now {
    pub num: u32,
    /// Of the upper and the lower field; of one field only its own counts.
    pub poc: [i32; 2],
    /// 1, 2, or 3 for a frame.
    pub parity: u8,
    pub is_ref: bool,
    pub idr: bool,
}
impl Now {
    pub fn poc(&self) -> i32 {
        match self.parity {
            1 => self.poc[0],
            2 => self.poc[1],
            _ => self.poc[0].min(self.poc[1]),
        }
    }
}
impl Dpb {
    pub fn clear(&mut self) {
        let ids = self.ids;
        *self = Dpb { ids, ..Dpb::default() };
    }
    /// A picture that nothing before it is needed for.
    pub fn begin(&mut self) {
        self.kept.clear();
        self.short = false;
    }
    /// What is kept takes so much.
    pub fn bytes(&self) -> usize {
        self.kept.iter().map(|k| k.frame.bytes()).sum()
    }
    pub fn next_id(&mut self) -> u32 {
        self.ids = self.ids.wrapping_add(1) & 0x0fff_ffff;
        self.ids
    }
    /// When a picture is shown: TopFieldOrderCnt and BottomFieldOrderCnt (8.2.1.1 to 8.2.1.3).
    pub fn order(&mut self, s: &Sps, h: &Head) -> Now {
        let parity = match h.field {
            None => 3,
            Some(false) => 1,
            Some(true) => 2,
        };
        let is_ref = h.ref_idc != 0;
        let max_num = 1i32 << s.frame_num_bits;
        if h.idr {
            (self.prev_num, self.prev_num_offset, self.prev_poc_msb, self.prev_poc_lsb) = (0, 0, 0, 0);
            self.cleared = None;
        }
        let poc;
        if s.poc_type == 0 {
            if let Some(low) = self.cleared.take() {
                self.prev_poc_msb = 0;
                if low {
                    self.prev_poc_lsb = 0;
                }
            }
            let (max, lsb) = (1i32 << s.poc_bits, h.poc_lsb as i32);
            let msb = if lsb < self.prev_poc_lsb && self.prev_poc_lsb - lsb >= max / 2 {
                self.prev_poc_msb.wrapping_add(max)
            } else if lsb > self.prev_poc_lsb && lsb - self.prev_poc_lsb > max / 2 {
                self.prev_poc_msb.wrapping_sub(max)
            } else {
                self.prev_poc_msb
            };
            let top = msb.wrapping_add(lsb);
            poc = [top, if parity == 3 { top.wrapping_add(h.delta_bottom) } else { top }];
            if is_ref {
                (self.prev_poc_msb, self.prev_poc_lsb) = (msb, lsb);
            }
        } else {
            let offset = if h.idr {
                0
            } else {
                let was = if self.cleared.take().is_some() { 0 } else { self.prev_num_offset };
                if self.prev_num > h.num { was.wrapping_add(max_num) } else { was }
            };
            self.prev_num_offset = offset;
            if s.poc_type == 1 {
                let cycle = s.ref_offsets.len() as i32;
                let mut abs = if cycle > 0 { offset.wrapping_add(h.num as i32) } else { 0 };
                if !is_ref && abs > 0 {
                    abs -= 1;
                }
                let sum: i32 = s.ref_offsets.iter().fold(0i32, |a, b| a.wrapping_add(*b));
                let mut expected = 0i32;
                if abs > 0 {
                    let (n, at) = ((abs - 1) / cycle, (abs - 1) % cycle);
                    expected = n.wrapping_mul(sum);
                    for o in &s.ref_offsets[..=at as usize] {
                        expected = expected.wrapping_add(*o);
                    }
                }
                if !is_ref {
                    expected = expected.wrapping_add(s.offset_non_ref);
                }
                let top = expected.wrapping_add(h.delta_poc[0]);
                poc = match parity {
                    3 => [top, top.wrapping_add(s.offset_bottom).wrapping_add(h.delta_poc[1])],
                    1 => [top; 2],
                    _ => [top.wrapping_add(s.offset_bottom); 2],
                };
            } else {
                let t = if h.idr { 0 } else { 2i32.wrapping_mul(offset.wrapping_add(h.num as i32)).wrapping_sub(i32::from(!is_ref)) };
                poc = [t; 2];
            }
        }
        Now { num: h.num, poc, parity, is_ref, idr: h.idr }
    }
    /// Numbers that were left out (8.2.5.2): frames that nobody has.
    pub fn gaps(&mut self, s: &Sps, now: &Now, second: bool, blank: impl Fn(u32) -> Frame) {
        if now.idr || second || now.num == self.prev_num {
            return;
        }
        let max = 1u32 << s.frame_num_bits;
        let mut n = (self.prev_num + 1) % max;
        if n != now.num && !s.gaps {
            // (a picture was lost: what is there has to do)
            return;
        }
        let mut made = 0;
        while n != now.num && made < 16 {
            let id = self.next_id();
            let frame = Arc::new(blank(id));
            self.slide(s, n);
            self.kept.push(Kept { frame, num: n, wrap: 0, short: 3, long: 0, there: 3, long_idx: 0 });
            n = (n + 1) % max;
            made += 1;
        }
    }
    /// FrameNumWrap (8.2.4.1).
    fn numbers(&mut self, s: &Sps, num: u32) {
        let max = 1i32 << s.frame_num_bits;
        for k in &mut self.kept {
            k.wrap = if k.num > num { k.num as i32 - max } else { k.num as i32 };
        }
    }
    /// The sliding window (8.2.5.3).
    fn slide(&mut self, s: &Sps, num: u32) {
        self.numbers(s, num);
        let held = self.kept.iter().filter(|k| k.short | k.long != 0).count();
        self.short |= held >= s.room as usize && s.refs > s.room;
        if held >= (s.refs.min(s.room) as usize).max(1) {
            if let Some(i) = (0..self.kept.len()).filter(|i| self.kept[*i].short != 0).min_by_key(|i| self.kept[*i].wrap) {
                self.kept[i].short = 0;
            }
        }
        self.kept.retain(|k| k.short | k.long != 0);
    }
    /// The lists of a slice of P or B (8.2.4).
    pub fn lists(&mut self, s: &Sps, h: &Head, now: &Now) -> [Vec<Option<Ref>>; 2] {
        self.numbers(s, now.num);
        let mut l = match h.kind {
            Type::I => return [vec![], vec![]],
            Type::P => [self.initial_p(now), vec![]],
            Type::B => {
                let (a, mut b) = (self.initial_b(now, true), self.initial_b(now, false));
                if b.len() > 1 && a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| x.key() == y.key()) {
                    b.swap(0, 1);
                }
                [a, b]
            }
        };
        let mut o = [vec![], vec![]];
        for x in 0..if h.kind == Type::B { 2 } else { 1 } {
            let n = h.active[x] as usize;
            let mut v: Vec<Option<Ref>> = std::mem::take(&mut l[x]).into_iter().map(Some).collect();
            v.resize(n, None);
            self.modify(s, h, now, x, &mut v);
            // (the standard has no word for pictures that were lost: what is missing stands for the first one that is there)
            let any = v.iter().flatten().next().cloned().or_else(|| self.kept.last().map(|k| Ref { frame: k.frame.clone(), parity: if now.parity == 3 { 3 } else { now.parity }, long: false, poc: 0 }));
            v.iter_mut().for_each(|r| *r = r.take().or_else(|| any.clone()));
            o[x] = v;
        }
        o
    }
    /// 8.2.4.2.1, 8.2.4.2.2.
    fn initial_p(&self, now: &Now) -> Vec<Ref> {
        let mut short: Vec<&Kept> = self.kept.iter().filter(|k| if now.parity == 3 { k.short == 3 } else { k.short != 0 }).collect();
        let mut long: Vec<&Kept> = self.kept.iter().filter(|k| if now.parity == 3 { k.long == 3 } else { k.long != 0 }).collect();
        short.sort_by_key(|k| -k.wrap);
        long.sort_by_key(|k| k.long_idx);
        if now.parity == 3 {
            return short.into_iter().map(|k| whole(k, false)).chain(long.into_iter().map(|k| whole(k, true))).collect();
        }
        [fields(&short, now.parity, false), fields(&long, now.parity, true)].concat()
    }
    /// 8.2.4.2.3, 8.2.4.2.4.
    fn initial_b(&self, now: &Now, first: bool) -> Vec<Ref> {
        let cur = now.poc();
        let frames = now.parity == 3;
        let poc = |k: &Kept| match k.there {
            1 => k.frame.poc[0],
            2 => k.frame.poc[1],
            _ => k.frame.poc[0].min(k.frame.poc[1]),
        };
        let short: Vec<&Kept> = self.kept.iter().filter(|k| if frames { k.short == 3 } else { k.short != 0 }).collect();
        let before = |k: &&Kept| if frames { poc(k) < cur } else { poc(k) <= cur };
        let (mut a, mut b): (Vec<&Kept>, Vec<&Kept>) = short.into_iter().partition(before);
        a.sort_by_key(|k| std::cmp::Reverse(poc(k)));
        b.sort_by_key(|k| poc(k));
        let order: Vec<&Kept> = if first { a.into_iter().chain(b).collect() } else { b.into_iter().chain(a).collect() };
        let mut long: Vec<&Kept> = self.kept.iter().filter(|k| if frames { k.long == 3 } else { k.long != 0 }).collect();
        long.sort_by_key(|k| k.long_idx);
        if frames {
            return order.into_iter().map(|k| whole(k, false)).chain(long.into_iter().map(|k| whole(k, true))).collect();
        }
        [fields(&order, now.parity, false), fields(&long, now.parity, true)].concat()
    }
    /// 8.2.4.3.
    fn modify(&self, s: &Sps, h: &Head, now: &Now, x: usize, v: &mut Vec<Option<Ref>>) {
        let n = v.len();
        let frames = now.parity == 3;
        let max = (1i32 << s.frame_num_bits) * if frames { 1 } else { 2 };
        let cur = if frames { now.num as i32 } else { 2 * now.num as i32 + 1 };
        let mut pred = cur;
        let mut at = 0;
        for &(op, val) in &h.modify[x] {
            if at >= n {
                break;
            }
            let found = match op {
                0 | 1 => {
                    let d = val as i32 + 1;
                    if op == 0 {
                        pred -= d;
                        if pred < 0 {
                            pred += max;
                        }
                    } else {
                        pred += d;
                        if pred >= max {
                            pred -= max;
                        }
                    }
                    let num = if pred > cur { pred - max } else { pred };
                    self.short(now, num)
                }
                _ => self.long(now, val),
            };
            let Some(r) = found else { continue };
            let key = (r.key(), r.long);
            v.insert(at, Some(r));
            at += 1;
            let mut k = at;
            while k < v.len() {
                if v[k].as_ref().is_some_and(|r| (r.key(), r.long) == key) {
                    v.remove(k);
                } else {
                    k += 1;
                }
            }
            v.resize(n, None);
        }
    }
    fn pick(&self, now: &Now, num: i32, of: impl Fn(&Kept) -> i32, used: impl Fn(&Kept) -> u8, long: bool) -> Option<Ref> {
        if now.parity == 3 {
            return self.kept.iter().find(|k| used(k) == 3 && of(k) == num).map(|k| whole(k, long));
        }
        self.kept.iter().find_map(|k| {
            [now.parity, 3 - now.parity].into_iter().enumerate().find(|(i, p)| used(k) & p != 0 && 2 * of(k) + 1 - *i as i32 == num).map(|(_, p)| one(k, p, long))
        })
    }
    fn short(&self, now: &Now, num: i32) -> Option<Ref> {
        self.pick(now, num, |k| k.wrap, |k| k.short, false)
    }
    fn long(&self, now: &Now, num: u32) -> Option<Ref> {
        self.pick(now, num as i32, |k| k.long_idx as i32, |k| k.long, true)
    }
    /// A picture was decoded: what is kept from now on (8.2.5.1, commands 8.2.5.4). `second`: it is the second field of the frame that was kept last.
    pub fn keep(&mut self, s: &Sps, h: &Head, now: &Now, frame: Arc<Frame>, second: bool) {
        let mut num = now.num;
        if now.is_ref {
            if now.idr && !second {
                self.kept.clear();
                self.max_long = h.long_idr.then_some(0);
            }
            let mut long = None;
            let mut cleared = false;
            self.numbers(s, now.num);
            for &(op, a, b) in &h.manage {
                let cur = if now.parity == 3 { now.num as i32 } else { 2 * now.num as i32 + 1 };
                match op {
                    1 | 3 => {
                        let want = cur - (a as i32 + 1);
                        if let Some((i, bits)) = self.find(now, want, false) {
                            self.kept[i].short &= !bits;
                            if op == 3 {
                                // (another frame that had this number loses it)
                                let id = self.kept[i].frame.id;
                                self.kept.iter_mut().filter(|k| k.long != 0 && k.long_idx == b && k.frame.id != id).for_each(|k| k.long = 0);
                                self.kept[i].long |= bits;
                                self.kept[i].long_idx = b;
                            }
                        }
                    }
                    2 => {
                        if let Some((i, bits)) = self.find(now, a as i32, true) {
                            self.kept[i].long &= !bits;
                        }
                    }
                    4 => {
                        self.max_long = a.checked_sub(1);
                        let max = self.max_long;
                        self.kept.iter_mut().filter(|k| max.is_none_or(|m| k.long_idx > m)).for_each(|k| k.long = 0);
                    }
                    5 => {
                        self.kept.clear();
                        self.max_long = None;
                        cleared = true;
                    }
                    6 => {
                        let id = frame.id;
                        self.kept.iter_mut().filter(|k| k.long != 0 && k.long_idx == a && k.frame.id != id).for_each(|k| k.long = 0);
                        long = Some(a);
                    }
                    _ => {}
                }
            }
            if now.idr && h.long_idr {
                long = Some(0);
            }
            if h.manage.is_empty() && !now.idr && !(second && self.kept.last().is_some_and(|k| k.frame.id == frame.id && k.short != 0)) {
                self.slide(s, now.num);
            }
            let mut frame = frame;
            if cleared {
                // its numbers begin anew, those of its time with them
                num = 0;
                let least = now.poc();
                let f = Frame { planes: frame.planes.clone(), motion: frame.motion.clone(), poc: frame.poc.map(|p| p.wrapping_sub(least)), ..*frame };
                frame = Arc::new(f);
                self.cleared = Some(now.parity == 2);
                self.prev_poc_lsb = if now.parity == 2 { 0 } else { frame.poc[0] };
                self.prev_poc_msb = 0;
                self.prev_num_offset = 0;
            }
            if let Some(k) = self.kept.iter_mut().rev().find(|k| second && k.frame.id == frame.id) {
                k.frame = frame;
                k.there |= now.parity;
                match long {
                    Some(i) => (k.long, k.long_idx) = (k.long | now.parity, i),
                    None => k.short |= now.parity,
                }
            } else {
                let (short, l) = if long.is_some() { (0, now.parity) } else { (now.parity, 0) };
                self.kept.push(Kept { frame, num, wrap: num as i32, short, long: l, there: now.parity, long_idx: long.unwrap_or(0) });
            }
            self.kept.retain(|k| k.short | k.long != 0);
            // (nothing that a stream says makes more of them than its level keeps)
            while self.kept.len() > s.room as usize {
                self.kept.remove(0);
                self.short = true;
            }
            self.prev_num = num;
        } else {
            // the second field of a frame whose first one is kept is a picture of it all the same
            if let Some(k) = self.kept.iter_mut().rev().find(|k| second && k.frame.id == frame.id) {
                k.frame = frame;
            }
            self.prev_num = now.num;
        }
    }
    fn find(&self, now: &Now, num: i32, long: bool) -> Option<(usize, u8)> {
        let of = |k: &Kept| if long { k.long_idx as i32 } else { k.wrap };
        let used = |k: &Kept| if long { k.long } else { k.short };
        if now.parity == 3 {
            return self.kept.iter().position(|k| used(k) != 0 && of(k) == num).map(|i| (i, 3));
        }
        (0..self.kept.len()).find_map(|i| {
            let k = &self.kept[i];
            [now.parity, 3 - now.parity].into_iter().enumerate().find(|(j, p)| used(k) & p != 0 && 2 * of(k) + 1 - *j as i32 == num).map(|(_, p)| (i, p))
        })
    }
}
fn whole(k: &Kept, long: bool) -> Ref {
    Ref { frame: k.frame.clone(), parity: 3, long, poc: k.frame.poc[0].min(k.frame.poc[1]) }
}
fn one(k: &Kept, parity: u8, long: bool) -> Ref {
    Ref { frame: k.frame.clone(), parity, long, poc: k.frame.poc[parity as usize - 1] }
}
/// Fields by turns, the same parity first (8.2.4.2.5).
fn fields(order: &[&Kept], parity: u8, long: bool) -> Vec<Ref> {
    let used = |k: &Kept, p: u8| if long { k.long & p != 0 } else { k.short & p != 0 };
    let mut of = [parity, 3 - parity].map(|p| order.iter().filter(move |k| used(k, p)).map(move |k| one(k, p, long)).collect::<std::collections::VecDeque<_>>());
    let mut o = vec![];
    let mut turn = 0;
    while !of[0].is_empty() || !of[1].is_empty() {
        match of[turn].pop_front() {
            Some(r) => {
                o.push(r);
                turn ^= 1;
            }
            None => {
                // one of them ended: the rest of the other
                o.extend(of[turn ^ 1].drain(..));
            }
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::head::{Head, Sps, Type};
    /// A stream that names sixteen references, at a level that has room for three: three are kept, whether the oldest goes by itself or the stream manages them, and
    /// that one went is said; with room for all of them all are kept and nothing is said.
    #[test]
    fn no_more_are_kept_than_there_is_room_for() {
        let mut bits: Vec<u8> = vec![];
        let mut push = |v: u32, n: u32| (0..n).rev().for_each(|k| bits.push((v >> k & 1) as u8));
        let ue = |v: u32, push: &mut dyn FnMut(u32, u32)| {
            let n = (v + 1).ilog2();
            push(0, n);
            push(v + 1, n + 1);
        };
        // Main, level 4; id 0, numbers of 8 bits, order type 2, sixteen references, 320 by 176 in frames
        push(0x674d_0028, 32);
        for v in [0, 4, 2, 16] {
            ue(v, &mut push);
        }
        push(0, 1);
        ue(19, &mut push);
        ue(10, &mut push);
        push(0b1_1_0_0_1, 5);
        let sps: Vec<u8> = bits.chunks(8).map(|c| c.iter().enumerate().fold(0, |v, (k, b)| v | b << (7 - k))).collect();
        let whole = Sps::parse(&sps).unwrap();
        assert_eq!((whole.refs, whole.room, whole.width, whole.height), (16, 16, 320, 176));
        for (room, manage) in [(3u32, false), (3, true), (16, false)] {
            let mut s = whole.clone();
            s.room = room;
            let mut d = Dpb::default();
            let mut most = 0;
            for n in 0..12u32 {
                let h = Head { first: 0, kind: Type::P, pps: 0, idr: n == 0, ref_idc: 1, num: n, field: None, poc_lsb: 0, delta_bottom: 0, delta_poc: [0; 2], spatial: false, active: [1; 2], modify: Default::default(), denominators: [0; 2], weights: Default::default(), long_idr: false, manage: if manage && n > 0 { vec![(1, 40, 0)] } else { vec![] }, cabac_init: 0, qp: 26, deblock: 0, alpha: 0, beta: 0, at: 0 };
                let now = d.order(&s, &h);
                let id = d.next_id();
                let f = Frame { planes: Arc::new([vec![0; 64], vec![0; 16], vec![0; 16]]), motion: Arc::new(vec![]), apart: false, mixed: false, poc: now.poc, id };
                d.keep(&s, &h, &now, Arc::new(f), false);
                most = most.max(d.kept.len());
            }
            assert_eq!((most, d.short, d.bytes()), (room.min(12) as usize, room < 12, room.min(12) as usize * 192), "room {room}, managed {manage}");
        }
    }
}
