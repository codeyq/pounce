//! A photograph without its noise: clean FILE OUT.png [amount]; the file itself is written as OUT-was.png.
use pn_vision::merge::stack::Noise;
use pn_vision::clean;
fn save(l: &pn_media::Light, gain: f32, to: &str) {
    let px = l.px.iter().map(|p| { let q = |i: usize| { let v = p[i].to_f32() * gain; pn_color::Transfer::Srgb.encode(if v > 0.6 { 0.6 + 0.4 * (1.0 - (-(v - 0.6) / 0.4).exp()) } else { v } as f64) as f32 }; [q(0), q(1), q(2), 1.0] }).collect();
    pn_media::save_image(std::path::Path::new(to), &pn_media::Image { w: l.w as u32, h: l.h as u32, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()
}
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let gain = std::env::var("GAIN").map_or(1.5, |v| v.parse().unwrap());
    let l = pn_media::light(std::path::Path::new(&a[0]), &pn_model::Develop { noise: Some(0), sharpness: Some(0), ..Default::default() }).unwrap();
    let own = pn_media::light(std::path::Path::new(&a[0]), &Default::default()).unwrap();
    let mut n = Noise::of(&l);
    if let Ok(k) = std::env::var("NOISE") { let k: f32 = k.parse().unwrap(); n.shot *= k; n.read *= k }
    println!("{}x{} {n:?}", l.w, l.h);
    for i in 0..2 {
        let t = std::time::Instant::now();
        let c = clean::clean(&l, n.shot, n.read, a.get(2).map_or(1.0, |v| v.parse().unwrap()), &|_| true).unwrap();
        println!("{:.2} s", t.elapsed().as_secs_f32());
        if i == 0 { let mut c = c; clean::crisp(&mut c, std::env::var("CRISP").map_or(1.0, |v| v.parse().unwrap())); save(&c, gain, &a[1]) }
    }
    save(&l, gain, &a[1].replace(".png", "-was.png"));
    save(&own, gain, &a[1].replace(".png", "-engine.png"));
}
