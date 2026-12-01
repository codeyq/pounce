//! Exact time, timecode, hashing, statistics scopes.
use crate::harness::*;
use pn_base::*;
use std::hint::black_box;

pub fn add(s: &mut Suite) {
    let rates = [
        FrameRate::new(24000, 1001),
        FrameRate::new(25, 1),
        FrameRate::new(30000, 1001),
        FrameRate::new(60, 1),
        FrameRate::new(120000, 1001),
    ];
    s.add(Weight::Cpu, "time.frames", "frame ↔ time round trip, 5 rates", move |c| {
        let mut f = 0i64;
        c.cpu(|| {
            f += 7919;
            rates.iter().map(|r| r.to_frame(r.snap_down(r.from_frame(f & 0xf_ffff)))).sum::<i64>()
        });
        Ok(())
    });
    s.add(Weight::Cpu, "time.speed", "Time × speed, small ratios and irrational", |c| {
        let mut k = 0usize;
        const S: [f64; 4] = [0.5, 2.0, 1.0 / 3.0, 1.2345678901];
        c.cpu(|| {
            k += 1;
            Time(k as i64 * 11_760_000).mul_f64(S[k & 3])
        });
        Ok(())
    });
    s.add(Weight::Cpu, "time.timecode.format", "frame number to 59.94 drop-frame timecode", |c| {
        let r = FrameRate::new(60000, 1001);
        let mut f = 0i64;
        c.cpu(|| {
            f += 1117;
            r.timecode(f, true)
        });
        Ok(())
    });
    s.add(Weight::Cpu, "time.timecode.parse", "59.94 drop-frame timecode to frame number", |c| {
        let r = FrameRate::new(60000, 1001);
        c.cpu(|| r.parse_timecode(black_box("01:23:45;18")));
        Ok(())
    });
    s.add(Weight::Cpu, "time.hash64", "stable content hash of 1 MB", |c| {
        let d: Vec<u8> = (0..1u32 << 20).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
        c.cpu(|| hash64(&d, 1));
        Ok(())
    });
    s.add(Weight::Cpu, "time.base64", "base64 of 1 MB (MCP images)", |c| {
        let d: Vec<u8> = (0..1u32 << 20).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
        c.cpu(|| base64_encode(&d));
        Ok(())
    });
    s.add(Weight::Cpu, "time.perf_scope", "cost of one perf::scope on a hot path", |c| {
        c.cpu(|| perf::scope("bench.scope"));
        Ok(())
    });
    s.add(Weight::Cpu, "time.log_debug", "a debug log line nobody reads", |c| {
        // the log file is written for every level
        c.events("", c.scaled(400), |i| {
            logd!("bench", "frame {i} decoded in {:.2} ms", i as f64 * 0.1);
            Ok(())
        })
    });
}
