//! What a file says of itself is not believed: every number of a header that memory or time would be taken for, as large as it can be said, in some hundred
//! bytes. Each is refused, or decoded for what its picture costs.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::Duration;

struct Counted;
static NOW: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);
// SAFETY: the system's allocator, counted
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        MOST.fetch_max(NOW.fetch_add(l.size(), SeqCst) + l.size(), SeqCst);
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        MOST.fetch_max(NOW.fetch_add(l.size(), SeqCst) + l.size(), SeqCst);
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        NOW.fetch_sub(l.size(), SeqCst);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Counted = Counted;
static ONE: Mutex<()> = Mutex::new(());

/// What a stream says, and its tile-parts (Isot, the segments of its header, its body).
struct Says {
    size: [u32; 8],
    comps: Vec<[u8; 3]>,
    order: u8,
    layers: u16,
    levels: u8,
    precinct: Option<u8>,
    main: Vec<u8>,
    parts: Vec<(u16, Vec<u8>, Vec<u8>)>,
}
impl Default for Says {
    fn default() -> Says {
        let s = [64, 64, 0, 0, 64, 64, 0, 0];
        Says { size: s, comps: vec![[7, 1, 1]], order: 0, layers: 1, levels: 0, precinct: None, main: vec![], parts: vec![(0, vec![], vec![0])] }
    }
}
impl Says {
    fn bytes(&self) -> Vec<u8> {
        let n = self.comps.len() as u16;
        let mut d = vec![0xff, 0x4f, 0xff, 0x51];
        d.extend((38 + 3 * n).to_be_bytes());
        d.extend([0, 0]);
        self.size.iter().for_each(|v| d.extend(v.to_be_bytes()));
        d.extend(n.to_be_bytes());
        d.extend(self.comps.concat());
        let p: Vec<u8> = self.precinct.map(|p| vec![p; self.levels as usize + 1]).unwrap_or_default();
        d.extend([0xff, 0x52, 0, 12 + p.len() as u8, !p.is_empty() as u8, self.order]);
        d.extend(self.layers.to_be_bytes());
        d.extend([0, self.levels, 4, 4, 0, 1]);
        d.extend(p);
        let steps = 1 + 3 * self.levels;
        d.extend([0xff, 0x5c, 0, 3 + steps, 0x40]);
        d.extend(vec![8 << 3; steps as usize]);
        d.extend(&self.main);
        for (t, head, body) in &self.parts {
            d.extend([0xff, 0x90, 0, 10]);
            d.extend(t.to_be_bytes());
            d.extend((14 + head.len() as u32 + body.len() as u32).to_be_bytes());
            d.extend([0, 1]);
            d.extend(head);
            d.extend([0xff, 0x93]);
            d.extend(body);
        }
        d.extend([0xff, 0xd9]);
        d
    }
    /// What decoding it takes, in MB, and what comes of it; more than `secs` are red.
    fn costs(&self, secs: u64) -> (usize, Result<usize, String>) {
        let _g = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = self.bytes();
        let (was, n) = (NOW.load(SeqCst), d.len());
        MOST.store(was, SeqCst);
        // (one that does not end is left alone: the process ends with the tests)
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(pn_j2k::decode(&d, &Default::default()).map(|i| i.damaged).map_err(|e| e.to_string())));
        let r = rx.recv_timeout(Duration::from_secs(secs)).unwrap_or_else(|e| panic!("{n} bytes took more than {secs} s, or a panic: {e}"));
        ((MOST.load(SeqCst) - was) >> 20, r)
    }
}
/// The most components there are, each a picture of 1080p; and as many tile-parts as a small file has, of which each may say something of every component.
#[test]
fn components_are_not_multiplied() {
    let all = Says { size: [1920, 1080, 0, 0, 1920, 1080, 0, 0], comps: vec![[7, 1, 1]; 16_384], ..Says::default() };
    let (mb, r) = all.costs(20);
    assert!(r.is_err() && mb < 16, "{mb} MB: {r:?}");
    // 2000 tile-parts of a picture of 16,384 components of one sample
    let parts = (0..2000).map(|_| (0u16, vec![], vec![])).collect();
    let many = Says { size: [1, 1, 0, 0, 1, 1, 0, 0], comps: vec![[7, 1, 1]; 16_384], parts, ..Says::default() };
    let (mb, r) = many.costs(60);
    assert!(mb < 256, "{mb} MB: {r:?}");
    assert!(pn_j2k::info(&Says { comps: vec![[7, 1, 1]; 20_000], ..Says::default() }.bytes()).is_err());
}
/// A picture whose every sample is a precinct, in the orders that go by place: the picture is paid for, not a list of its precincts.
#[test]
fn places_are_found_one_by_one() {
    for order in 0..5 {
        let s = Says { size: [1024, 1024, 0, 0, 1024, 1024, 0, 0], order, layers: 65_535, precinct: Some(0), ..Says::default() };
        let (mb, r) = s.costs(20);
        assert!(mb < 32, "order {order}: {mb} MB: {r:?}");
    }
}
/// Progressions that name what was sent long ago, hundreds of thousands of times (POC): they end.
#[test]
fn progressions_end() {
    // (RSpoc, CSpoc, LYEpoc, REpoc, CEpoc, Ppoc: all of the first layer each time)
    let one = [0u8, 0, 0, 1, 33, 1, 0];
    let marker = [&[0xff, 0x5f][..], &(2 + 7 * 9000u16).to_be_bytes(), &one.repeat(9000)].concat();
    // every precinct of it is sent, empty
    let parts = vec![(0u16, vec![], vec![0u8; 256 * 256])];
    let s = Says { size: [256, 256, 0, 0, 256, 256, 0, 0], layers: 2, precinct: Some(0), main: marker.repeat(60), parts, ..Says::default() };
    let (mb, r) = s.costs(10);
    assert!(mb < 64, "{mb} MB: {r:?}");
}
/// Coordinates at the end of what 32 bits hold, samples of more bits than a sample has, a region of interest that is shifted out of every number: no panic,
/// and no picture of nothing.
#[test]
fn the_largest_numbers_are_numbers() {
    let e = u32::MAX;
    let s = Says { size: [e, e, e - 64, e - 64, e, e, 0, 0], ..Says::default() };
    let _ = s.costs(20);
    for (w, h) in [(e, 64), (1, e), (64, 64)] {
        let _ = Says { size: [e, e, e - 63, e - 63, w, h, e - 63, e - 63], levels: 5, ..Says::default() }.costs(20);
    }
    for bits in [31u8, 37, 127] {
        assert!(pn_j2k::info(&Says { comps: vec![[bits, 1, 1]], ..Says::default() }.bytes()).is_err(), "{} bits", bits + 1);
    }
    // a region of interest that is shifted above what a sample holds (RGN): the picture is damaged, and not another one that is said to be whole
    let d: Vec<i32> = (0..64 * 64).map(|i| i * 7919 % 256).collect();
    let pic = pn_j2k::Picture { width: 64, height: 64, planes: vec![pn_j2k::Plane { data: &d, dx: 1, dy: 1, bits: 8, signed: false }] };
    for ht in [false, true] {
        let s = pn_j2k::Settings { ht, rsiz: if ht { 0x4000 } else { 0 }, mct: false, ..Default::default() };
        let b = pn_j2k::encode(&pic, &s).unwrap();
        let at = pn_j2k::header::read_main(&b).unwrap().start;
        for shift in [40u8, 247, 255] {
            let b = [&b[..at], &[0xff, 0x5e, 0, 5, 0, 0, shift], &b[at..]].concat();
            let r = pn_j2k::decode(&b, &Default::default()).map(|i| i.damaged);
            assert!(r.is_err() || r == Ok(1), "HT {ht}, shifted by {shift}: {r:?}");
        }
    }
}
