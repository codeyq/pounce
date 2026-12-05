//! Decodes codestreams with pn-j2k and with opj_decompress and says how far apart they are: `j2kcmp FILE... [-r N]`.
#[path = "../tests/common/mod.rs"]
mod common;
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let reduce = args.iter().position(|a| a == "-r").map(|i| args[i + 1].parse::<u8>().unwrap()).unwrap_or(0);
    for f in args.iter().filter(|a| a.contains('.')) {
        let d = std::fs::read(f).unwrap();
        let t = std::time::Instant::now();
        let img = match pn_j2k::decode(&d, &pn_j2k::Options { reduce }) {
            Ok(i) => i,
            Err(e) => {
                println!("{f}: ours failed: {e}");
                continue;
            }
        };
        let ms = t.elapsed().as_secs_f64() * 1e3;
        let sizes = common::wants(&img);
        let ours: Vec<Vec<i32>> = img.components.iter().map(|c| c.data.clone()).collect();
        match common::opj_decode(std::path::Path::new(f), &sizes, reduce) {
            Ok(r) => println!(
                "{f}: {}x{} {} comps, damaged {}, {ms:.1} ms, largest difference {}",
                img.width,
                img.height,
                sizes.len(),
                img.damaged,
                common::largest(&ours, &r)
            ),
            Err(e) => println!("{f}: reference failed: {e}"),
        }
    }
}
