//! Photographs for tests: JPEGs with the EXIF of a camera, in albums.
#![allow(dead_code)]
use super::cutting::*;
use pn_media::{Image, ImageFormat};
use serde_json::json;
use std::path::{Path, PathBuf};

pub struct Desk {
    pub f: Film,
    pub dir: PathBuf,
}
pub fn desk(name: &str) -> Desk {
    let f = picture_film(&format!("sets-{name}"), 1, (16, 16), (64, 64), |_, _, _| [0.0; 3]);
    let dir = f.dir.join("photos");
    std::fs::create_dir_all(&dir).unwrap();
    Desk { f, dir }
}
/// How a photo was taken.
#[derive(Copy, Clone)]
pub struct Taken {
    /// Seconds after ten o'clock.
    pub at: u32,
    /// One part of a second.
    pub shutter: u32,
    pub scene: u32,
    /// How far what it shows has moved.
    pub moved: f32,
    /// Light of the scene.
    pub light: f32,
}
pub const USUAL: Taken = Taken { at: 0, shutter: 250, scene: 0, moved: 0.0, light: 1.0 };
/// Light of a place of a scene, linear.
pub fn light(s: &Taken, x: f32, y: f32) -> [f32; 3] {
    let (k, u) = (s.scene as f32, x - s.moved);
    let ball = |cx: f32, cy: f32, r: f32| ((u - cx).hypot(y - cy) < r) as u8 as f32;
    let c = match s.scene {
        0 => [0.10 + 0.10 * y + 0.25 * ball(0.4, 0.5, 0.2), 0.14 + 0.05 * y, 0.22 - 0.08 * y + 0.05 * ball(0.4, 0.5, 0.2)],
        1 => { let g = ((u * 14.0).floor() as i32 + (y * 10.0).floor() as i32).rem_euclid(2) as f32; [0.06 + 0.30 * g, 0.06 + 0.22 * g, 0.05 + 0.04 * g] }
        _ => { let w = ((u * 30.0 + k).sin() * (y * 4.0).cos()).abs(); [0.05 + 0.04 * w, 0.10 + 0.28 * w, 0.06 + 0.06 * w] }
    };
    // what the camera let in, against 1/250 s
    c.map(|v| v * s.light * 250.0 / s.shutter as f32)
}
impl Desk {
    /// A JPEG with the EXIF of a camera.
    pub fn photo(&self, name: &str, t: Taken) -> String {
        let (w, h) = (600u32, 400u32);
        let srgb = |v: f32| pn_color::Transfer::Srgb.encode(v as f64) as f32;
        let px = (0..w * h).map(|i| { let c = light(&t, ((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32).map(srgb); [c[0], c[1], c[2], 1.0] }).collect();
        let j = pn_media::encode_image(&Image { w, h, px, color_space: "srgb".into() }, ImageFormat::Jpeg, 1.0).unwrap();
        let date = format!("2026:05:04 10:{:02}:{:02}\0", t.at / 60, t.at % 60);
        let entry = |tag: u16, kind: u16, n: u32, v: [u8; 4]| [&tag.to_be_bytes()[..], &kind.to_be_bytes(), &n.to_be_bytes(), &v].concat();
        // two entries of the picture, four of EXIF, and what they point to
        let (exif_at, data_at) = (8 + 2 + 2 * 12 + 4, 8 + 2 + 2 * 12 + 4 + 2 + 4 * 12 + 4);
        let mut data: Vec<u8> = vec![];
        let mut put = |b: &[u8]| -> [u8; 4] { let at = (data_at + data.len()) as u32; data.extend_from_slice(b); if data.len() % 2 == 1 { data.push(0) } at.to_be_bytes() };
        let model = put(b"NIKON Z f\0");
        let expo = put(&[1u32.to_be_bytes(), t.shutter.to_be_bytes()].concat());
        let fnum = put(&[28u32.to_be_bytes(), 10u32.to_be_bytes()].concat());
        let date = put(date.as_bytes());
        let mut x = b"MM\0*\0\0\0\x08".to_vec();
        x.extend(2u16.to_be_bytes());
        x.extend(entry(0x110, 2, 10, model));
        x.extend(entry(0x8769, 4, 1, (exif_at as u32).to_be_bytes()));
        x.extend([0; 4]);
        x.extend(4u16.to_be_bytes());
        x.extend(entry(0x829a, 5, 1, expo));
        x.extend(entry(0x829d, 5, 1, fnum));
        x.extend(entry(0x8827, 3, 1, [3, 0x20, 0, 0]));
        x.extend(entry(0x9003, 2, 20, date));
        x.extend([0; 4]);
        x.extend(&data);
        let seg = [b"Exif\0\0", &x[..]].concat();
        let p = self.dir.join(name);
        std::fs::write(&p, [&j[..2], &[0xff, 0xe1], &((seg.len() + 2) as u16).to_be_bytes(), &seg, &j[2..]].concat()).unwrap();
        self.f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].as_str().unwrap().to_string()
    }
    /// An album of photos; their clips.
    pub fn album(&self, all: &[Taken]) -> Vec<String> {
        let ids: Vec<String> = all.iter().enumerate().map(|(i, t)| self.photo(&format!("DSC_{i:04}.jpg"), *t)).collect();
        let o = self.f.call("photo", json!({"op": "album", "name": "A", "ids": ids}));
        o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect()
    }
    /// The project, but for the jobs of what was exported, which stay when an edit is undone.
    pub fn state(&self) -> String {
        let p = pn_model::Project { queue: vec![], next_id: 0, origins: Default::default(), ..(*self.f.app.project()).clone() };
        serde_json::to_string(&p).unwrap()
    }
    /// Every photo of the album as it is exported in sRGB, and its mean light.
    pub fn out(&self, name: &str) -> Vec<(Image, f32)> {
        let o = self.f.call("photo", json!({"op": "export", "album": "A", "folder": self.dir.join(name), "format": "png", "space": "srgb", "metadata": "none"}));
        o["photos"].as_array().unwrap().iter().map(|p| {
            let i = pn_media::load_image(Path::new(p["path"].as_str().unwrap())).unwrap();
            let mean = i.px.iter().map(|p| pn_color::Transfer::Srgb.decode(p[1] as f64)).sum::<f64>() / i.px.len() as f64;
            (i, mean as f32)
        }).collect()
    }
}
