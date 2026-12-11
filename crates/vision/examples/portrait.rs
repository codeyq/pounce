//! Photos for documents: `cargo run -p pn-vision --example portrait -- folder photo…`
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    for f in &a[1..] {
        let i = pn_media::load_image(std::path::Path::new(f)).unwrap();
        let rgb: Vec<u8> = i.px.iter().flat_map(|p| [p[0], p[1], p[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect();
        let p = pn_vision::frames::Picture::from_rgb(i.w, i.h, &rgb);
        let form = pn_vision::portrait::Form { w: 413, h: 579, head: 0.6, above: 0.1 };
        let name = std::path::Path::new(f).file_stem().unwrap().to_string_lossy().into_owned();
        match pn_vision::portrait::sitter(&p).unwrap() {
            None => println!("{name}: no face"),
            Some(s) => for (c, g) in [("white", [255, 255, 255]), ("blue", [67, 142, 219])] {
                match pn_vision::portrait::made(&p, &s, &form, g) {
                    Err(e) => println!("{name}: {e}"),
                    Ok(o) => {
                        let px = o.bgra.chunks(4).map(|c| [c[2] as f32 / 255.0, c[1] as f32 / 255.0, c[0] as f32 / 255.0, 1.0]).collect();
                        let o = pn_media::Image { w: o.w, h: o.h, px, color_space: "srgb".into() };
                        pn_media::save_image(&std::path::Path::new(&a[0]).join(format!("{name}_{c}.jpg")), &o, pn_media::ImageFormat::Jpeg, 0.95).unwrap()
                    }
                }
            },
        }
    }
}
