//! Dolby Vision of profile 8.4 (cm-dv84): what the encoder of the system makes for HLG, and what the movie says of it.
mod common;
use common::*;
use pn_base::*;
use pn_media::*;

/// A picture of 10 bits whose light changes from frame to frame.
fn fill(pb: &mut NewPixelBuffer, n: i64) {
    for p in 0..pb.planes() {
        let (w, h) = (pb.plane_size(p).0 as usize, pb.plane_size(p).1 as usize);
        pb.map_write(p, |d, bpr| {
            for (y, row) in d.chunks_mut(bpr).take(h).enumerate() {
                for x in 0..if p == 0 { w } else { w * 2 } {
                    let v = if p > 0 { 512 } else { 120 + (x + y * 2 + n as usize * 24) % 760 };
                    row[x * 2..x * 2 + 2].copy_from_slice(&((v as u16) << 6).to_le_bytes())
                }
            }
        })
        .unwrap();
    }
}
/// What the reader of macOS (AVFoundation, by `swift`) says of a movie: the kind of its pictures, whether they are HDR, the configuration of Dolby Vision that it found in
/// the sample entry, how many pictures it decodes. None: no swift here.
fn as_macos_reads(f: &std::path::Path) -> Option<String> {
    let script = r#"
        import AVFoundation
        // (whoever waits for ever is told)
        DispatchQueue.global().asyncAfter(deadline: .now() + 120) { exit(3) }
        let done = DispatchSemaphore(value: 0)
        Task {
            do {
                let a = AVURLAsset(url: URL(fileURLWithPath: CommandLine.arguments[1]))
                let t = try await a.loadTracks(withMediaType: .video)[0]
                let f = try await t.load(.formatDescriptions)[0]
                let c = CMFormatDescriptionGetMediaSubType(f)
                let kind = String(bytes: [24, 16, 8, 0].map { UInt8(truncatingIfNeeded: c >> $0) }, encoding: .ascii)!
                let hdr = try await t.load(.mediaCharacteristics).contains(.containsHDRVideo)
                let r = try AVAssetReader(asset: a)
                let v = AVAssetReaderTrackOutput(track: t, outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange])
                r.add(v)
                _ = r.startReading()
                var n = 0
                while let b = v.copyNextSampleBuffer() { if CMSampleBufferGetImageBuffer(b) != nil { n += 1 } }
                let atoms = CMFormatDescriptionGetExtension(f, extensionKey: kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms) as? [String: Any]
                let dv = (atoms?["dvvC"] as? Data).map { "\($0[2] >> 1).\($0[4] >> 4)" } ?? "none"
                print(kind, hdr, dv, n)
                exit(0)
            } catch { print(error); exit(1) }
        }
        done.wait()
"#;
    let s = f.with_extension("swift");
    std::fs::write(&s, script).unwrap();
    let o = std::process::Command::new("/usr/bin/swift").arg("-suppress-warnings").arg(&s).arg(f).output().ok()?;
    std::fs::remove_file(&s).unwrap();
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}
#[test]
#[ignore = "uses the hardware encoder (tools/qa/encoder.py)"]
fn hlg_has_the_metadata_of_profile_8_4() {
    let _turn = encoder();
    home();
    let d = dir().join("out");
    std::fs::create_dir_all(&d).unwrap();
    for (dolby, ext) in [(true, "mov"), (true, "mp4"), (false, "mov")] {
        let p = d.join(format!("dv84-{dolby}-{}.{ext}", std::process::id()));
        let s = WriterSettings { codec: VideoCodec::Hevc10, width: 1920, height: 1080, rate: FrameRate::new(30, 1), bitrate: 12_000_000, primaries: 9, transfer: 18, matrix: 9, dolby_vision: dolby, audio: AudioCodec::None, ..Default::default() };
        let mut w = create_writer(&p, &s).unwrap();
        for n in 0..24 {
            let mut pb = w.pixel_buffer().unwrap();
            fill(&mut pb, n);
            w.append_video(n, pb.freeze()).unwrap()
        }
        w.finish().unwrap();
        let c = pn_demux::open(&p).unwrap();
        let t = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
        let (mut rpu, mut kinds) = (0, std::collections::BTreeSet::new());
        for x in t.samples.iter() {
            let b = c.read_sample(t, x).unwrap();
            let mut at = 0;
            let mut has = false;
            while at + 6 <= b.len() {
                let n = u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as usize;
                let kind = b[at + 4] >> 1 & 63;
                kinds.insert(kind);
                has |= kind == 62;
                at += 4 + n
            }
            rpu += has as usize
        }
        let config = t.atoms.iter().find(|a| a.0 == "dvvC").map(|a| a.1.clone());
        println!("{dolby} {ext}: {:02x?}, {rpu} of {} pictures have metadata, NAL units {kinds:?}", config.as_ref().map(|c| &c[..5]), t.samples.len());
        assert_eq!(rpu, if dolby { 24 } else { 0 }, "a picture of 24 has none, or one that was not asked for");
        assert_eq!(probe(&p).unwrap().meta.get("video.dolby_vision").map(String::as_str), dolby.then_some("8.4"));
        if let Some(c) = config.as_ref().filter(|_| dolby) {
            // (Dolby Vision Streams Within the ISO Base Media File Format, DOVIDecoderConfigurationRecord: version 1.0, profile 8, 1080p of 30 frames is level 4; metadata and
            // a base layer, no enhancement layer; the base layer is HLG: 4)
            assert_eq!((c.len(), c[0], c[2] >> 1, (c[2] & 1) << 5 | c[3] >> 3, c[3] & 7, c[4] >> 4), (24, 1, 8, 4, 0b101, 4), "{c:02x?}");
        }
        assert_eq!(config.is_some(), dolby);
        match as_macos_reads(&p) {
            Some(x) => assert_eq!(x, format!("hvc1 true {} 24", if dolby { "8.4" } else { "none" }), "{ext}"),
            None => pn_base::skips::missing("swift"),
        }
        std::fs::remove_file(&p).unwrap();
    }
}
