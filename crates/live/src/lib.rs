//! The picture and the sound of the viewer for people who are elsewhere: a page for browsers (`watch`), and SRT for programs (`srt`). Nothing but picture and sound
//! goes out, and nothing comes in: what others send is a request for that, and a code. It is read with bounds, in safe Rust.
#![forbid(unsafe_code)]
pub mod gate;
pub mod http;
pub mod hub;
pub mod srt;
pub mod ts;
pub mod udp;
pub mod watch;

/// Letters of a code (RFC 8628, 6.1: no vowels, so no words, and none that looks like another).
const LETTERS: &[u8; 20] = b"BCDFGHJKLMNPQRSTVWXZ";
/// So many letters that nobody can guess.
pub fn letters(n: usize) -> String {
    let mut s = String::new();
    while s.len() < n {
        // (without favour for some of them)
        let x = pn_base::sys::unguessable::<1>()[0];
        if x < 240 {
            s.push(LETTERS[x as usize % 20] as char)
        }
    }
    s
}
