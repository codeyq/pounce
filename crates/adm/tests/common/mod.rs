//! A programme with everything that is written: a bed 7.1.4, one of two loudspeakers that no common pack has together, and objects that stand, move and jump.
#![allow(dead_code)]
use pn_adm::*;

pub const RATE: u32 = 48000;
pub fn speakers(labels: &[&str]) -> Vec<Speaker> {
    labels.iter().map(|l| Speaker::named(l).unwrap_or_else(|| panic!("{l}"))).collect()
}
pub fn object(name: &str, start: u64, end: u64, track: usize, blocks: Vec<Block>) -> Item {
    Item {
        name: name.into(),
        start,
        end,
        gain: 1.0,
        importance: 10,
        content: Content::Unsaid,
        tracks: vec![track],
        kind: Kind::Object { blocks },
    }
}
pub fn bed(name: &str, end: u64, tracks: Vec<usize>, speakers: Vec<Speaker>) -> Item {
    Item { kind: Kind::Bed { speakers }, tracks, ..object(name, 0, end, 0, vec![]) }
}
pub fn scene() -> Scene {
    let frames = 10 * RATE as u64 + 7;
    let at = |at, dur, azimuth, elevation| Block { at, dur, azimuth, elevation, ..Default::default() };
    Scene {
        name: "Harbour & \"town\" <港>".into(),
        rate: RATE,
        frames,
        loudness: Some(Loudness {
            integrated: Some(-23.0),
            range: Some(7.5),
            max_true_peak: Some(-1.2),
            max_momentary: None,
            max_short: Some(-19.25),
        }),
        items: vec![
            Item {
                content: Content::Effect,
                gain: 0.5,
                ..bed("Surroundings", frames, (0..12).collect(), Speaker::layout("4+7+0").unwrap())
            },
            Item { content: Content::Music, ..bed("Choir", frames, vec![12, 13], speakers(&["U+045", "M-135"])) },
            Item { content: Content::Dialogue, importance: 9, ..object("Voice", 0, frames, 14, vec![at(0, frames, 30.0, 0.0)]) },
            // it moves by samples that no decimals can say, and changes everything that can be changed
            Item {
                content: Content::Effect,
                ..object(
                    "Gull",
                    4801,
                    4801 + 2500,
                    15,
                    vec![
                        at(0, 1001, -110.5, 30.0),
                        Block {
                            gain: 0.25,
                            width: 45.0,
                            height: 10.0,
                            depth: 0.5,
                            diffuse: 1.0,
                            distance: 0.7,
                            jump: Some(250),
                            ..at(1001, 301, 179.999, 90.0)
                        },
                        Block { jump: Some(0), ..at(1302, 1198, -180.0, -15.25) },
                    ],
                )
            },
            Item { content: Content::Effect, ..object("Bell", 1, 2, 14, vec![at(0, 1, 0.0, 0.1 + 0.2)]) },
        ],
    }
}
/// A chunk with its name, its size and the byte that makes it even.
pub fn chunk(id: &str, body: &[u8]) -> Vec<u8> {
    let mut o = [id.as_bytes(), &(body.len() as u32).to_le_bytes(), body].concat();
    o.resize(o.len() + body.len() % 2, 0);
    o
}
pub fn fmt(channels: u16, bits: u16) -> Vec<u8> {
    let frame = channels * bits / 8;
    let mut o = [1u16.to_le_bytes(), channels.to_le_bytes()].concat();
    o.extend(RATE.to_le_bytes());
    o.extend((RATE * frame as u32).to_le_bytes());
    o.extend(frame.to_le_bytes());
    o.extend(bits.to_le_bytes());
    chunk("fmt ", &o)
}
pub fn riff(chunks: &[Vec<u8>]) -> Vec<u8> {
    let body = [b"WAVE".to_vec(), chunks.concat()].concat();
    [b"RIFF".to_vec(), (body.len() as u32).to_le_bytes().to_vec(), body].concat()
}
/// A file of this test that goes with it.
pub struct Temp(pub std::path::PathBuf);
impl Temp {
    pub fn new(name: &str, bytes: &[u8]) -> Temp {
        let p = std::env::temp_dir().join(format!("pn-adm-{}-{name}.wav", std::process::id()));
        std::fs::write(&p, bytes).unwrap();
        Temp(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
