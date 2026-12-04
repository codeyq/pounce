//! Pictures of clips on disk: what was decoded once is read again in the next session. Kept is the picture as it was decoded, before the look, so
//! that another LUT, exposure or rendering opens no recording again. A recording that was changed or replaced has other names (its size and
//! time are in them). The folder is bounded, shared by processes and may be emptied at any time (`pn_engine::cache::store`).
use pn_base::*;
use pn_engine::cache::store::{Raw, Store, whole};
use pn_model::Decode;
use pn_render::identity::Key;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::OnceLock;

/// What the folder may hold, and what the volume keeps free.
const LIMIT: u64 = 1 << 30;
const RESERVE: u64 = 4 << 30;
/// A changed way to decode is another number.
const VERSION: u32 = 2;

pub struct Kept(Store);
impl Kept {
    pub fn new(dir: std::path::PathBuf, limit: u64) -> Kept {
        Kept(Store::new(dir, limit, RESERVE))
    }
    /// That of the application.
    pub fn app() -> &'static Kept {
        static K: OnceLock<Kept> = OnceLock::new();
        K.get_or_init(|| {
            let k = Kept::new(cache_dir().join("film"), LIMIT);
            // what is there counts; on the thread of the first picture, never on the interface's
            k.0.look();
            k
        })
    }
    /// How many there are.
    pub fn count(&self) -> u64 {
        self.0.look();
        self.0.size().pictures
    }
    pub fn clean(&self) {
        self.0.clean(None);
    }
    /// Width, height and BGRA of a picture that was decoded before.
    pub fn get(&self, k: Key) -> Option<(u32, u32, Vec<u8>)> {
        self.0.read(k, |v| {
            let r = whole(k, v)?;
            ensure!(r.w > 0 && r.h > 0 && r.parts[0].len() == r.w as usize * r.h as usize * 4, "no picture of this size");
            Ok((r.w, r.h, r.parts[0].to_vec()))
        })
    }
    pub fn put(&self, k: Key, w: u32, h: u32, px: &[u8]) {
        // a full volume or a folder that cannot be written costs time, nothing else
        match self.0.put_raw(k, &Raw { w, h, shift: 0, parts: [px, &[], &[]] }, 0) {
            Ok(Ok(())) => {}
            Ok(Err(full)) => logd!("timeline", "a picture is not kept: {full:?}"),
            Err(e) => logd!("timeline", "a picture is not kept: {e:#}"),
        }
    }
}
/// Name of a picture: the file (of a sequence its files) as it is now, the moment, how exactly (`film::coarse`), the size, how it is decoded.
pub fn key(file: &Path, stream: u32, t: i64, height: u32, coarse: u8, d: &Decode) -> Option<Key> {
    let now = pn_media::stamp_as(file, d.pictures).ok()?.hash();
    let half = |salt: u32| {
        let mut h = StableHasher::default();
        (VERSION, salt, file, now, stream, t, height, coarse, d).hash(&mut h);
        h.finish()
    };
    Some(Key([half(0xf11), half(0xf12)]))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("pn-kept-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    /// Byte for byte, from another process's point of view; damaged or foreign files are made again; the folder keeps its size.
    #[test]
    fn what_was_kept_comes_back_or_nothing_does() {
        let d = dir("back");
        let px: Vec<u8> = (0..16 * 9 * 4).map(|i| (i * 37 % 251) as u8).collect();
        let k = |n: u64| Key([n, !n]);
        let a = Kept::new(d.join("film"), 1 << 20);
        assert!(a.get(k(1)).is_none());
        a.put(k(1), 16, 9, &px);
        // another session
        let b = Kept::new(d.join("film"), 1 << 20);
        b.0.look();
        assert_eq!(b.get(k(1)), Some((16, 9, px.clone())));
        assert!(b.get(k(2)).is_none());
        // a file that is not what it says
        let f = walk(&d.join("film"));
        assert_eq!(f.len(), 1);
        let mut v = std::fs::read(&f[0]).unwrap();
        let n = v.len();
        v[n / 2] ^= 0x40;
        std::fs::write(&f[0], &v).unwrap();
        assert!(b.get(k(1)).is_none() && walk(&d.join("film")).is_empty(), "it is removed");
        // bounded: the oldest go
        let small = Kept::new(d.join("small"), 20_000);
        for n in 0..200 {
            small.put(k(n), 16, 9, &px);
        }
        let bytes: u64 = walk(&d.join("small")).iter().map(|f| std::fs::metadata(f).unwrap().len()).sum();
        assert!(bytes <= 20_000, "{bytes}");
        // a folder that cannot be made
        std::fs::write(d.join("file"), b"x").unwrap();
        let none = Kept::new(d.join("file/film"), 1 << 20);
        none.put(k(1), 16, 9, &px);
        assert!(none.get(k(1)).is_none());
        std::fs::remove_dir_all(&d).unwrap();
    }
    fn walk(d: &Path) -> Vec<std::path::PathBuf> {
        let mut v = vec![];
        for e in std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()) {
            if e.is_dir() { v.extend(walk(&e)) } else { v.push(e) }
        }
        v
    }
    /// Everything that decides the pixels is in the name, and nothing of the look is.
    #[test]
    fn names_say_what_was_decoded() {
        let d = dir("name");
        let f = d.join("a.mov");
        std::fs::write(&f, b"one").unwrap();
        let base = key(&f, 0, 100, 96, 0, &Decode::default()).unwrap();
        assert_eq!(key(&f, 0, 100, 96, 0, &Decode::default()), Some(base));
        let others = [key(&f, 1, 100, 96, 0, &Decode::default()), key(&f, 0, 101, 96, 0, &Decode::default()), key(&f, 0, 100, 192, 0, &Decode::default()), key(&f, 0, 100, 96, 1, &Decode::default())];
        assert!(others.iter().all(|k| k.is_some_and(|k| k != base)));
        // another content under the same name
        std::fs::write(&f, b"two!").unwrap();
        assert_ne!(key(&f, 0, 100, 96, 0, &Decode::default()), Some(base));
        assert_eq!(key(&d.join("gone.mov"), 0, 0, 96, 0, &Decode::default()), None);
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// A picture that was kept is of the file that is there: also one of the same size and time, and one of the files of a sequence, is another.
    #[test]
    fn what_was_kept_is_of_what_is_there() {
        let d = dir("ident");
        let f = |k: u32| d.join(format!("a{k}.png"));
        let png = |k: u32, v: f32| {
            let i = pn_media::Image { w: 16, h: 9, px: vec![[v, v, v, 1.0]; 144], color_space: "srgb".into() };
            pn_media::save_image(&f(k), &i, pn_media::ImageFormat::Png8, 1.0).unwrap();
            let mut b = std::fs::read(f(k)).unwrap();
            b.resize(4096, 0);
            std::fs::write(f(k), b).unwrap();
            std::fs::File::options().write(true).open(f(k)).unwrap().set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000)).unwrap();
        };
        (1..=3).for_each(|k| png(k, 0.5));
        let run = Decode { pictures: pn_model::Pictures::run(1, 3), ..Default::default() };
        let one = Decode { pictures: pn_model::Pictures::One, ..Default::default() };
        let key = |d: &Decode| key(&f(1), 0, 0, 48, 0, d).unwrap().0;
        let (a, b) = (key(&one), key(&run));
        assert!(a != b && (key(&one), key(&run)) == (a, b));
        png(2, 0.25);
        assert!(key(&one) == a && key(&run) != b, "a picture of the sequence");
        png(1, 0.75);
        assert!(key(&one) != a, "of the same size and time");
        let _ = std::fs::remove_dir_all(&d);
    }
}
