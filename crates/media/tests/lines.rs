//! Pictures that Pounce keeps of H.264 that it decodes itself (fields of 10 bits): they are counted as those of the cache are, they have their share of it, what is
//! not played gives its own up, and with little room the pictures are the same.
mod common;
use common::*;
use pn_media::*;
use std::time::Duration;

const W: u32 = 640;
const H: u32 = 352;
fn clip(n: u32) -> Option<std::path::PathBuf> {
    let src = format!("{},hue=h={},tinterlace=mode=interleave_top,setfield=tff", source(W, H, "50", 56), n * 90);
    make(&format!("lines-{n}-28.mxf"), |o| {
        drop(run(
            "ffmpeg",
            &["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-pix_fmt", "yuv422p10le", "-c:v", "libx264", "-preset", "veryfast", "-crf", "16", "-bf", "2", "-flags", "+ildct+ilme", "-field_order", "tt", "-x264-params", "tff=1:keyint=12:min-keyint=12:scenecut=0", o],
        ))
    })
}
fn sum(f: &VideoFrame) -> u64 {
    let mut s = 0xcbf2_9ce4_8422_2325u64;
    for plane in 0..2 {
        f.pb.map_read(plane, |d, row| {
            for y in 0..H as usize {
                for b in &d[y * row..][..W as usize * 2] {
                    s = (s ^ *b as u64).wrapping_mul(0x100_0000_01b3);
                }
            }
        })
        .unwrap();
    }
    s
}
#[test]
fn pictures_that_are_kept_are_counted() {
    home();
    let Some(files) = (0..3).map(clip).collect::<Option<Vec<_>>>() else { return };
    let open = |k: usize| open_video(&files[k], 0, OpenOptions::default()).unwrap();
    let all = |s: &std::sync::Arc<dyn VideoSource>, list: &[i64]| -> Vec<u64> { list.iter().map(|i| sum(&s.get(*i).unwrap())).collect() };
    // what is left when every picture of the cache is gone
    let beside = || {
        cache::clear();
        cache::stats().bytes
    };
    let forwards: Vec<i64> = (0..28).collect();
    assert_eq!(beside(), 0);
    let clips: Vec<_> = (0..3).map(open).collect();
    assert!(clips.iter().all(|c| c.frame_count() == 28 && !c.is_hardware()));
    let want: Vec<Vec<u64>> = clips.iter().map(|c| all(c, &forwards)).collect();
    let picture = (W * H * 4) as u64;
    let three = beside();
    println!("{} pictures of {} MB in three clips", three / picture, picture >> 20);
    assert!(three > picture * 30 && three < picture * 3 * 3 * 22, "{three}");
    // a share of a small budget: what is being played keeps what it needs, what is not played gives up its own
    cache::set_budget(32 << 20);
    let room = (32u64 << 20) / 4;
    std::thread::sleep(Duration::from_millis(2300));
    let _ = all(&clips[2], &[0, 1, 2]);
    let one = beside();
    println!("{} pictures with little room ({})", one / picture, room / picture);
    assert!(one <= room, "{one} of {room}");
    // the pictures are the same, forwards, backwards and at random, by turns
    let backwards: Vec<i64> = (0..28).rev().collect();
    let hops: Vec<i64> = (0..28).map(|k| k * 17 % 28).collect();
    for order in [&forwards, &backwards, &hops] {
        for (c, w) in clips.iter().zip(&want) {
            cache::clear();
            assert!(order.iter().zip(all(c, order)).all(|(i, s)| w[*i as usize] == s));
        }
        assert!(beside() < room + 3 * 12 * picture, "{order:?}: {}", beside() / picture);
    }
    // a clip that is closed is not counted any more
    drop(clips);
    // (who decoded lets go of it a moment later)
    let t = std::time::Instant::now();
    while beside() > 0 && t.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(beside(), 0);
    cache::set_budget(0);
}
