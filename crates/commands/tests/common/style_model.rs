//! Core ML models for style transfer, written number by number (Core ML specification, coremltools' Model.proto, FeatureTypes.proto and NeuralNetwork.proto, BSD 3-Clause: the numbers of the fields).
#![allow(dead_code)]
/// One as a file in this folder.
pub fn file(dir: &std::path::Path) -> std::path::PathBuf {
    let f = dir.join("Turned.mlmodel");
    std::fs::write(&f, turned(64, 64)).unwrap();
    f
}
pub fn varint(mut v: u64) -> Vec<u8> {
    let mut o = vec![];
    while v > 127 {
        o.push(v as u8 | 128);
        v >>= 7
    }
    o.push(v as u8);
    o
}
pub fn n(field: u64, v: u64) -> Vec<u8> {
    [varint(field << 3), varint(v)].concat()
}
pub fn b(field: u64, v: &[u8]) -> Vec<u8> {
    [varint(field << 3 | 2), varint(v.len() as u64), v.to_vec()].concat()
}
pub fn packed(field: u64, v: &[u64]) -> Vec<u8> {
    b(field, &v.iter().flat_map(|x| varint(*x)).collect::<Vec<_>>())
}
pub fn floats(v: &[f32]) -> Vec<u8> {
    b(1, &v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>())
}
pub fn image(name: &str, w: usize, h: usize) -> Vec<u8> {
    // (colours as red, green, blue: 20)
    let i = [n(1, w as u64), n(2, h as u64), n(3, 20)].concat();
    [b(1, name.as_bytes()), b(3, &b(4, &i))].concat()
}
/// A model of one step: 3 channels to 3, `k` x `k`, weights [out][in][y][x], and what is added.
pub fn model(w: usize, h: usize, k: usize, weights: &[f32], bias: &[f32], licence: &str) -> Vec<u8> {
    assert_eq!(weights.len(), 9 * k * k);
    let k2 = [k as u64; 2];
    let conv = [n(1, 3), n(2, 3), n(10, 1), packed(20, &k2), packed(30, &[1, 1]), packed(40, &[1, 1]), b(51, &[]), n(70, 1), b(90, &floats(weights)), b(91, &floats(bias))].concat();
    let layer = [b(1, b"one"), b(2, b"image"), b(3, b"stylizedImage"), b(100, &conv)].concat();
    let about = [b(3, b"Somebody"), b(4, licence.as_bytes())].concat();
    let desc = [b(1, &image("image", w, h)), b(10, &image("stylizedImage", w, h)), b(100, &about)].concat();
    [n(1, 1), b(2, &desc), b(500, &b(1, &layer))].concat()
}
/// Red is what green was, green what blue was, blue what red was.
pub fn turned(w: usize, h: usize) -> Vec<u8> {
    model(w, h, 1, &[0., 1., 0., 0., 0., 1., 1., 0., 0.], &[0.0; 3], "Anybody may use it for anything.")
}
/// Every pixel the mean of the 81 around it.
pub fn soft(w: usize, h: usize) -> Vec<u8> {
    let v: Vec<f32> = (0..9).flat_map(|i| [if i % 4 == 0 { 1.0 / 81.0 } else { 0.0 }; 81]).collect();
    model(w, h, 9, &v, &[0.0; 3], "")
}
/// Grey, and eight times what each pixel differs from those around it.
pub fn harsh(w: usize, h: usize) -> Vec<u8> {
    let mut v = vec![0f32; 81];
    for c in 0..3 {
        for t in 0..9 {
            v[(c * 3 + c) * 9 + t] = if t == 4 { 8.0 * 8.0 / 9.0 } else { -8.0 / 9.0 }
        }
    }
    model(w, h, 3, &v, &[128.0; 3], "")
}
