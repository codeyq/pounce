//! Decodes samples (a file of 4-byte little-endian lengths, each followed by a sample) and writes their planes as 16-bit little-endian values;
//! the second sample of a group gives the second picture of the group before it. `cfdec IN OUT [half] [times]`
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let d = std::fs::read(&a[1]).expect("read");
    let half = a.get(3).is_some_and(|s| s == "half");
    let times: usize = a.get(4).and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut out = vec![];
    let mut at = 0;
    let mut second = None;
    let started = std::time::Instant::now();
    let mut pictures = 0;
    while at + 4 <= d.len() {
        let n = u32::from_le_bytes(d[at..at + 4].try_into().unwrap()) as usize;
        let s = &d[at + 4..at + 4 + n];
        at += 4 + n;
        let got = if pn_cineform::is_second(s) {
            second.take().ok_or(pn_cineform::Error::Damaged("no group before"))
        } else {
            let mut r = Err(pn_cineform::Error::Damaged("never"));
            for _ in 0..times {
                r = pn_cineform::decode_group(s, half, 8);
            }
            r.map(|mut v| {
                second = (v.len() == 2).then(|| v.pop()).flatten();
                v.swap_remove(0)
            })
        };
        match got {
            Ok(p) => {
                pictures += 1;
                if a[2] == "/dev/null" {
                    continue;
                }
                for pl in &p.planes {
                    for v in &pl.data {
                        out.extend_from_slice(&v.to_le_bytes());
                    }
                }
            }
            Err(e) => eprintln!("{e}"),
        }
    }
    eprintln!("{pictures} pictures in {:.3} s", started.elapsed().as_secs_f64());
    std::fs::write(&a[2], out).expect("write");
}
