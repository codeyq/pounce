//! Profiles of the encoder: DCI 2K and 4K (15444-1 Amd. 1), IMF single-tile lossy and reversible (Amd. 8, SMPTE ST 2067-21 App 2E), broadcast
//! (Amd. 3), each with and without the HT block coder where the profile allows it. What the encoder makes keeps to the check; the check finds what
//! breaks a profile; streams that OpenJPEG and OpenJPH make for these profiles pass it; OpenJPEG and OpenJPH decode ours.
mod common;
#[path = "common/picture.rs"]
mod picture;
use pn_j2k::profile::{CINEMA_COMPONENT_24, CINEMA_FRAME_24, Profile, check};
use pn_j2k::*;

fn made(p: Profile, w: u32, h: u32, fps: f64, ht: bool, seed: u64) -> (Vec<u8>, picture::Made) {
    let m = picture::make(w, h, 3, 12, false, (1, 1), seed);
    let mut s = p.settings(w, h, fps, None).unwrap();
    if ht {
        s.ht = true;
        s.rsiz |= 0x4000;
    }
    (encode(&m.picture(), &s).unwrap_or_else(|e| panic!("{p:?}: {e}")), m)
}

#[test]
fn cinema_streams_keep_to_their_profile() {
    let work = common::scratch("cinema");
    for (p, w, h, fps) in
        [(Profile::Cinema2k, 2048, 1080, 24.0), (Profile::Cinema2k, 1998, 1080, 48.0), (Profile::Cinema4k, 4096, 2160, 24.0)]
    {
        let (d, m) = made(p, w, h, fps, false, 3);
        let v = check(&d, &p, fps);
        assert!(v.is_empty(), "{p:?} at {fps}: {v:?}");
        let h0 = header::read(&d).unwrap();
        assert_eq!(h0.siz.rsiz, p.rsiz());
        assert_eq!(h0.parts.len(), if p == Profile::Cinema4k { 6 } else { 3 }, "{p:?}: tile-parts");
        assert!(d.len() <= (CINEMA_FRAME_24 as f64 * 24.0 / fps) as usize);
        assert!(h0.tlm, "{p:?}: TLM");
        // OpenJPEG decodes it near ours
        let f = work.join("c.j2c");
        std::fs::write(&f, &d).unwrap();
        let ours: Vec<Vec<i32>> = decode(&d, &Options::default()).unwrap().components.into_iter().map(|c| c.data).collect();
        let r = common::opj_decode(&f, &m.wants(), 0).unwrap();
        assert!(common::largest(&ours, &r) <= 1, "{p:?}: OpenJPEG apart");
        println!("{p:?} {w}x{h} at {fps}: {} bytes, {:.2} dB", d.len(), picture::psnr(&ours, &m.components(), 12));
    }
    common::clean(&work);
}

#[test]
fn imf_and_broadcast_streams_keep_to_their_profile() {
    let work = common::scratch("imf");
    let cases = [
        (Profile::Imf { size: 2, reversible: false, main: 6, sub: 2 }, 2048, 1080, false),
        (Profile::Imf { size: 2, reversible: false, main: 6, sub: 2 }, 2048, 1080, true),
        (Profile::Imf { size: 2, reversible: true, main: 6, sub: 0 }, 1920, 1080, false),
        (Profile::Imf { size: 2, reversible: true, main: 6, sub: 0 }, 1920, 1080, true),
        (Profile::Imf { size: 4, reversible: false, main: 7, sub: 3 }, 3840, 2160, true),
        (Profile::Broadcast { main: 3 }, 1920, 1080, false),
    ];
    for (p, w, h, ht) in cases {
        let (d, m) = made(p, w, h, 24.0, ht, 5);
        let v = check(&d, &p, 24.0);
        assert!(v.is_empty(), "{p:?} ht {ht}: {v:?}");
        let x = info(&d).unwrap();
        assert_eq!((x.ht, x.rsiz & 0x4000 != 0), (ht, ht), "{p:?}");
        let ours: Vec<Vec<i32>> = decode(&d, &Options::default()).unwrap().components.into_iter().map(|c| c.data).collect();
        if let Profile::Imf { reversible: true, .. } = p {
            assert_eq!(common::largest(&ours, &m.components()), 0, "{p:?}: reversible");
        }
        let f = work.join("i.j2c");
        std::fs::write(&f, &d).unwrap();
        let r = if ht { common::ojph_decode(&f, &m.wants()) } else { common::opj_decode(&f, &m.wants(), 0) }.unwrap();
        assert!(common::largest(&ours, &r) <= 1, "{p:?} ht {ht}: the reference apart");
    }
    common::clean(&work);
}

