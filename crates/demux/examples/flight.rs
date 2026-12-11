fn main() {
    for p in std::env::args().skip(1) {
        match pn_demux::flight::of(std::path::Path::new(&p)) {
            None => println!("{p}: no flight"),
            Some(f) => {
                println!("{p}: {} moments, with a place {}", f.height.len(), f.place.len());
                for i in (0..f.height.len()).step_by((f.height.len() / 12).max(1)) {
                    println!("  {:6.1} s: {:6.1} m high, {:5.1} km/h, {:7.1} m flown, {:?}", i as f64 / pn_demux::flight::RATE, f.height[i], f.speed.get(i).copied().unwrap_or(0.0) * 3.6, f.way.get(i).copied().unwrap_or(0.0), f.place.get(i))
                }
            }
        }
    }
}
