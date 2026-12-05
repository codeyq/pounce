//! Functions of system libraries that only some of what Pounce does needs: the library is loaded when the first of them is asked for, never at the launch
//! (tools/frameworks.txt is what is loaded before main).
use std::ffi::{CStr, c_void};

/// The address of a function. None: this macOS does not have it.
pub fn symbol(library: &CStr, name: &CStr) -> Option<*const c_void> {
    // SAFETY: valid C strings; a system library stays loaded.
    unsafe {
        let l = libc::dlopen(library.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        if l.is_null() {
            return None;
        }
        let f = libc::dlsym(l, name.as_ptr());
        (!f.is_null()).then_some(f as *const c_void)
    }
}
/// `system!("/path/to/library"; fn Name(a: T) -> R; …)` makes a struct `Api` with those functions and `api() -> Option<&'static Api>`.
#[macro_export]
macro_rules! system {
    ($lib:literal; $(fn $name:ident($($a:ident: $t:ty),* $(,)?) $(-> $r:ty)?;)+) => {
        #[allow(non_snake_case)]
        pub(super) struct Api { $(pub(super) $name: unsafe extern "C" fn($($t),*) $(-> $r)?,)+ }
        fn api() -> Option<&'static Api> {
            static A: std::sync::OnceLock<Option<Api>> = std::sync::OnceLock::new();
            A.get_or_init(|| {
                Some(Api { $($name: {
                    const N: &std::ffi::CStr = match std::ffi::CStr::from_bytes_with_nul(concat!(stringify!($name), "\0").as_bytes()) { Ok(c) => c, Err(_) => panic!() };
                    const L: &std::ffi::CStr = match std::ffi::CStr::from_bytes_with_nul(concat!($lib, "\0").as_bytes()) { Ok(c) => c, Err(_) => panic!() };
                    let p = $crate::sys::lazy::symbol(L, N)?;
                    // SAFETY: the declaration is that of the system's header.
                    unsafe { std::mem::transmute::<*const std::ffi::c_void, unsafe extern "C" fn($($t),*) $(-> $r)?>(p) }
                },)+ })
            }).as_ref()
        }
    };
}
