//! ProRes in MXF (SMPTE RDD 44:2022): the labels of the mapping and of the profiles, frame wrapped; the constraints sub-descriptor that a
//! file of the constrained generic container has (ST 379-2; register, Groups: ContainerConstraintsSubDescriptor).
use crate::Sub;
use crate::labels::Ul;

/// Table 3: the element type (byte 15 of the key).
pub const FRAME: u8 = 0x17;
/// Table 4.
pub const CONTAINER: Ul = [0x06, 0x0e, 0x2b, 0x34, 0x04, 0x01, 0x01, 0x0d, 0x0d, 0x01, 0x03, 0x01, 0x02, 0x1c, 0x01, 0x00];
/// Table 5: the label of a profile, by the four characters that a movie calls it.
pub fn coding(fourcc: &[u8; 4]) -> Option<Ul> {
    let b15 = match fourcc {
        b"apco" => 1,
        b"apcs" => 2,
        b"apcn" => 3,
        b"apch" => 4,
        b"ap4h" => 5,
        b"ap4x" => 6,
        _ => return None,
    };
    Some([0x06, 0x0e, 0x2b, 0x34, 0x04, 0x01, 0x01, 0x0d, 0x04, 0x01, 0x02, 0x02, 0x03, 0x06, b15, 0x00])
}
pub fn constraints() -> Sub {
    Sub { key: [0x06, 0x0e, 0x2b, 0x34, 0x02, 0x53, 0x01, 0x01, 0x0d, 0x01, 0x01, 0x01, 0x01, 0x01, 0x67, 0x00], props: vec![] }
}
/// RDD 44 Table 1: edit units of a body partition, about ten seconds, at `fps` frames a second.
pub fn spacing(fps: f64) -> u64 {
    match fps.round() as u64 {
        0..=25 => 240,
        26..=30 => 300,
        31..=50 => 480,
        _ => 10 * fps.round() as u64,
    }
}
