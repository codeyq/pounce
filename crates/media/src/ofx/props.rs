//! Property sets of the helper: what a plug-in and the host tell each other about every object, and the property suite through which the
//! plug-in reads and writes them. A string that is handed out stays valid until its property changes or the set goes.
use super::abi::*;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_double, c_int, c_void};

#[derive(Clone, Debug)]
pub enum Val {
    S(CString),
    D(f64),
    I(i32),
    P(usize),
}
impl Val {
    fn int(&self) -> Option<i32> {
        match self {
            Val::I(i) => Some(*i),
            Val::D(d) => Some(*d as i32),
            _ => None,
        }
    }
    fn double(&self) -> Option<f64> {
        match self {
            Val::D(d) => Some(*d),
            Val::I(i) => Some(*i as f64),
            _ => None,
        }
    }
}
/// One property set. Its address is its handle.
#[derive(Default)]
pub struct Props {
    pub m: Mutex<HashMap<String, Vec<Val>>>,
}
impl Props {
    pub fn boxed() -> Box<Props> {
        Box::default()
    }
    pub fn handle(&self) -> PropHandle {
        self as *const Props as PropHandle
    }
    pub fn s(&self, k: &str, v: &str) -> &Self {
        self.m.lock().insert(k.into(), vec![Val::S(CString::new(v.replace('\0', "")).unwrap_or_default())]);
        self
    }
    pub fn sn(&self, k: &str, v: &[&str]) -> &Self {
        self.m.lock().insert(k.into(), v.iter().map(|v| Val::S(CString::new(v.replace('\0', "")).unwrap_or_default())).collect());
        self
    }
    pub fn i(&self, k: &str, v: i32) -> &Self {
        self.m.lock().insert(k.into(), vec![Val::I(v)]);
        self
    }
    pub fn iv(&self, k: &str, v: &[i32]) -> &Self {
        self.m.lock().insert(k.into(), v.iter().map(|x| Val::I(*x)).collect());
        self
    }
    pub fn d(&self, k: &str, v: f64) -> &Self {
        self.m.lock().insert(k.into(), vec![Val::D(v)]);
        self
    }
    pub fn dn(&self, k: &str, v: &[f64]) -> &Self {
        self.m.lock().insert(k.into(), v.iter().map(|x| Val::D(*x)).collect());
        self
    }
    pub fn p(&self, k: &str, v: *mut c_void) -> &Self {
        self.m.lock().insert(k.into(), vec![Val::P(v as usize)]);
        self
    }
    pub fn get_s(&self, k: &str) -> Option<String> {
        self.get_sn(k).into_iter().next()
    }
    pub fn get_sn(&self, k: &str) -> Vec<String> {
        self.m.lock().get(k).map_or(vec![], |v| v.iter().filter_map(|x| if let Val::S(s) = x { Some(s.to_string_lossy().into_owned()) } else { None }).collect())
    }
    pub fn get_i(&self, k: &str) -> Option<i32> {
        self.m.lock().get(k).and_then(|v| v.first()?.int())
    }
    pub fn get_d(&self, k: &str) -> Option<f64> {
        self.m.lock().get(k).and_then(|v| v.first()?.double())
    }
    pub fn get_dn(&self, k: &str) -> Vec<f64> {
        self.m.lock().get(k).map_or(vec![], |v| v.iter().filter_map(Val::double).collect())
    }
    pub fn get_p(&self, k: &str) -> usize {
        self.m.lock().get(k).and_then(|v| match v.first()? {
            Val::P(p) => Some(*p),
            _ => None,
        }).unwrap_or(0)
    }
    pub fn has(&self, k: &str) -> bool {
        self.m.lock().contains_key(k)
    }
}
/// The set behind a handle. None: no handle.
///
/// # Safety
/// `h` is null or a handle that `Props::handle` gave, of a set that lives.
unsafe fn of<'a>(h: PropHandle) -> Option<&'a Props> {
    // SAFETY: as the caller promises.
    unsafe { (h as *const Props).as_ref() }
}
/// # Safety
/// `k` is null or a C string.
unsafe fn key(k: *const c_char) -> Option<String> {
    if k.is_null() {
        return None;
    }
    // SAFETY: as the caller promises.
    Some(unsafe { CStr::from_ptr(k) }.to_string_lossy().into_owned())
}
fn set(h: PropHandle, k: *const c_char, i: c_int, v: Val) -> OfxStatus {
    // SAFETY: handles given to plug-ins are of sets that live as long as the objects they belong to; the key is the plug-in's C string.
    let (Some(p), Some(k)) = (unsafe { of(h) }, unsafe { key(k) }) else { return StatErrBadHandle };
    if i < 0 {
        return StatErrBadIndex;
    }
    let mut m = p.m.lock();
    let l = m.entry(k).or_default();
    let i = i as usize;
    if l.len() <= i {
        let fill = match &v {
            Val::S(_) => Val::S(CString::default()),
            Val::D(_) => Val::D(0.0),
            Val::I(_) => Val::I(0),
            Val::P(_) => Val::P(0),
        };
        l.resize(i + 1, fill)
    }
    l[i] = v;
    StatOK
}
fn get<T>(h: PropHandle, k: *const c_char, i: c_int, f: impl FnOnce(&Val) -> Option<T>, out: *mut T) -> OfxStatus {
    // SAFETY: as in `set`.
    let (Some(p), Some(k)) = (unsafe { of(h) }, unsafe { key(k) }) else { return StatErrBadHandle };
    if out.is_null() {
        return StatErrBadHandle;
    }
    let m = p.m.lock();
    let Some(l) = m.get(&k) else { return StatErrUnknown };
    let Some(v) = (i >= 0).then(|| l.get(i as usize)).flatten() else { return StatErrBadIndex };
    match f(v) {
        // SAFETY: `out` is the plug-in's pointer to one value.
        Some(x) => unsafe {
            out.write(x);
            StatOK
        },
        None => StatErrValue,
    }
}
unsafe extern "C" fn set_pointer(h: PropHandle, k: *const c_char, i: c_int, v: *mut c_void) -> OfxStatus {
    set(h, k, i, Val::P(v as usize))
}
unsafe extern "C" fn set_string(h: PropHandle, k: *const c_char, i: c_int, v: *const c_char) -> OfxStatus {
    if v.is_null() {
        return StatErrValue;
    }
    // SAFETY: the plug-in's C string.
    set(h, k, i, Val::S(unsafe { CStr::from_ptr(v) }.to_owned()))
}
unsafe extern "C" fn set_double(h: PropHandle, k: *const c_char, i: c_int, v: c_double) -> OfxStatus {
    set(h, k, i, Val::D(v))
}
unsafe extern "C" fn set_int(h: PropHandle, k: *const c_char, i: c_int, v: c_int) -> OfxStatus {
    set(h, k, i, Val::I(v))
}
/// Replaces the whole list with `n` values.
fn set_n(h: PropHandle, k: *const c_char, n: c_int, f: impl Fn(usize) -> Val) -> OfxStatus {
    // SAFETY: as in `set`.
    let (Some(p), Some(k)) = (unsafe { of(h) }, unsafe { key(k) }) else { return StatErrBadHandle };
    if n < 0 {
        return StatErrBadIndex;
    }
    p.m.lock().insert(k, (0..n as usize).map(f).collect());
    StatOK
}
unsafe extern "C" fn set_pointer_n(h: PropHandle, k: *const c_char, n: c_int, v: *const *mut c_void) -> OfxStatus {
    // SAFETY: the plug-in gives `n` values.
    set_n(h, k, n, |i| Val::P(unsafe { *v.add(i) } as usize))
}
unsafe extern "C" fn set_string_n(h: PropHandle, k: *const c_char, n: c_int, v: *const *const c_char) -> OfxStatus {
    // SAFETY: the plug-in gives `n` C strings.
    set_n(h, k, n, |i| Val::S(unsafe { CStr::from_ptr(*v.add(i)) }.to_owned()))
}
unsafe extern "C" fn set_double_n(h: PropHandle, k: *const c_char, n: c_int, v: *const c_double) -> OfxStatus {
    // SAFETY: the plug-in gives `n` values.
    set_n(h, k, n, |i| Val::D(unsafe { *v.add(i) }))
}
unsafe extern "C" fn set_int_n(h: PropHandle, k: *const c_char, n: c_int, v: *const c_int) -> OfxStatus {
    // SAFETY: the plug-in gives `n` values.
    set_n(h, k, n, |i| Val::I(unsafe { *v.add(i) }))
}
unsafe extern "C" fn get_pointer(h: PropHandle, k: *const c_char, i: c_int, out: *mut *mut c_void) -> OfxStatus {
    get(h, k, i, |v| if let Val::P(p) = v { Some(*p as *mut c_void) } else { None }, out)
}
unsafe extern "C" fn get_string(h: PropHandle, k: *const c_char, i: c_int, out: *mut *mut c_char) -> OfxStatus {
    // (the string lives in the set until its property changes)
    get(h, k, i, |v| if let Val::S(s) = v { Some(s.as_ptr() as *mut c_char) } else { None }, out)
}
unsafe extern "C" fn get_double(h: PropHandle, k: *const c_char, i: c_int, out: *mut c_double) -> OfxStatus {
    get(h, k, i, Val::double, out)
}
unsafe extern "C" fn get_int(h: PropHandle, k: *const c_char, i: c_int, out: *mut c_int) -> OfxStatus {
    get(h, k, i, Val::int, out)
}
fn get_n<T>(h: PropHandle, k: *const c_char, n: c_int, out: *mut T, f: impl Fn(&Val) -> Option<T>) -> OfxStatus {
    for i in 0..n.max(0) {
        // SAFETY: the plug-in has room for `n` values.
        let r = get(h, k, i, &f, unsafe { out.add(i as usize) });
        if r != StatOK {
            return r;
        }
    }
    StatOK
}
unsafe extern "C" fn get_pointer_n(h: PropHandle, k: *const c_char, n: c_int, out: *mut *mut c_void) -> OfxStatus {
    get_n(h, k, n, out, |v| if let Val::P(p) = v { Some(*p as *mut c_void) } else { None })
}
unsafe extern "C" fn get_string_n(h: PropHandle, k: *const c_char, n: c_int, out: *mut *mut c_char) -> OfxStatus {
    get_n(h, k, n, out, |v| if let Val::S(s) = v { Some(s.as_ptr() as *mut c_char) } else { None })
}
unsafe extern "C" fn get_double_n(h: PropHandle, k: *const c_char, n: c_int, out: *mut c_double) -> OfxStatus {
    get_n(h, k, n, out, Val::double)
}
unsafe extern "C" fn get_int_n(h: PropHandle, k: *const c_char, n: c_int, out: *mut c_int) -> OfxStatus {
    get_n(h, k, n, out, Val::int)
}
unsafe extern "C" fn reset(h: PropHandle, k: *const c_char) -> OfxStatus {
    // SAFETY: as in `set`.
    let (Some(p), Some(k)) = (unsafe { of(h) }, unsafe { key(k) }) else { return StatErrBadHandle };
    if p.m.lock().contains_key(&k) { StatOK } else { StatErrUnknown }
}
unsafe extern "C" fn get_dimension(h: PropHandle, k: *const c_char, out: *mut c_int) -> OfxStatus {
    // SAFETY: as in `set`.
    let (Some(p), Some(k)) = (unsafe { of(h) }, unsafe { key(k) }) else { return StatErrBadHandle };
    let Some(n) = p.m.lock().get(&k).map(|l| l.len() as c_int) else { return StatErrUnknown };
    if out.is_null() {
        return StatErrBadHandle;
    }
    // SAFETY: the plug-in's pointer to one int.
    unsafe { out.write(n) };
    StatOK
}
pub static SUITE: PropertySuiteV1 = PropertySuiteV1 {
    set_pointer,
    set_string,
    set_double,
    set_int,
    set_pointer_n,
    set_string_n,
    set_double_n,
    set_int_n,
    get_pointer,
    get_string,
    get_double,
    get_int,
    get_pointer_n,
    get_string_n,
    get_double_n,
    get_int_n,
    reset,
    get_dimension,
};
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_set_is_read_and_strings_stay() {
        let p = Props::boxed();
        let h = p.handle();
        let k = CString::new("OfxPropLabel").unwrap();
        let v = CString::new("Invert").unwrap();
        // SAFETY: a set that lives, C strings, pointers to values.
        unsafe {
            assert_eq!((SUITE.set_string)(h, k.as_ptr(), 0, v.as_ptr()), StatOK);
            let mut out: *mut c_char = std::ptr::null_mut();
            assert_eq!((SUITE.get_string)(h, k.as_ptr(), 0, &mut out), StatOK);
            assert_eq!(CStr::from_ptr(out).to_str().unwrap(), "Invert");
            let mut n = 0;
            assert_eq!((SUITE.get_dimension)(h, k.as_ptr(), &mut n), StatOK);
            assert_eq!(n, 1);
            let d = CString::new("OfxParamPropDefault").unwrap();
            assert_eq!((SUITE.set_double_n)(h, d.as_ptr(), 2, [0.5, 2.0].as_ptr()), StatOK);
            let mut two = [0.0; 2];
            assert_eq!((SUITE.get_double_n)(h, d.as_ptr(), 2, two.as_mut_ptr()), StatOK);
            assert_eq!(two, [0.5, 2.0]);
            let mut x = 0.0;
            assert_eq!((SUITE.get_double)(h, d.as_ptr(), 2, &mut x), StatErrBadIndex);
            let none = CString::new("Nothing").unwrap();
            assert_eq!((SUITE.get_double)(h, none.as_ptr(), 0, &mut x), StatErrUnknown);
            assert_eq!((SUITE.get_double)(std::ptr::null_mut(), d.as_ptr(), 0, &mut x), StatErrBadHandle);
        }
    }
}
