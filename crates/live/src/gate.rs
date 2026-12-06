//! Who may look: whoever has typed the code that the Mac shows. A wrong one is answered late, and the next one from there is not read for a while; after a number of
//! wrong ones, from wherever, there is no way in any more until the person at the Mac asks for a new code.
use crate::letters;
use parking_lot::Mutex;
use pn_base::sys::cipher::same;
use pn_base::sys::unguessable;
use std::collections::HashMap;
use std::net::IpAddr;
use std::time::{Duration, Instant};

/// Letters of a code that a person types: 2.5 · 10¹⁰ codes.
pub const CODE: usize = 8;
/// Wrong codes altogether until it is another one.
pub const WRONG: u32 = 30;
/// Addresses that are remembered.
const ADDRESSES: usize = 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum Enter {
    /// What the browser shows from now on.
    Yes(String),
    No,
    /// Not read: seconds to wait.
    Later(u64),
    /// Too many wrong ones: a new code is needed.
    Shut,
}
struct In {
    code: String,
    tokens: Vec<[u8; 32]>,
    wrong: HashMap<IpAddr, (u32, Instant)>,
    all: u32,
}
pub struct Gate(Mutex<In>);
impl Default for Gate {
    fn default() -> Gate {
        Gate(Mutex::new(In { code: letters(CODE), tokens: vec![], wrong: HashMap::new(), all: 0 }))
    }
}
/// How long an address waits after so many wrong ones in a row.
pub fn pause(n: u32) -> Duration {
    Duration::from_secs(if n == 0 { 0 } else { 1 << n.min(6) })
}
impl Gate {
    /// "BCDF-GHJK".
    pub fn code(&self) -> String {
        let g = self.0.lock();
        format!("{}-{}", &g.code[..CODE / 2], &g.code[CODE / 2..])
    }
    /// Another code: whoever came in with the one before is out, and comes in again with this one alone.
    pub fn renew(&self) {
        let mut g = self.0.lock();
        g.code = letters(CODE);
        g.tokens.clear();
        g.all = 0;
        g.wrong.clear()
    }
    pub fn shut(&self) -> bool {
        self.0.lock().all >= WRONG
    }
    pub fn enter(&self, from: IpAddr, typed: &str, now: Instant) -> Enter {
        let typed: String = typed.chars().filter(|c| c.is_ascii_alphabetic()).take(CODE + 1).flat_map(char::to_uppercase).collect();
        let mut g = self.0.lock();
        if g.all >= WRONG {
            return Enter::Shut;
        }
        if let Some((_, until)) = g.wrong.get(&from)
            && *until > now
        {
            return Enter::Later((*until - now).as_secs() + 1);
        }
        if same(typed.as_bytes(), g.code.as_bytes()) {
            g.wrong.remove(&from);
            let t = unguessable::<32>();
            if g.tokens.len() >= 64 {
                g.tokens.remove(0);
            }
            g.tokens.push(t);
            return Enter::Yes(t.iter().map(|b| format!("{b:02x}")).collect());
        }
        if g.wrong.len() >= ADDRESSES {
            g.wrong.retain(|_, w| w.1 > now);
            if g.wrong.len() >= ADDRESSES {
                // (so many at once are no people who mistype)
                g.all = WRONG;
                return Enter::Shut;
            }
        }
        g.all += 1;
        let w = g.wrong.entry(from).or_insert((0, now));
        w.0 += 1;
        w.1 = now + pause(w.0);
        Enter::No
    }
    pub fn knows(&self, token: &str) -> bool {
        let t: Vec<u8> = (0..token.len() / 2).filter_map(|i| u8::from_str_radix(token.get(2 * i..2 * i + 2)?, 16).ok()).collect();
        // (every one is compared)
        token.len() == 64 && self.0.lock().tokens.iter().fold(false, |y, x| same(x, &t) | y)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_wrong_code_is_slow() {
        let g = Gate::default();
        let (a, b): (IpAddr, IpAddr) = ("10.0.0.1".parse().unwrap(), "10.0.0.2".parse().unwrap());
        let t = Instant::now();
        assert_eq!(g.enter(a, "AAAA-AAAA", t), Enter::No);
        assert_eq!(g.enter(a, &g.code(), t), Enter::Later(3), "also a right one is not read yet");
        assert!(matches!(g.enter(b, &g.code().to_lowercase(), t), Enter::Yes(_)), "others do not wait for it");
        assert!(matches!(g.enter(a, &g.code(), t + pause(1)), Enter::Yes(_)));
        // twice as long every time
        let mut now = t + pause(1);
        for n in 1..=8 {
            assert_eq!(g.enter(a, "x", now), Enter::No);
            assert!(matches!(g.enter(a, "x", now + pause(n) - Duration::from_millis(1)), Enter::Later(_)));
            now += pause(n)
        }
        assert_eq!((pause(1), pause(7)), (Duration::from_secs(2), Duration::from_secs(64)));
    }
    #[test]
    fn after_many_there_is_no_way_in() {
        let g = Gate::default();
        let t = Instant::now();
        let Enter::Yes(token) = g.enter("10.0.0.9".parse().unwrap(), &g.code(), t) else { panic!() };
        for i in 0..WRONG {
            assert_eq!(g.enter(IpAddr::from([10, 0, 1, i as u8]), "BCDFGHJK", t), Enter::No)
        }
        let code = g.code();
        assert_eq!(g.enter("10.0.0.8".parse().unwrap(), &code, t), Enter::Shut);
        assert!(g.shut() && g.knows(&token), "who is in stays in");
        g.renew();
        assert!(!g.shut() && g.code() != code && matches!(g.enter("10.0.0.8".parse().unwrap(), &g.code(), t), Enter::Yes(_)));
        assert!(!g.knows(&token), "who came in with the code before is out");
        for bad in ["", "00", &token[1..], &"0".repeat(64), &"é".repeat(32)] {
            assert!(!g.knows(bad), "{bad}")
        }
    }
}
