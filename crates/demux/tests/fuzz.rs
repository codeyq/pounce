//! Mutation fuzzing: no panic, no hang (> 2 s), no over-allocation (> 256 MB). `FUZZ_N` overrides the number of mutations, `FUZZ_SEED` the seed.
mod common;
#[path = "common/bmff.rs"]
mod bmff;
use pn_demux::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

thread_local! {
    static CUR: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
}
/// Counts live bytes per thread (the parser is single-threaded).
struct Counting;
fn count(d: isize) {
    let _ = CUR.try_with(|c| {
        let v = c.get() + d;
        c.set(v);
        let _ = PEAK.try_with(|p| if v > p.get() { p.set(v) });
    });
}
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 { count(l.size() as isize); unsafe { System.alloc(l) } }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) { count(-(l.size() as isize)); unsafe { System.dealloc(p, l) } }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 { count(l.size() as isize); unsafe { System.alloc_zeroed(l) } }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 { count(n as isize - l.size() as isize); unsafe { System.realloc(p, l, n) } }
}
#[global_allocator]
static A: Counting = Counting;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize { if n == 0 { 0 } else { (self.next() >> 11) as usize % n } }
}
/// Everything a consumer does with a file.
fn exercise(p: &Path) {
    if let Ok(c) = open(p) {
        for t in &c.tracks {
            if t.kind == Kind::Video {
                let ix = frame_index(t);
                for s in [0, 1, ix.frames.len() / 2, ix.frames.len()] {
                    if let Some(f) = ix.frames.get(s) {
                        assert!(ix.at(f.1).is_some());
                        assert!((ix.sync_before(f.0) as usize) < t.samples.len());
                        assert!((f.0 as usize) < t.samples.len());
                    }
                }
            }
            for s in t.samples.iter().filter(|_| t.ts.is_none()) {
                assert!(s.offset.checked_add(s.size as u64).is_some_and(|e| e <= c.reader.len), "sample outside the file");
            }
            for s in t.samples.iter().take(3) {
                let _ = c.read_sample(t, s);
            }
        }
    }
    let _ = probe(p);
}
const VALUES: [u32; 14] = [0, 1, 2, 7, 8, 15, 16, 0xff, 0xffff, 0x7fff_ffff, 0x8000_0000, 0xffff_ffff, 0xffff_fff8, 0x0100_0000];
/// Byte ranges worth mutating: everything outside big media payloads.
fn hot(name: &str, b: &[u8]) -> Vec<(usize, usize)> {
    let mut o = vec![];
    if name.ends_with("mp4") || name.ends_with("mov") || name.ends_with("m4a") {
        let mut p = 0;
        while p + 8 <= b.len() {
            let n = (u32::from_be_bytes(b[p..p + 4].try_into().unwrap()) as usize).clamp(8, b.len() - p);
            o.push(if &b[p + 4..p + 8] == b"mdat" { (p, p + 16) } else { (p, p + n) });
            p += n;
        }
    } else {
        o.push((0, b.len().min(16384)));
        o.push((b.len().saturating_sub(8192), b.len()));
    }
    o
}
fn fuzz(corpus: &[(String, Vec<u8>)], total: usize, seed: u64) {
    std::panic::set_hook(Box::new(|_| {}));
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::<String>::new());
    let stats = Mutex::new((0f64, 0isize, String::new(), String::new()));
    let threads = common::workers();
    std::thread::scope(|sc| {
        for th in 0..threads {
            let (next, failures, stats) = (&next, &failures, &stats);
            sc.spawn(move || {
                let dir = common::dir().join("fuzz");
                std::fs::create_dir_all(&dir).unwrap();
                let mut cur: Option<(usize, std::fs::File, std::path::PathBuf)> = None;
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= total || failures.lock().unwrap().len() > 8 {
                        break;
                    }
                    let mut r = Rng((seed.wrapping_add(i as u64 + 1)).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
                    for _ in 0..4 {
                        r.next();
                    }
                    let k = i * corpus.len() / total;
                    let (name, base) = &corpus[k];
                    if cur.as_ref().is_none_or(|c| c.0 != k) {
                        let p = dir.join(format!("{}-{th}-{name}", std::process::id()));
                        std::fs::write(&p, base).unwrap();
                        let f = std::fs::OpenOptions::new().read(true).write(true).open(&p).unwrap();
                        if let Some(c) = cur.take() {
                            let _ = std::fs::remove_file(c.2);
                        }
                        cur = Some((k, f, p));
                    }
                    let (_, f, p) = cur.as_ref().unwrap();
                    // mutate
                    let ranges = hot(name, base);
                    let mut patches: Vec<(usize, Vec<u8>)> = vec![];
                    let mut cut = None;
                    for _ in 0..1 + r.below(6) {
                        let (a, b) = if r.below(8) == 0 { (0, base.len()) } else { ranges[r.below(ranges.len())] };
                        let at = a + r.below(b.saturating_sub(a).max(1));
                        match r.below(10) {
                            0..=2 => patches.push((at, vec![r.next() as u8])),
                            3..=5 => patches.push((at, VALUES[r.below(VALUES.len())].to_be_bytes().to_vec())),
                            6 => patches.push((at & !3, (base.len() as u32).wrapping_add(r.below(64) as u32).to_be_bytes().to_vec())),
                            7 => {
                                let n = 1 + r.below(64);
                                let from = r.below(base.len());
                                patches.push((at, base[from..(from + n).min(base.len())].to_vec()));
                            }
                            8 => patches.push((at, vec![if r.below(2) == 0 { 0 } else { 0xff }; 1 + r.below(32)])),
                            _ => cut = Some(r.below(base.len())),
                        }
                    }
                    for (at, v) in &patches {
                        let n = v.len().min(base.len() - (*at).min(base.len()));
                        f.write_all_at(&v[..n], *at as u64).unwrap();
                    }
                    if let Some(n) = cut {
                        f.set_len(n as u64).unwrap();
                    }
                    let base_mem = CUR.with(|c| c.get());
                    PEAK.with(|p| p.set(base_mem));
                    let (t, w) = (common::cpu(), Instant::now());
                    let res = std::panic::catch_unwind(|| exercise(p));
                    let (secs, peak) = ((common::cpu() - t).max(w.elapsed().as_secs_f64() / 20.), PEAK.with(|p| p.get()) - base_mem);
                    {
                        let mut s = stats.lock().unwrap();
                        if secs > s.0 {
                            (s.0, s.2) = (secs, format!("#{i} {name}"));
                        }
                        if peak > s.1 {
                            (s.1, s.3) = (peak, format!("#{i} {name}"));
                        }
                    }
                    if res.is_err() || secs > 2.0 || peak > 256 << 20 {
                        let why = match res {
                            Err(e) => format!("panic: {}", e.downcast_ref::<String>().map(String::as_str).or(e.downcast_ref::<&str>().copied()).unwrap_or("?")),
                            Ok(()) => format!("{secs:.2} s, {} MB", peak >> 20),
                        };
                        let keep = dir.join(format!("fail-{i}-{name}"));
                        let _ = std::fs::copy(p, &keep);
                        failures.lock().unwrap().push(format!("#{i} {name}: {why} ({})", keep.display()));
                    }
                    // restore
                    if let Some(n) = cut {
                        f.set_len(base.len() as u64).unwrap();
                        f.write_all_at(&base[n..], n as u64).unwrap();
                    }
                    for (at, v) in &patches {
                        let at = (*at).min(base.len());
                        f.write_all_at(&base[at..(at + v.len()).min(base.len())], at as u64).unwrap();
                    }
                }
                if let Some(c) = cur.take() {
                    let _ = std::fs::remove_file(c.2);
                }
            });
        }
    });
    let _ = std::panic::take_hook();
    let f = failures.into_inner().unwrap();
    let s = stats.into_inner().unwrap();
    eprintln!("{total} mutations of {} files: slowest {:.0} ms ({}), largest allocation {:.1} MB ({})", corpus.len(), s.0 * 1e3, s.2, s.1 as f64 / (1 << 20) as f64, s.3);
    assert!(f.is_empty(), "{}", f.join("\n"));
}
fn corpus() -> Vec<(String, Vec<u8>)> {
    use bmff::*;
    let mut o: Vec<(String, Vec<u8>)> = vec![];
    // hand-built: every box type we know
    let v: Vui = Some((true, 9, 18, 9));
    let mut t = video(hevc_entry(10, 1, 640, 360, v, &[&colr_nclx(9, 18, 9, true), &bx(b"pasp", &[&u32s(&[4, 3])]), &bx(b"clap", &[&u32s(&[600, 1, 300, 1, 0, 1, 0, 1])]), &bx(b"mdcv", &[&[1; 24]]), &bx(b"clli", &[&[1; 4]]), &bx(b"fiel", &[&[2, 9]]), &bx(b"logs", &[b"com.apple.rec2020.apple-log"])]), 30000, 1001, 60, 64, 640, 360);
    t.ctts = (0..60).map(|i| (1, [2002u32, 5005, 2002, 0][i % 4])).collect();
    t.stss = Some(vec![1, 13, 25, 37, 49]);
    t.elst = vec![(1001, -1), (30030, 2002), (3003, 40040)];
    t.stsc = vec![[1, 10, 1], [4, 15, 1]];
    t.chunks = vec![64, 1100, 2200, 3300, 4400];
    let mut a = T { id: 2, handler: *b"soun", ts: 48000, dur: 4000, entry: sound(b"sowt", 2, 16, 48000, &[&fbx(b"chan", 0, 0, &[&u32s(&[101 << 16 | 2, 0, 0])])]), stts: vec![(1000, 1)], uniform: 4, count: 1000, stsc: vec![[1, 500, 1]], chunks: vec![64, 3000], ..Default::default() };
    a.elst = vec![(100, 48), (300, 480)];
    let tc = T { id: 3, handler: *b"tmcd", ts: 30000, dur: 6006, entry: plain_entry(b"tmcd", &cat(&[&[0; 4], &u32s(&[1, 30000, 1001]), &[30, 0], &bx(b"name", &[&u16s(&[4, 0]), b"R007"])])), stts: vec![(1, 6006)], uniform: 4, count: 1, stsc: vec![[1, 1, 1]], chunks: vec![64], ..Default::default() };
    let dj = cat(&[&pmsg(1, &[&pmsg(1, &[&pmsg(1, &[b"dvtm_Mini4_Pro.proto"]), &pmsg(10, &[b"DJI Mini4 Pro"])])]), &pmsg(2, &[&pmsg(2, &[&pmsg(4, &[&pint(1, 19)])])]), &pmsg(3, &[&pmsg(2, &[&pmsg(7, &[&pf32(1, 200.)]), &pmsg(10, &[&pmsg(1, &[&pvar(1), &pvar(500)])])]), &pmsg(3, &[&pmsg(4, &[&pmsg(1, &[&pint(1, 1), &pf64(2, 59.), &pf64(3, 18.)])])])])]);
    let md = meta_track(4, b"djmd", dj.len() as u32, 64);
    let nctg = cat(&[&u32s(&[2]), &u16s(&[2, 10]), b"NIKON Z f\0", &u32s(&[0x110_829a]), &u16s(&[5, 1]), &u32s(&[1, 125])]);
    let udta = bx(b"udta", &[&ilst_text(&[(b"\xa9too", "DJI Mini4 Pro"), (b"\xa9xyz", "+1.0+2.0/")]), &bx(b"NCDT", &[&bx(b"NCTG", &[&nctg])]), &bx(b"\xa9mak", &[&u16s(&[5, 0x55c4]), b"Apple"]), &fbx(b"loci", 0, 0, &[&[0, 0, b'x', 0, 0], &u32s(&[1 << 16, 2 << 16])]), &bx(b"GPMF", &[b"DEVC\0\x01\0\x10PTCLc\x01\0\x04FLAT"])]);
    let canon = bx(b"uuid", &[&[0x85, 0xc0, 0xb6, 0x87, 0x82, 0x0f, 0x11, 0xe0, 0x81, 0x11, 0xf4, 0xce, 0x46, 0x2b, 0x6a, 0x48], &bx(b"CNOP", &[&bx(b"CNLG", &[&u32s(&[1, 2])])])]);
    let nrtm = fbx(b"meta", 0, 0, &[&hdlr(b"nrtm"), &fbx(b"xml ", 0, 0, &[b"<NonRealTimeMeta><LtcChangeTable tcFps=\"30\" halfStep=\"true\"><LtcChange frameCount=\"0\" value=\"44030201\" status=\"increment\"/></LtcChangeTable><Device manufacturer=\"Sony\" modelName=\"ILCE-7RM5\"/><Item name=\"CaptureGammaEquation\" value=\"s-log3\"/></NonRealTimeMeta>"])]);
    o.push(("hand.mov".into(), file(b"qt  ", &dj, &moov(30000, 60060, &[t, a, tc, md], &[&udta, &canon, &qt_keys(&[("com.apple.quicktime.make", "Apple"), ("com.arri.camera.ColorGammaSxS", "LOG-C")])]), &[&nrtm])));
    if common::have_ffmpeg() {
        let x = "-c:v libx264 -preset ultrafast -threads 1 -pix_fmt yuv420p";
        let v = "-f lavfi -i testsrc2=s=64x64:r=24:d=1 -f lavfi -i sine=r=48000:d=1";
        for (n, a) in [
            ("fz_b.mp4", format!("{v} {x} -bf 2 -g 8 -c:a aac")),
            ("fz_frag.mp4", format!("{v} {x} -bf 2 -g 8 -c:a aac -movflags frag_keyframe+empty_moov")),
            ("fz_dash.mp4", format!("{v} {x} -bf 2 -g 8 -c:a aac -movflags dash+frag_keyframe+delay_moov+default_base_moof")),
            ("fz_pcm.mov", format!("{v} {x} -bf 2 -g 8 -c:a pcm_s24le -timecode 01:00:00:00")),
            ("fz_alac.m4a", "-f lavfi -i sine=r=48000:d=1 -c:a alac".to_string()),
            ("fz_hevc.mp4", "-f lavfi -i testsrc2=s=64x64:r=24:d=1 -c:v libx265 -preset ultrafast -x265-params log-level=error:pools=1:frame-threads=1:keyint=8:bframes=2 -pix_fmt yuv420p10le -tag:v hev1".into()),
            ("fz_prores.mov", "-f lavfi -i testsrc2=s=64x64:r=24:d=0.3 -c:v prores_ks -profile:v 4 -pix_fmt yuva444p10le -timecode 01:00:00:00".into()),
            ("fz_mpeg2.mxf", "-f lavfi -i testsrc2=s=128x64:r=25:d=0.6 -f lavfi -i sine=r=48000:d=0.6 -c:v mpeg2video -bf 2 -g 6 -b:v 1M -c:a pcm_s16le".into()),
            ("fz_avc.mxf", "-f lavfi -i testsrc2=s=64x64:r=30000/1001:d=0.6 -f lavfi -i sine=r=48000:d=0.6 -c:v libx264 -preset veryfast -threads 1 -pix_fmt yuv420p -g 6 -bf 2 -c:a pcm_s24le".into()),
            ("fz_opatom.mxf", "-f lavfi -i sine=r=48000:d=0.6 -c:a pcm_s16le -f mxf_opatom".into()),
            ("fz.mkv", format!("{v} {x} -bf 2 -g 8 -c:a aac -cluster_time_limit 200")),
            ("fz_live.webm", "-f lavfi -i testsrc2=s=64x64:r=24:d=1 -f lavfi -i sine=r=48000:d=1 -c:v libvpx-vp9 -deadline realtime -cpu-used 8 -g 12 -c:a libopus -live 1".into()),
            ("fz.ts", format!("{v} {x} -bf 2 -g 8 -c:a aac")),
            ("fz.m2ts", format!("{v} -c:v mpeg2video -bf 2 -g 8 -b:v 300k -c:a ac3 -f mpegts -mpegts_m2ts_mode 1")),
            ("fz.wav", "-f lavfi -i sine=r=8000:d=0.2 -c:a pcm_s24le -write_bext 1 -metadata time_reference=1000 -metadata title=x".into()),
            ("fz_rf64.wav", "-f lavfi -i sine=r=8000:d=0.2 -c:a pcm_s16le -rf64 always".into()),
            ("fz.aiff", "-f lavfi -i sine=r=8000:d=0.2 -c:a pcm_s24be".into()),
            ("fz.caf", "-f lavfi -i sine=r=48000:d=0.5 -c:a alac".into()),
            ("fz.flac", "-f lavfi -i sine=r=8000:d=0.2 -c:a flac -metadata title=x".into()),
            ("fz.mp3", "-f lavfi -i sine=r=44100:d=0.4 -c:a libmp3lame -q:a 5 -metadata title=x".into()),
            ("fz.aac", "-f lavfi -i sine=r=44100:d=0.4 -c:a aac".into()),
            ("fz.opus", "-f lavfi -i sine=r=48000:d=2 -c:a libopus -b:a 256k".into()),
            ("fz.ogg", "-f lavfi -i sine=r=48000:d=2 -ac 2 -c:a libvorbis".into()),
            ("fz_vorbis.mkv", "-f lavfi -i sine=r=48000:d=1 -c:a libvorbis".into()),
            ("fz.ac3", "-f lavfi -i sine=r=48000:d=1 -c:a ac3".into()),
            ("fz.eac3", "-f lavfi -i sine=r=48000:d=1 -c:a eac3".into()),
        ] {
            let p = common::make(n, &a).unwrap();
            o.push((n.into(), std::fs::read(p).unwrap()));
        }
    }
    o
}
/// Crafted files that claim far more than they hold, some of them sparse and huge.
#[test]
fn crafted() {
    use bmff::*;
    let dir = common::dir().join("crafted");
    std::fs::create_dir_all(&dir).unwrap();
    let run = |name: &str, head: &[u8], len: u64| {
        let p = dir.join(name);
        std::fs::write(&p, head).unwrap();
        std::fs::OpenOptions::new().write(true).open(&p).unwrap().set_len(len.max(head.len() as u64)).unwrap();
        let base = CUR.with(|c| c.get());
        PEAK.with(|p| p.set(base));
        let (t, w) = (common::cpu(), Instant::now());
        exercise(&p);
        let (secs, mb) = ((common::cpu() - t).max(w.elapsed().as_secs_f64() / 20.), (PEAK.with(|p| p.get()) - base) >> 20);
        std::fs::remove_file(&p).unwrap();
        eprintln!("{name}: {secs:.3} s, {mb} MB");
        assert!(secs < if cfg!(debug_assertions) { 4.0 } else { 2.0 } && mb < 256, "{name}: {secs:.2} s, {mb} MB");
    };
    let vid = |uniform: u32, count: u32, stsc: Vec<[u32; 3]>, chunks: Vec<u64>| T { uniform, count, stsc, chunks, sizes: vec![], stts: vec![(count, 1)], ..video(visual(b"avc1", 64, 64, &[&avcc(&avc_sps(100, 8, 1, 4, 4, None))]), 24, 1, 1, 64, 64, 64) };
    let mov = |t: &[T], extra: &[&[u8]]| cat(&[&ftyp(b"isom"), &moov(24, 1, t, extra)]);
    const G: u64 = 1 << 30;
    // 4 billion one-byte samples in overlapping chunks
    run("samples.mp4", &mov(&[vid(1, u32::MAX, vec![[1, u32::MAX, 1]], vec![0; 1000])], &[]), 50 * G);
    run("small.mp4", &mov(&[vid(1, u32::MAX, vec![[1, u32::MAX, 1]], vec![0; 1000])], &[]), 0);
    // PCM with billions of frames, every chunk the whole file
    let pcm = T { id: 2, handler: *b"soun", ts: 48000, dur: 1, entry: sound(b"sowt", 2, 16, 48000, &[]), stts: vec![(u32::MAX, 1)], uniform: 4, count: u32::MAX, stsc: vec![[1, u32::MAX, 1]], chunks: vec![0; 100_000], ..Default::default() };
    run("pcm.mov", &mov(std::slice::from_ref(&pcm), &[]), 50 * G);
    // the same movie header in 200 tracks
    run("tracks.mp4", &mov(&(0..200).map(|i| T { id: i + 1, ..vid(1, 1 << 20, vec![[1, 1 << 20, 1]], vec![0]) }).collect::<Vec<_>>(), &[]), G);
    // fragments: billions of default-size samples
    let trex = bx(b"mvex", &[&fbx(b"trex", 0, 0, &[&u32s(&[1, 1, 1, 1, 0])])]);
    let frag = |n: u32, size: u32| bx(b"moof", &[&bx(b"traf", &[&fbx(b"tfhd", 0, 0x2_0000, &[&u32s(&[1])]), &fbx(b"trun", 0, 1, &[&u32s(&[n, 0])])]), &vec![0; size as usize]]);
    let init = mov(&[T { stts: vec![], sizes: vec![], chunks: vec![], stsc: vec![], ..vid(0, 0, vec![], vec![]) }], &[&trex]);
    run("frag.mp4", &cat(&[&init, &frag(u32::MAX, 0)]), 50 * G);
    run("frags.mp4", &cat(&[&init, &(0..20_000).flat_map(|_| frag(1000, 0)).collect::<Vec<_>>()]), G);
    // thousands of edit list segments, each the whole track
    run("edits.mp4", &mov(&[T { elst: vec![(1 << 30, 0); 60_000], ..vid(4, 100_000, vec![[1, 100_000, 1]], vec![0]) }], &[]), G);
    run("pcm_edits.mov", &mov(&[T { elst: (0..60_000).map(|i| (1, (i * 7) % 1000)).collect(), ..pcm }], &[]), G);
    // empty boxes to the horizon, zeros, 0xff
    run("boxes.mp4", &cat(&[&ftyp(b"isom"), &(0..2_000_000).flat_map(|_| [0, 0, 0, 8, b'f', b'r', b'e', b'e']).collect::<Vec<u8>>()]), 0);
    run("zeros.mp4", &ftyp(b"isom"), 100 * G);
    run("ff.bin", &vec![0xff; 4 << 20], 0);
    run("tags.mov", &cat(&[&ftyp(b"qt  "), &bx(b"moov", &[&mvhd(1, 1, 1), &bx(b"udta", &[&(0..200_000).flat_map(|_| bx(b"\xa9nam", &[&[0, 2, 0, 0, b'x', b'y']])).collect::<Vec<u8>>()])])]), 0);
    // Matroska: a cluster of two-byte elements, unknown sizes
    let ebml = [0x1a, 0x45, 0xdf, 0xa3, 0x80, 0x18, 0x53, 0x80, 0x67, 0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff];
    let trk = [0x16, 0x54, 0xae, 0x6b, 0x8f, 0xae, 0x8d, 0xd7, 0x81, 1, 0x83, 0x81, 1, 0x86, 0x85, b'V', b'_', b'V', b'P', b'9'];
    let cl = [0x1f, 0x43, 0xb6, 0x75, 0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff];
    run("junk.mkv", &cat(&[&ebml, &trk, &cl, &[0xec, 0x80].repeat(4 << 20)]), 0);
    run("blocks.mkv", &cat(&[&ebml, &trk, &cl, &[0xa3, 0x84, 0x81, 0, 0, 0x80].repeat(2 << 20)]), 0);
    run("clusters.mkv", &cat(&[&ebml, &trk, &cl.repeat(500_000)]), 0);
    // MXF: partitions of empty KLVs; transport stream of one PID
    let part = |t: u8| cat(&[&[6, 14, 0x2b, 0x34, 2, 5, 1, 1, 13, 1, 2, 1, 1, t, 4, 0, 88], &[0, 1, 0, 3], &[0; 84]]);
    run("klv.mxf", &cat(&[&part(2), &[6, 14, 0x2b, 0x34, 1, 1, 1, 2, 3, 1, 2, 16, 1, 0, 0, 0, 0].repeat(500_000)]), 0);
    let mut ts = [0xffu8; 188];
    ts[..5].copy_from_slice(&[0x47, 0x41, 0, 0x10, 0]);
    run("null.ts", &ts.repeat(100_000), 0);
}
#[test]
fn mutations() {
    let env = |k: &str, d: usize| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    fuzz(&corpus(), env("FUZZ_N", 120_000), env("FUZZ_SEED", 1) as u64);
}
