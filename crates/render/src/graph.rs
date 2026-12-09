//! Node graphs as values: pixel operations and image works between them, scheduled into as few fused compute programs as possible.
use crate::grade::Spatial;
use crate::*;

/// Index of a value; 0 is the layer source in node space.
pub(crate) type Vid = usize;
pub(crate) const SOURCE: Vid = 0;
#[derive(Clone, Debug)]
pub(crate) struct PixOp {
    pub ty: u32,
    pub node: u32,
    /** positional register inputs (≤ 4) */
    pub src: Vec<Vid>,
    pub key: Option<Vid>,
    pub n: u32,
    pub blend: u32,
    pub w: u32,
}
/// The brightness around a place.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) enum Near {
    /// Its own.
    Not,
    /// What differs by less than an edge is of one thing (`keep_ends` of a node).
    Alike,
    /// And what is fine, although it differs by more: leaves, grass, fur (`tone_seen`).
    Fine,
}
/// Work on whole images between pixel programs.
#[derive(Clone, Debug)]
pub(crate) enum Work {
    Denoise(Spatial),
    Detail(Spatial),
    /// Finesse of a qualifier's key. Single channel.
    Matte(crate::fx::spatial::Finesse),
    /// Gaussian blur of a finished key (timeline px). Single channel.
    KeyBlur(f32),
    /// The picture with the brightness (first) and the colour (second) that are around each place, up to its edges: what highlights, shadows and the colour mixer go by.
    Around(Near, bool),
    /// The picture without its grain, up to its edges: what a key of a photograph goes by.
    Calm,
    Fx(Effect),
    /// The picture of a node, or (true) its key, where its sizing takes it. The picture has what it covers of the frame in its alpha.
    Size(crate::sizing::Sizing, bool),
    /// The external matte of a node, and which channel of it. Single channel; it is of the layer, not of its input.
    External(Id, i32),
    /// Nothing: the picture of a node as it is, to be kept or taken from what is.
    Keep,
}
impl Work {
    pub fn mono(&self) -> bool {
        matches!(self, Work::Matte(_) | Work::KeyBlur(_) | Work::Size(_, true) | Work::External(..))
    }
}
#[derive(Clone, Debug)]
pub(crate) enum Val {
    Source,
    Op(PixOp),
    Work(Work, Vid),
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Graph {
    pub vals: Vec<Val>,
    pub out: Vid,
}
/// Image works followed by one fused pixel program.
#[derive(Clone, Debug, Default)]
pub(crate) struct Stage {
    pub works: Vec<Vid>,
    pub ops: Vec<[u32; 4]>,
    /// Images bound to the program, by slot.
    pub loads: Vec<Vid>,
    /// Registers written to images at the end: (register, value, matte only).
    pub stores: Vec<(u32, Vid, bool)>,
}
pub(crate) const MAX_IMGS: usize = 8;
pub(crate) const MAX_STORES: usize = 7;
const REGS: usize = 16;
impl Graph {
    fn srcs(&self, v: Vid) -> Vec<Vid> {
        match &self.vals[v] {
            Val::Source => vec![],
            Val::Op(o) => o.src.iter().copied().chain(o.key).collect(),
            Val::Work(_, s) => vec![*s],
        }
    }
    /// The images that these stages read.
    pub(crate) fn read_by<'a>(&self, stages: impl Iterator<Item = &'a Stage>, alpha: bool) -> std::collections::HashSet<Vid> {
        let mut v: std::collections::HashSet<Vid> = std::iter::once(SOURCE).filter(|_| alpha).collect();
        for s in stages {
            v.extend(&s.loads);
            s.works.iter().for_each(|w| v.extend(self.srcs(*w)))
        }
        v
    }
    fn reach(&self, targets: &[Vid]) -> Vec<bool> {
        let mut r = vec![false; self.vals.len()];
        for &t in targets {
            r[t] = true
        }
        for v in (0..self.vals.len()).rev() {
            if r[v] {
                for s in self.srcs(v) {
                    r[s] = true
                }
            }
        }
        r
    }
    /// Position of every value when each is computed right before its first use: a mixer takes in its branches as they finish, so that however
    /// many there are only a few are alive.
    fn order(&self, targets: &[Vid]) -> Vec<usize> {
        // a list, not calls inside of calls: however long a chain is
        let (mut rank, mut next) = (vec![usize::MAX; self.vals.len()], 0);
        for &t in targets {
            let mut todo = vec![(t, false)];
            while let Some((v, done)) = todo.pop() {
                if done {
                    rank[v] = next;
                    next += 1;
                } else if rank[v] == usize::MAX {
                    rank[v] = usize::MAX - 1;
                    todo.push((v, true));
                    let n = todo.len();
                    todo.extend(self.srcs(v).into_iter().map(|s| (s, false)));
                    todo[n..].reverse();
                }
            }
        }
        rank
    }
    pub(crate) fn has_work(&self) -> bool {
        let r = self.reach(&[self.out]);
        self.vals.iter().zip(&r).any(|(v, r)| *r && matches!(v, Val::Work(..)))
    }
    pub(crate) fn mono(&self, v: Vid) -> bool {
        matches!(&self.vals[v], Val::Work(w, _) if w.mono())
    }
    /// Splits the part of the graph that feeds `targets` into stages. `composite`: the (single) target ends in a register of the last
    /// program; otherwise the targets are written to images. `keep_source`: the source image is needed later (alpha).
    /// None: too many live values for the register file / binding slots.
    pub(crate) fn schedule(&self, targets: &[Vid], composite: bool, keep_source: bool) -> Option<Vec<Stage>> {
        let n = self.vals.len();
        let reach = self.reach(targets);
        let live = |v: Vid| reach[v];
        let rank = self.order(targets);
        // earliest stage: works run before the program of their stage
        let mut st = vec![0usize; n];
        for v in 0..n {
            if !live(v) {
                continue;
            }
            st[v] = match &self.vals[v] {
                Val::Source => 0,
                Val::Op(_) => self.srcs(v).iter().map(|s| st[*s]).max().unwrap_or(0),
                Val::Work(_, s) => st[*s] + !matches!(self.vals[*s], Val::Work(..)) as usize,
            };
        }
        let last = targets.iter().map(|t| st[*t]).max().unwrap_or(0);
        // pixel ops as late as possible so that few values cross stages
        let mut late = vec![usize::MAX; n];
        for &t in targets {
            late[t] = if composite { last } else { st[t] }
        }
        for v in (0..n).rev() {
            if !live(v) {
                continue;
            }
            if matches!(self.vals[v], Val::Op(_)) && late[v] != usize::MAX {
                st[v] = late[v]
            }
            let mine = match self.vals[v] {
                Val::Work(..) => st[v] - 1,
                _ => st[v],
            };
            let mine_src = |s: Vid| {
                if let Val::Work(..) = self.vals[v] { if matches!(self.vals[s], Val::Work(..)) { st[v] } else { mine } } else { mine }
            };
            for s in self.srcs(v) {
                late[s] = late[s].min(mine_src(s))
            }
        }
        // values that must exist as images
        let mut image = vec![false; n];
        for v in 0..n {
            if !live(v) {
                continue;
            }
            for s in self.srcs(v) {
                if matches!(self.vals[v], Val::Work(..)) || st[v] > st[s] {
                    image[s] = true
                }
            }
        }
        if !composite {
            for &t in targets {
                image[t] = true
            }
        }
        if keep_source {
            image[SOURCE] = true
        }
        let mut out = vec![];
        for s in 0..=last {
            let works: Vec<Vid> = (0..n).filter(|&v| live(v) && st[v] == s && matches!(self.vals[v], Val::Work(..))).collect();
            let mut ops: Vec<Vid> = (0..n).filter(|&v| live(v) && st[v] == s && matches!(self.vals[v], Val::Op(_))).collect();
            ops.sort_by_key(|v| rank[*v]);
            let mut stores: Vec<Vid> = ops.iter().copied().filter(|&v| image[v]).collect();
            if s == 0 && image[SOURCE] {
                stores.insert(0, SOURCE)
            }
            let final_prog = composite && s == last;
            if !final_prog && stores.is_empty() && works.is_empty() {
                continue;
            }
            let start = out.len();
            self.pieces(s == 0, &ops, &stores, final_prog.then_some(targets[0]), &mut out)?;
            out[start].works = works;
        }
        Some(out)
    }
    /// The programs of one stage: one if it fits the registers and binding slots, otherwise the first half stores what the second needs.
    /// `first`: the program reads the source itself, not its image.
    fn pieces(&self, first: bool, ops: &[Vid], stores: &[Vid], out: Option<Vid>, acc: &mut Vec<Stage>) -> Option<()> {
        if let Some(p) = (stores.len() <= MAX_STORES).then(|| self.program(first, ops, stores, out)).flatten() {
            acc.push(p);
            return Some(());
        }
        if ops.len() < 2 {
            return None;
        }
        let (a, b) = ops.split_at(ops.len() / 2);
        let needed = |v: Vid| stores.contains(&v) || b.iter().any(|o| self.srcs(*o).contains(&v));
        let source = std::iter::once(SOURCE).filter(|_| first);
        let keep: Vec<Vid> = source.chain(a.iter().copied()).filter(|v| needed(*v)).collect();
        let rest: Vec<Vid> = stores.iter().copied().filter(|v| b.contains(v)).collect();
        self.pieces(first, a, &keep, None, acc)?;
        self.pieces(false, b, &rest, out, acc)
    }
    /// Register-allocates one program.
    fn program(&self, first: bool, ops: &[Vid], stores: &[Vid], out: Option<Vid>) -> Option<Stage> {
        let mut stage = Stage::default();
        let last_use = |v: Vid| -> usize {
            if stores.contains(&v) || out == Some(v) {
                usize::MAX
            } else {
                ops.iter().rposition(|&o| self.srcs(o).contains(&v)).unwrap_or(0)
            }
        };
        let mut regs: HashMap<Vid, u32> = HashMap::new();
        let mut free: Vec<bool> = vec![true; REGS];
        let mut hi = 0usize; // registers are handed out in order first, reused when exhausted
        let mut alloc = |free: &mut Vec<bool>| -> Option<u32> {
            if hi < REGS {
                let r = hi;
                hi += 1;
                free[r] = false;
                return Some(r as u32);
            }
            let r = free.iter().position(|f| *f)?;
            free[r] = false;
            Some(r as u32)
        };
        // the first program finds the source in register 0
        let r0 = alloc(&mut free)?;
        if first {
            regs.insert(SOURCE, r0);
        } else {
            free[0] = true
        }
        let mono = |v: Vid| self.mono(v);
        let load = |v: Vid, regs: &mut HashMap<Vid, u32>, free: &mut Vec<bool>, stage: &mut Stage, r: u32| -> Option<()> {
            let slot = match stage.loads.iter().position(|l| *l == v) {
                Some(i) => i,
                None => {
                    stage.loads.push(v);
                    stage.loads.len() - 1
                }
            };
            // the compositing pass may also need the source image (alpha)
            if slot >= MAX_IMGS - out.is_some() as usize {
                return None;
            }
            let fl = if v == SOURCE {
                8
            } else if mono(v) {
                16
            } else {
                0
            };
            stage.ops.push([6, 0, r | 1 << 16, slot as u32 | fl]);
            regs.insert(v, r);
            let _ = free;
            Some(())
        };
        for (i, &v) in ops.iter().enumerate() {
            let Val::Op(op) = &self.vals[v] else { continue };
            for src in self.srcs(v) {
                if regs.contains_key(&src) {
                    continue;
                }
                let r = alloc(&mut free)?;
                load(src, &mut regs, &mut free, &mut stage, r)?;
            }
            let packed = op.src.iter().enumerate().fold(0u32, |a, (k, x)| a | regs[x] << (8 * k));
            let key = op.key.map(|k| regs[&k]).unwrap_or(0);
            // inputs that die here may be reused by the result
            for src in self.srcs(v) {
                if let Some(r) = regs.get(&src).filter(|_| last_use(src) == i && (src != SOURCE || !first)) {
                    free[*r as usize] = true
                }
            }
            let dst = alloc(&mut free)?;
            stage.ops.push([op.ty | op.node << 8, packed, dst | key << 8 | op.n << 16 | op.blend << 24, op.w]);
            regs.retain(|_, r| *r != dst);
            regs.insert(v, dst);
        }
        // stored / resulting values that are images already (work output as final value) are loaded into a register
        for v in stores.iter().copied().chain(out) {
            if regs.contains_key(&v) {
                continue;
            }
            let r = alloc(&mut free)?;
            load(v, &mut regs, &mut free, &mut stage, r)?;
        }
        if let Some(o) = out {
            if stage.ops.last().is_some_and(|l| l[2] & 15 != regs[&o]) {
                return None;
            }
        }
        stage.stores = stores.iter().map(|v| (regs[v], *v, self.matte_only(*v))).collect();
        Some(stage)
    }
    /// Op values that only feed matte works are stored as a single channel.
    fn matte_only(&self, v: Vid) -> bool {
        matches!(&self.vals[v], Val::Op(o) if o.ty == 8)
            && !self.vals.iter().any(|x| matches!(x, Val::Op(o) if o.src.contains(&v) || o.key == Some(v)))
    }
}
impl Stage {
    pub fn sig(&self) -> u64 {
        if self.ops.is_empty() {
            return 0;
        }
        let mut h = 0x51a6e;
        for op in &self.ops {
            h = hash64(bytemuck::cast_slice(op), h)
        }
        for (r, _, m) in &self.stores {
            h = hash64(&[*r as u8, *m as u8], h)
        }
        h | 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// However long a chain is, its order ends: in a process of its own, so that an overflow of the stack is seen.
    #[test]
    fn a_chain_without_end() {
        const CHAIN: &str = "POUNCE_CHAIN";
        if std::env::var_os(CHAIN).is_none() {
            let o = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "graph::tests::a_chain_without_end", "--nocapture"])
                .env(CHAIN, "1")
                .output()
                .unwrap();
            assert!(o.status.success(), "{}: {}", o.status, String::from_utf8_lossy(&o.stderr));
            return;
        }
        const N: usize = 1_000_000;
        let op = |src: Vec<Vid>| Val::Op(PixOp { ty: 0, node: 0, src, key: None, n: 1, blend: 0, w: 0 });
        let mut g = Graph { vals: vec![Val::Source], out: N };
        g.vals.extend((1..=N).map(|i| op(vec![i - 1])));
        // every value after what it is made of
        let rank = g.order(&[N]);
        assert!(rank.iter().enumerate().all(|(v, r)| *r == v));
        // a tree: each branch is finished before the next is begun, a value that two use is there once, what nothing uses is not
        let g = Graph { vals: vec![Val::Source, op(vec![0]), op(vec![0]), op(vec![1]), op(vec![2]), op(vec![3, 4, 1]), op(vec![5])], out: 5 };
        let rank = g.order(&[5]);
        assert_eq!(rank[..6], [0, 1, 3, 2, 4, 5]);
        assert_eq!(rank[6], usize::MAX);
    }
}
