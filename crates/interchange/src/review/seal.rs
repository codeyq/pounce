//! A page that only a password opens: what is in it is written with a key that the password gives (PBKDF2, HMAC-SHA-256), AES-256, and a mark over
//! both. The page opens it in the browser by itself (`page.js`); nothing is asked of anybody.
use pn_base::*;
use serde::{Deserialize, Serialize};

const ROUNDS: u32 = 600_000;
/// A file may say more; it would hold the program up for long.
const MOST: u32 = 20_000_000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sealed {
    pub rounds: u32,
    pub salt: String,
    pub iv: String,
    pub mark: String,
    pub data: String,
}
/// The password as it is typed everywhere: accents in one way of writing.
fn keys(password: &str, salt: &[u8], rounds: u32) -> Result<([u8; 32], [u8; 32])> {
    let k = sys::stretched(&sys::nfc(password), salt, rounds).context("no key can be made of this")?;
    Ok((k[..32].try_into()?, k[32..].try_into()?))
}
pub fn seal(text: &str, password: &str) -> Result<Sealed> {
    ensure!(!password.is_empty(), "a password has at least one character");
    let (salt, iv) = (sys::unguessable::<16>(), sys::unguessable::<16>());
    let (key, sign) = keys(password, &salt, ROUNDS)?;
    let data = sys::aes(true, &key, &iv, text.as_bytes()).context("it cannot be sealed")?;
    let mark = sys::hmac(&sign, &[&iv, &data]);
    Ok(Sealed { rounds: ROUNDS, salt: base64_encode(&salt), iv: base64_encode(&iv), mark: base64_encode(&mark), data: base64_encode(&data) })
}
pub fn open(s: &Sealed, password: &str) -> Result<String> {
    ensure!((1..=MOST).contains(&s.rounds), "the page is damaged");
    let of = |x: &str| base64_decode(x).context("the page is damaged");
    let (salt, iv, mark, data) = (of(&s.salt)?, of(&s.iv)?, of(&s.mark)?, of(&s.data)?);
    let iv: [u8; 16] = iv.try_into().ok().context("the page is damaged")?;
    let (key, sign) = keys(password, &salt, s.rounds)?;
    ensure!(sys::hmac(&sign, &[&iv, &data])[..] == mark[..], "this is not the password of the page");
    let text = sys::aes(false, &key, &iv, &data).context("the page is damaged")?;
    String::from_utf8(text).ok().context("the page is damaged")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_its_password_opens_it() {
        let text = "{\"comments\": \"片段 </script>\"}";
        let s = seal(text, "pass\u{e9} 1").unwrap();
        assert_eq!(open(&s, "pass\u{e9} 1").unwrap(), text);
        assert_eq!(open(&s, "passe\u{301} 1").unwrap(), text, "the same letters, typed in another way");
        for wrong in ["", "passe 1", "pass\u{e9} 1 ", "Pass\u{e9} 1"] {
            assert!(open(&s, wrong).unwrap_err().to_string().contains("not the password"), "{wrong}");
        }
        let all = serde_json::to_string(&s).unwrap();
        assert!(!all.contains("comments") && !all.contains(&base64_encode(b"comments")));
        // every time with another key, and nothing in it can be changed
        let t = seal(text, "pass\u{e9} 1").unwrap();
        assert!(t.salt != s.salt && t.iv != s.iv && t.data != s.data);
        for change in [|s: &mut Sealed| s.data.replace_range(3..4, if &s.data[3..4] == "A" { "B" } else { "A" }), |s: &mut Sealed| s.iv = base64_encode(&[7; 16]), |s: &mut Sealed| s.rounds += 1, |s: &mut Sealed| s.mark = base64_encode(&[0; 32])] {
            let mut x = s.clone();
            change(&mut x);
            assert!(open(&x, "pass\u{e9} 1").is_err());
        }
        assert!(seal(text, "").is_err());
        assert!(open(&Sealed { rounds: u32::MAX, ..s.clone() }, "x").is_err() && open(&Sealed::default(), "x").is_err());
    }
}
