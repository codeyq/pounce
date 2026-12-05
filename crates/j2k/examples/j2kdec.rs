//! Decodes a codestream N times (for counting what it costs): `j2kdec FILE N [reduce]`.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let d = std::fs::read(&a[1]).unwrap();
    let n: usize = a.get(2).and_then(|v| v.parse().ok()).unwrap_or(1);
    let reduce: u8 = a.get(3).and_then(|v| v.parse().ok()).unwrap_or(0);
    let t = std::time::Instant::now();
    for _ in 0..n {
        pn_j2k::decode(&d, &pn_j2k::Options { reduce }).unwrap();
    }
    println!("{:.1} ms a picture", t.elapsed().as_secs_f64() * 1e3 / n as f64);
}