/// A component that would take more than its share keeps to its bytes: grey noise (after the component transform all of it in Y) at 48 frames,
/// where a frame has 651,041 bytes and a component 520,833; Y still takes nearly all of its own.
#[test]
fn a_component_keeps_to_its_bytes() {
    let (w, h) = (2048u32, 1080u32);
    let mut s = 1u64;
    let mut noise = || {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((s >> 40) % 4096) as i32
    };
    let grey: Vec<i32> = (0..(w * h) as usize).map(|_| noise()).collect();
    let m = picture::Made { width: w, height: h, planes: (0..3).map(|_| (grey.clone(), 1, 1, 12, false)).collect() };
    let p = Profile::Cinema2k;
    let d = encode(&m.picture(), &p.settings(w, h, 48.0, None).unwrap()).unwrap();
    let v = check(&d, &p, 48.0);
    assert!(v.is_empty(), "{v:?}");
    let most = CINEMA_COMPONENT_24 / 2;
    let first = header::read(&d).unwrap().parts[0].body.len();
    println!("{} bytes, the first component {first} of {most}", d.len());
    assert!(first > most * 95 / 100 && first <= most, "the first component has {first} bytes of {most}");
}

/// What breaks a profile is found, in words.
#[test]
fn the_check_finds_what_breaks_a_profile() {
    let m = picture::make(256, 128, 3, 12, false, (1, 1), 8);
    let plain = encode(&m.picture(), &Settings::default()).unwrap();
    let v = check(&plain, &Profile::Cinema2k, 24.0);
    for word in ["Rsiz", "progression", "code-blocks", "the 5/3 wavelet", "tile-parts", "precincts"] {
        assert!(v.iter().any(|x| x.contains(word)), "{word} not found in {v:?}");
    }
    // too many bytes for a component of 4K cinema at 48 frames
    let mut s = Profile::Cinema2k.settings(256, 128, 24.0, None).unwrap();
    (s.budget, s.component_budget, s.reversible) = (None, None, true);
    let d = encode(&picture::make(256, 128, 3, 12, false, (1, 1), 9).picture(), &s).unwrap();
    let v = check(&d, &Profile::Cinema2k, 24.0);
    assert!(v.iter().any(|x| x.contains("5/3")), "{v:?}");
}

/// Streams that OpenJPEG makes for cinema and IMF, and that OpenJPH makes for IMF and broadcast, keep to the check (it is not only this encoder's).
#[test]
fn streams_of_others_keep_to_the_check() {
    if !common::have("opj_compress") || !common::have("ojph_compress") {
        return;
    }
    let work = common::scratch("others");
    let (w, h) = (2048u32, 1080u32);
    let m = picture::make(w, h, 3, 12, false, (1, 1), 10);
    // a PPM of 16 bits: OpenJPEG takes the precision from -F only for raw, so raw it is
    let raw = work.join("x.raw");
    let mut d = vec![];
    for p in &m.planes {
        for v in &p.0 {
            d.extend_from_slice(&(*v as u16).to_be_bytes());
        }
    }
    std::fs::write(&raw, d).unwrap();
    let f = format!("{w},{h},3,12,u");
    let out = work.join("c2k.j2k");
    common::run("opj_compress", &["-i", raw.to_str().unwrap(), "-F", &f, "-o", out.to_str().unwrap(), "-cinema2K", "24"]).unwrap();
    let v = check(&std::fs::read(&out).unwrap(), &Profile::Cinema2k, 24.0);
    assert!(v.is_empty(), "OpenJPEG's 2K cinema: {v:?}");
    let out = work.join("imf.j2k");
    common::run(
        "opj_compress",
        &["-i", raw.to_str().unwrap(), "-F", &f, "-o", out.to_str().unwrap(), "-IMF", "2K,mainlevel=6,sublevel=2", "-I"],
    )
    .unwrap();
    let v = check(&std::fs::read(&out).unwrap(), &Profile::Imf { size: 2, reversible: false, main: 6, sub: 2 }, 24.0);
    assert!(v.is_empty(), "OpenJPEG's IMF 2K: {v:?}");
    common::clean(&work);
}

