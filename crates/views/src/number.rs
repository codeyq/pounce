//! What a table is made of, by a number. The place of an object that is gone is given to the next one that is made; a number is not.
use std::any::Any;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, Weak};

#[derive(Default)]
struct All {
    /// By where they lie. Held weakly: so long nothing else comes to lie there.
    of: HashMap<usize, (Weak<dyn Any + Send + Sync>, usize)>,
    last: usize,
    /// Those that are gone are looked for when there are so many.
    room: usize,
}
static ALL: LazyLock<Mutex<All>> = LazyLock::new(Default::default);

/// The number of an object: its own as long as it lives, and nobody's afterwards.
pub fn number<T: Any + Send + Sync>(a: &Arc<T>) -> usize {
    let at = Arc::as_ptr(a) as usize;
    let mut t = ALL.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(x) = t.of.get(&at) {
        return x.1;
    }
    if t.of.len() >= t.room {
        t.of.retain(|_, x| x.0.strong_count() > 0);
        t.room = (t.of.len() * 2).max(4096)
    }
    t.last += 1;
    let (all, n): (Arc<dyn Any + Send + Sync>, usize) = (a.clone(), t.last);
    t.of.insert(at, (Arc::downgrade(&all), n));
    n
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    /// Every state of a timeline that a drag leaves behind is gone with the next one, which lies where it was.
    #[test]
    fn what_comes_to_lie_there_has_another_number() {
        let mut seen = HashSet::new();
        for i in 0..20_000u64 {
            let a = Arc::new([i; 40]);
            let n = number(&a);
            assert!(seen.insert(n) && number(&a.clone()) == n, "{i}");
        }
        // what lives keeps its own, however many go meanwhile
        let a = Arc::new(1u8);
        let n = number(&a);
        (0..20_000u64).for_each(|i| _ = number(&Arc::new(i)));
        assert_eq!(number(&a), n);
        assert!(ALL.lock().unwrap().of.len() < 10_000, "those that are gone are forgotten");
    }
    /// No table of the window is kept under an address.
    #[test]
    fn nothing_is_known_by_its_address() {
        fn look(d: &std::path::Path, bad: &mut Vec<String>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    look(&p, bad)
                } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("number.rs") {
                    let t = std::fs::read_to_string(&p).unwrap();
                    bad.extend(t.lines().enumerate().filter(|l| l.1.contains("Arc::as_ptr(") && l.1.contains("as usize")).map(|l| format!("{}:{}: {}", p.display(), l.0 + 1, l.1.trim())))
                }
            }
        }
        let mut bad = vec![];
        look(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut bad);
        // (stamp.rs holds the graph itself, and compares it)
        bad.retain(|b| !b.contains("stamp.rs"));
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
