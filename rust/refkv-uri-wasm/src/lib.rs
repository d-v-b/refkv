//! A C-ABI surface over `refkv_uri` for wasm32 hosts (js/src/uri.ts): the host writes each string
//! as UTF-8 into a buffer it allocates here (`uri_alloc`), and passes its pointer and length; each
//! call takes ownership of its buffers and frees them. A string result is at `uri_out()`.

use std::cell::RefCell;

thread_local! {
    static OUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// A buffer of `n` bytes for the host to write a string into.
#[unsafe(no_mangle)]
pub extern "C" fn uri_alloc(n: usize) -> *mut u8 {
    let mut v = vec![0u8; n];
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// The bytes of the last string result.
#[unsafe(no_mangle)]
pub extern "C" fn uri_out() -> *const u8 {
    OUT.with(|o| o.borrow().as_ptr())
}

/// The string at `p` (`n` bytes from `uri_alloc(n)`), which the host wrote as UTF-8.
unsafe fn take(p: *mut u8, n: usize) -> String {
    String::from_utf8(unsafe { Vec::from_raw_parts(p, n, n) }).unwrap_or_default()
}

fn set_out(s: String) -> usize {
    let n = s.len();
    OUT.with(|o| *o.borrow_mut() = s.into_bytes());
    n
}

/// Is the string at `r` a URI reference (`refkv_uri::is_uri_reference`)? 1 if so, else 0.
///
/// # Safety
/// `r` comes from `uri_alloc(nr)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn uri_is_reference(r: *mut u8, nr: usize) -> u32 {
    refkv_uri::is_uri_reference(&unsafe { take(r, nr) }) as u32
}

/// The reference at `r` resolved against the base at `b` (`refkv_uri::resolve`): the result's
/// length, at `uri_out()`, or minus the length of the error's message there.
///
/// # Safety
/// `b` and `r` come from `uri_alloc(nb)` and `uri_alloc(nr)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn uri_resolve(b: *mut u8, nb: usize, r: *mut u8, nr: usize) -> i64 {
    let (base, r) = unsafe { (take(b, nb), take(r, nr)) };
    match refkv_uri::resolve(&base, &r) {
        Ok(s) => set_out(s) as i64,
        Err(m) => -(set_out(m) as i64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(s: &str) -> (*mut u8, usize) {
        let p = uri_alloc(s.len());
        unsafe { std::ptr::copy_nonoverlapping(s.as_ptr(), p, s.len()) };
        (p, s.len())
    }

    fn out(n: usize) -> String {
        String::from_utf8(unsafe { std::slice::from_raw_parts(uri_out(), n) }.to_vec()).unwrap()
    }

    #[test]
    fn gives_refkv_uri_rules() {
        let (r, nr) = put("a b");
        assert_eq!(unsafe { uri_is_reference(r, nr) }, 0);
        let (r, nr) = put("./a:b");
        assert_eq!(unsafe { uri_is_reference(r, nr) }, 1);
        let ((b, nb), (r, nr)) = (put("http://a/b/c/d;p?q"), put("../g"));
        let n = unsafe { uri_resolve(b, nb, r, nr) };
        assert_eq!(out(n as usize), "http://a/b/g");
    }

    #[test]
    fn gives_a_resolution_error_as_a_negative_length() {
        let ((b, nb), (r, nr)) = (put("http://h/"), put("a b"));
        let n = unsafe { uri_resolve(b, nb, r, nr) };
        assert!(n < 0);
        assert!(out((-n) as usize).contains("not a valid URI reference"));
    }
}