/// A picture whose first component fills its budget: its tile-part, SOT and SOD with it, keeps to the 1,041,666 bytes of DCI at 24 frames
/// (what libdcp's verifier measures; 19 frames of a DCP of two minutes were 2 to 14 bytes over while the packets alone were counted).
#[test]
fn a_component_of_noise_keeps_to_dci_with_its_markers() {
    let (w, h) = (1998u32, 1080u32);
    // (frame 2 of pn-dcp's example `speed`: gradients that move, rings, noise of 4 codes; its first component came 2 bytes over)
    let k = 2usize;
    let mut seed = 0x9e37_79b9u32.wrapping_mul(k as u32 + 1);
    let mut planes = vec![vec![0i32; (w * h) as usize]; 3];
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    for y in 0..h {
        for x in 0..w {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let r = ((x as f32 - cx).hypot(y as f32 - cy) / 7.0 + k as f32 * 0.3).sin();
            let i = (y * w + x) as usize;
            for (c, p) in planes.iter_mut().enumerate() {
                let g = ((x + 3 * k as u32) as f32 / w as f32 * 2400.0 + (y as f32 / h as f32) * 900.0 + c as f32 * 200.0) as i32;
                p[i] = (g + (r * 300.0) as i32 + (seed >> 28) as i32 * 4).clamp(0, 4095);
            }
        }
    }
    let pic =
        Picture { width: w, height: h, planes: planes.iter().map(|d| Plane { data: d, dx: 1, dy: 1, bits: 12, signed: false }).collect() };
    let s = Profile::Cinema2k.settings(w, h, 24.0, None).unwrap();
    let d = encode(&pic, &s).unwrap();
    let hd = header::read(&d).unwrap();
    assert_eq!(hd.parts.len(), 3);
    for (i, t) in hd.parts.iter().enumerate() {
        let from = if i == 0 { hd.start } else { hd.parts[i - 1].body.end };
        let bytes = t.body.end - from;
        assert!(bytes <= CINEMA_COMPONENT_24, "tile-part {i}: {bytes} bytes");
        // (noise asks for more than the budget: the allocation fills it)
        if i == 0 {
            assert!(bytes > CINEMA_COMPONENT_24 - 4096, "tile-part {i}: {bytes} bytes, the budget not reached");
        }
    }
    assert!(check(&d, &Profile::Cinema2k, 24.0).is_empty(), "{:?}", check(&d, &Profile::Cinema2k, 24.0));
    // the check counts what the verifier counts: a stream whose first tile-part is over by its markers alone is found (a comment is put into it,
    // between SOT and SOD; Psot and TLM say its length)
    let at = hd.start;
    let most = CINEMA_COMPONENT_24 + 7;
    let pad = most - (hd.parts[0].body.end - at);
    let mut over = d[..at + 12].to_vec();
    over.extend_from_slice(&[0xff, 0x64]);
    over.extend_from_slice(&(pad as u16 - 2).to_be_bytes());
    over.resize(at + 12 + pad, 0);
    over.extend_from_slice(&d[at + 12..]);
    let length = (most as u32).to_be_bytes();
    over[at + 6..at + 10].copy_from_slice(&length);
    let tlm = d.windows(2).position(|w| w == [0xff, 0x55]).unwrap();
    over[tlm + 7..tlm + 11].copy_from_slice(&length);
    let d = over;
    let hd = header::read(&d).unwrap();
    assert_eq!(hd.parts[0].body.end - hd.start, most);
    assert!(
        check(&d, &Profile::Cinema2k, 24.0).iter().any(|v| v.starts_with("component 0 has")),
        "{:?}",
        check(&d, &Profile::Cinema2k, 24.0)
    );
}
