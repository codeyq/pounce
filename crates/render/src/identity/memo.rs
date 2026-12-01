//! Identities of parts of a project that are not changed in place, kept as long as the part lives: an edit (copy on write) is always another object,
//! because what is kept here holds on to the place of the old one.
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::{Arc, Weak};

type Kept<T, V> = HashMap<usize, (Weak<T>, Arc<V>)>;
pub(super) struct Memo<T, V>(Mutex<Kept<T, V>>);
const MANY: usize = 32_768;
impl<T, V> Default for Memo<T, V> {
    fn default() -> Self {
        Memo(Mutex::default())
    }
}
impl<T, V> Memo<T, V> {
    pub fn get(&self, of: &Arc<T>, make: impl FnOnce(&T) -> V) -> Arc<V> {
        let k = Arc::as_ptr(of) as usize;
        if let Some((_, v)) = self.0.lock().get(&k) {
            // the weak reference keeps the address from being used again: the same address is the same object
            return v.clone();
        }
        let v = Arc::new(make(of));
        let mut g = self.0.lock();
        if g.len() >= MANY {
            g.retain(|_, (w, _)| w.strong_count() > 0);
            if g.len() >= MANY {
                g.clear()
            }
        }
        g.insert(k, (Arc::downgrade(of), v.clone()));
        v
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_edit_is_another_object() {
        let m: Memo<u32, u32> = Memo::default();
        let mut a = Arc::new(1);
        assert_eq!(*m.get(&a, |v| *v), 1);
        // nobody else holds it: without the weak reference this would write in place
        *Arc::make_mut(&mut a) = 2;
        assert_eq!(*m.get(&a, |v| *v), 2);
        for i in 0..40_000u32 {
            let x = Arc::new(i);
            assert_eq!(*m.get(&x, |v| *v), i);
        }
        assert!(m.0.lock().len() <= MANY);
    }
}
