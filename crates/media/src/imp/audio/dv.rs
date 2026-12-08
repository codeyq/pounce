//! Sound that lies inside of the pictures of DV (IEC 61834, SMPTE 314M), where nothing else has it: AVI of type 1 has one stream of both.
//!
//! Where things lie was looked at from outside: files that FFmpeg wrote of sounds whose every sample is its own number (525 lines at 48 kHz; 625 at 48, 44.1 and 32), recordings (525
//! lines at 44.1 and 32 kHz), and what FFmpeg makes of each of the 4096 codes of twelve bits. No other program's source was read.
//!
//! A picture is 10 sequences (525 lines) or 12 (625) of 150 blocks of 80 bytes. Of each sequence the blocks 6, 22, 38 … 134 are of sound: three bytes that say which block it is, a pack of
//! five, 72 of samples. Of 16 bits the left channel lies in the first half of the sequences and the right one in the second; of 12 bits each half has two channels.

const BLOCK: usize = 80;
const SEQUENCE: usize = 150 * BLOCK;
/// What a picture says of the sound in one half of it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Says {
    pub rate: u32,
    /// Samples of each channel in this picture.
    pub frames: usize,
    pub twelve: bool,
    /// There is something to be heard.
    pub heard: bool,
}
/// Sequences of one half of a picture of so many bytes.
pub fn half(bytes: usize) -> Option<usize> {
    [5, 6].into_iter().find(|h| bytes == 2 * h * SEQUENCE)
}
fn block(sequence: usize, n: usize) -> usize {
    sequence * SEQUENCE + (6 + 16 * n) * BLOCK
}
/// Where the block lies in which a half says what it has: its fourth of sound in sequences of even numbers, its first in those of odd ones.
pub fn place(half: usize, second: bool) -> usize {
    let s = if second { half } else { 0 };
    block(s, if s.is_multiple_of(2) { 3 } else { 0 })
}
/// Of that block: the pack 50h. How many samples more than the fewest are in the six lowest bits of its second byte; 15 in the four lowest of the third is nothing to be heard; of the
/// fifth the middle three are the rate and the lowest three the bits.
pub fn says(block: &[u8], half: usize) -> Option<Says> {
    let p = block.get(3..8).filter(|p| p[0] == 0x50)?;
    let (rate, fewest) = match (p[4] >> 3 & 7, half) {
        (0, 5) => (48000, 1580),
        (1, 5) => (44100, 1452),
        (2, 5) => (32000, 1053),
        (0, _) => (48000, 1896),
        (1, _) => (44100, 1742),
        (2, _) => (32000, 1264),
        _ => return None,
    };
    let twelve = match p[4] & 7 {
        0 => false,
        1 => true,
        _ => return None,
    };
    let frames = fewest + (p[1] & 63) as usize;
    (frames <= 9 * half * if twelve { 24 } else { 36 }).then_some(Says { rate, frames, twelve, heard: p[2] & 15 != 15 })
}
/// Twelve bits are sixteen of which loud ones have lost their lowest. 800h is a sample that was lost.
fn wide(code: u16) -> i16 {
    let up = |x: u16| match x >> 8 {
        0 | 1 => x as i16,
        k => ((x - 256 * (k - 1)) << (k - 1)) as i16,
    };
    match code {
        0x800 => 0,
        c if c < 0x800 => up(c),
        c => -1 - up(0xfff - c),
    }
}
/// The two channels of a picture, or the second two of those of twelve bits, one after the other. What was lost (8000h) is silent.
pub fn read(picture: &[u8], second: bool, rate: u32, out: &mut Vec<f32>) -> Option<()> {
    let half = half(picture.len())?;
    let s = says(&picture[place(half, second)..], half).filter(|s| s.rate == rate && (s.twelve || !second))?;
    for n in 0..s.frames {
        let sequence = (n / 3 + 2 * (n % 3)) % half;
        let b = 3 * (n % 3) + n % (9 * half) / (3 * half);
        let turn = n / (9 * half);
        let two = if s.twelve {
            let at = block(sequence + if second { half } else { 0 }, b) + 8 + 3 * turn;
            let [x, y, z] = [0, 1, 2].map(|k| picture[at + k] as u16);
            [wide(x << 4 | z >> 4), wide(y << 4 | z & 15)]
        } else {
            [0, half].map(|h| {
                let at = block(sequence + h, b) + 8 + 2 * turn;
                match i16::from_be_bytes([picture[at], picture[at + 1]]) {
                    i16::MIN => 0,
                    v => v,
                }
            })
        };
        out.extend(two.map(|v| v as f32 / 32768.0))
    }
    Some(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_code_of_twelve_bits() {
        // where the steps change, and from there on evenly
        for (code, value) in [(0, 0), (0x1ff, 511), (0x200, 512), (0x300, 1024), (0x400, 2048), (0x500, 4096), (0x600, 8192), (0x700, 16384), (0x7ff, 32704), (0x801, -32705 + 64), (0x8ff, -16385), (0x9ff, -8193), (0xaff, -4097), (0xbff, -2049), (0xcff, -1025), (0xdff, -513), (0xfff, -1), (0x800, 0)] {
            assert_eq!(wide(code), value, "{code:#x}")
        }
    }
    #[test]
    fn nonsense_is_none() {
        let mut p = vec![0xffu8; 120_000];
        assert_eq!((read(&p, false, 48000, &mut vec![]), read(&[], false, 48000, &mut vec![])), (None, None));
        for a in 0..=255u8 {
            for b in 0..=255u8 {
                let at = place(5, false);
                p[at + 3..at + 8].copy_from_slice(&[0x50, a, 0, 0, b]);
                let mut x = vec![];
                if read(&p, false, 48000, &mut x).is_some() {
                    assert!((3160..=3240).contains(&x.len()), "{}", x.len())
                }
            }
        }
    }
}
