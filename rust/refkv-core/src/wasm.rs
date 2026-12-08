//! A C-ABI surface for wasm32 hosts (a browser, Node): each parser's
//! step/feed/finish over linear memory. The host reads the ranges each step asks
//! for, writes their bytes into buffers it allocates here, and feeds them.
//!
//! `vz_new(format, n, size)` makes a parser of the format named by the UTF-8 `format` (a name of
//! `Format::from_name`: the profile's in formats/<name>/profile.json); `vz_step`, `vz_feed`
//! and `vz_finish` drive it.

use crate::error::Error;
use crate::parse::step::Step;
use crate::parse::AnyParser;
use std::cell::RefCell;

thread_local! {
    static OUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

fn set_out(b: Vec<u8>) -> usize {
    OUT.with(|o| *o.borrow_mut() = b);
    OUT.with(|o| o.borrow().len())
}

#[unsafe(no_mangle)]
pub extern "C" fn vz_alloc(n: usize) -> *mut u8 {
    let mut v = vec![0u8; n];
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `p` and `n` must come from `vz_alloc(n)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_free(p: *mut u8, n: usize) {
    drop(unsafe { Vec::from_raw_parts(p, n, n) });
}

/// The bytes of the last result (ranges as little-endian u64 pairs, a message, or the description).
#[unsafe(no_mangle)]
pub extern "C" fn vz_out() -> *const u8 {
    OUT.with(|o| o.borrow().as_ptr())
}

/// A coding routine or a host rule by name (`host::routine`, rust/refkv-core/src/host): the routine
/// named by the UTF-8 `name` (`nn` bytes) of the parameters at `params` (JSON, `np` bytes), both
/// from `vz_alloc` and consumed. Its result's JSON is at `vz_out()`: the length, positive; or minus
/// the length of `{"kind": k, "message": m}`, `k` being `rejected` (the input is rejected),
/// `no_codec` (no codec undoes the coding parameters) or `bad` (parameters that are not the
/// routine's).
///
/// # Safety
/// `name`, `nn`, `params` and `np` from `vz_alloc`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_call(name: *mut u8, nn: usize, params: *mut u8, np: usize) -> i64 {
    use crate::host::routine as call;
    use crate::project::routines::Refused;
    let name = String::from_utf8(unsafe { Vec::from_raw_parts(name, nn, nn) }).unwrap_or_default();
    let params = unsafe { Vec::from_raw_parts(params, np, np) };
    let fail = |kind: &str, message: String| -(set_out(serde_json::json!({"kind": kind, "message": message}).to_string().into_bytes()) as i64);
    let p: serde_json::Value = match serde_json::from_slice(&params) {
        Ok(p) => p,
        Err(e) => return fail("bad", format!("params are not JSON: {e}")),
    };
    match call(&name, &p) {
        Ok(v) => set_out(v.to_string().into_bytes()) as i64,
        Err(Refused::Rejected(m)) => fail("rejected", m),
        Err(Refused::NoCodec(m)) => fail("no_codec", m),
        Err(Refused::Bad(m)) => fail("bad", m),
    }
}

/// The `refkv.fits_tiles` codec (formats/fits/spec.md §3.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#33-tile-compressed-images>):
/// decodes the chunk at `chunk` (`n` bytes) with the configuration JSON at `config` (`nc`
/// bytes) into the pixels of the chunk shape at `shape` (`rank` little-endian u64), in
/// `vz_out`: the pixels' length, or minus a message's.
///
/// # Safety
/// The pointers come from `vz_alloc` with those lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_fits_tiles_decode(chunk: *const u8, n: usize, config: *const u8, nc: usize, shape: *const u8, rank: usize) -> i64 {
    let chunk = unsafe { std::slice::from_raw_parts(chunk, n) };
    let config = unsafe { std::slice::from_raw_parts(config, nc) };
    let shape = unsafe { std::slice::from_raw_parts(shape, rank * 8) };
    let shape: Vec<u64> = shape.chunks(8).map(|b| u64::from_le_bytes(b.try_into().unwrap())).collect();
    let decoded = std::str::from_utf8(config)
        .map_err(|e| Error::Internal(e.to_string()))
        .and_then(|s| serde_json::from_str::<serde_json::Value>(s).map_err(|e| Error::Internal(e.to_string())))
        .and_then(|v| crate::project::fits::codec::Config::from_json(&v))
        .and_then(|cfg| crate::project::fits::codec::decode(chunk, &cfg, &shape));
    match decoded {
        Ok(b) => set_out(b) as i64,
        Err(e) => err_out(e),
    }
}

/// The `refkv.grib` codec (formats/grib/spec.md §3.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#34-the-codec-refkvgrib>): decodes the
/// GRIB message at `chunk` (`n` bytes) with the configuration JSON at `config` (`nc` bytes) into
/// the values of the chunk shape at `shape` (`rank` little-endian u64), in `vz_out`: their
/// length, as little-endian float64, or minus a message's.
///
/// # Safety
/// The pointers come from `vz_alloc` with those lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_grib_decode(chunk: *const u8, n: usize, config: *const u8, nc: usize, shape: *const u8, rank: usize) -> i64 {
    let chunk = unsafe { std::slice::from_raw_parts(chunk, n) };
    let config = unsafe { std::slice::from_raw_parts(config, nc) };
    let shape = unsafe { std::slice::from_raw_parts(shape, rank * 8) };
    let shape: Vec<u64> = shape.chunks(8).map(|b| u64::from_le_bytes(b.try_into().unwrap())).collect();
    let decoded = std::str::from_utf8(config)
        .map_err(|e| Error::Internal(e.to_string()))
        .and_then(|s| serde_json::from_str::<serde_json::Value>(s).map_err(|e| Error::Internal(e.to_string())))
        .and_then(|v| crate::formats::grib::codec::Config::from_json(&v))
        .and_then(|cfg| crate::formats::grib::codec::decode(chunk, &cfg, &shape));
    match decoded {
        Ok(v) => set_out(v.iter().flat_map(|x| x.to_le_bytes()).collect()) as i64,
        Err(e) => err_out(e),
    }
}

fn step_out(r: crate::error::Res<Step>) -> i64 {
    match r {
        Ok(Step::Read(r)) => 1 + set_out(r.iter().flat_map(|(o, n)| [o.to_le_bytes(), n.to_le_bytes()]).flatten().collect()) as i64,
        Ok(Step::Beside) => -(set_out(b"the file names siblings, which a run reads as a store".to_vec()) as i64),
        Ok(Step::Done) => 0,
        Err(e) => err_out(e),
    }
}

fn finish_out(r: crate::error::Res<crate::parse::AnyParsed>) -> i64 {
    // the description as JSON, with the parser's counts among its members, as the harness reads it
    match r.and_then(crate::parsed::Parsed::into_json) {
        Ok((ir, description)) => {
            let out = serde_json::json!({
                "elements": ir.len(),
                "runs": ir.runs.len(),
                "check": crate::ir::check::check(&ir).is_ok(),
                "digest": format!("{:016x}", ir.digest()),
                "description": description,
            });
            set_out(out.to_string().into_bytes()) as i64
        }
        Err(e) => err_out(e),
    }
}

/// The format a file's first bytes give (`Format::sniff`; `head`/`n` from `vz_alloc`, consumed):
/// its name's length at `vz_out()`, or 0 when they are no format's.
///
/// # Safety
/// `head` and `n` must come from `vz_alloc(n)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_sniff(head: *mut u8, n: usize) -> i64 {
    let head = unsafe { Vec::from_raw_parts(head, n, n) };
    match crate::run::Format::sniff(&head) {
        Some(f) => set_out(f.name().as_bytes().to_vec()) as i64,
        None => 0,
    }
}

// ---- choosing a file's profile, apart from parsing it (src/run/choose.rs)

use crate::run::choose::{Choice, Chooser};

/// A chooser of the profile of a file of `size` bytes whose first bytes the host holds already
/// are `head` (none, or as many as it holds; `head`/`n` from `vz_alloc`, consumed): the chooser
/// asks for the rest of those it needs (`Chooser::new`).
///
/// # Safety
/// `head` and `n` must come from `vz_alloc(n)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_choose_new(head: *mut u8, n: usize, size: u64) -> *mut Chooser {
    let head = unsafe { Vec::from_raw_parts(head, n, n) };
    Box::into_raw(Box::new(Chooser::new(head, size)))
}

/// The chooser's next step (`Chooser::step`), as JSON at `vz_out()`, whose length this gives:
/// `{"read": [[offset, length], ...]}`, the ranges to read and feed (`vz_choose_feed`);
/// `{"chosen": name}`, the profile; or `{}`, when no profile's detector claims the file. Minus the
/// length of an error's message.
///
/// # Safety
/// `c` from `vz_choose_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_choose_step(c: *mut Chooser) -> i64 {
    match unsafe { &mut *c }.step() {
        Ok(Choice::Read(r)) => set_out(serde_json::json!({ "read": r }).to_string().into_bytes()) as i64,
        Ok(Choice::Chosen(f)) => set_out(serde_json::json!({ "chosen": f.name() }).to_string().into_bytes()) as i64,
        Ok(Choice::None) => set_out(b"{}".to_vec()) as i64,
        Err(e) => err_out(e),
    }
}

/// The bytes of a range the chooser asked for, from `offset` (`data`/`n` from `vz_alloc`,
/// consumed), read by a request of `seconds` (NaN: not timed, as a read from a cache is not), which
/// the chooser counted when it asked for them. 0, or minus the length of an error's message (a
/// failure, `vz_failed`: bytes of no range asked).
///
/// # Safety
/// `c` from `vz_choose_new`; `data`, `n` from `vz_alloc(n)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_choose_feed(c: *mut Chooser, offset: u64, data: *mut u8, n: usize, seconds: f64) -> i64 {
    let v = unsafe { Vec::from_raw_parts(data, n, n) };
    match unsafe { &mut *c }.feed(offset, v, seconds) {
        Ok(()) => 0,
        Err(e) => err_out(e),
    }
}

/// The run of the profile the chooser `c` chose (`Run::chosen`), over a source read by the host at
/// most `concurrency` requests at a time, remote or not: it takes the chooser (consumed, whatever
/// this gives), whose reads it counts and is served from. The run (a pointer, positive), or minus
/// the length of an error's message (`vz_failed`: a chooser that chose no profile).
///
/// # Safety
/// `c` from `vz_choose_new`, not freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_run_chosen(c: *mut Chooser, remote: u32, concurrency: u32) -> i64 {
    let c = unsafe { Box::from_raw(c) };
    match Run::chosen(*c, remote != 0, concurrency as usize, Default::default()) {
        Ok(r) => Box::into_raw(Box::new(r)) as usize as i64,
        Err(e) => err_out(e),
    }
}

/// Drops a chooser.
///
/// # Safety
/// `c` from `vz_choose_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_choose_free(c: *mut Chooser) {
    drop(unsafe { Box::from_raw(c) });
}

/// A parser of the format named `format` (UTF-8 of `n` bytes, from `vz_alloc`, consumed) over
/// a source of `size` bytes, or null for a name that is no format's.
///
/// # Safety
/// `format` and `n` must come from `vz_alloc(n)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_new(format: *mut u8, n: usize, size: u64) -> *mut AnyParser {
    let name = String::from_utf8(unsafe { Vec::from_raw_parts(format, n, n) }).unwrap_or_default();
    match Format::from_name(&name) {
        Some(f) => Box::into_raw(Box::new(f.file().parser(size))),
        None => std::ptr::null_mut(),
    }
}

/// The next batch: 1 + its byte length at `vz_out()` (16 per range; a batch may
/// be empty), 0 when done, or minus the length of the rejection's message.
///
/// # Safety
/// `p` must come from `vz_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_step(p: *mut AnyParser) -> i64 {
    step_out(unsafe { &mut *p }.step())
}

/// # Safety
/// `p` from `vz_new`; `data` and `n` from `vz_alloc(n)` (consumed).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_feed(p: *mut AnyParser, offset: u64, data: *mut u8, n: usize) {
    let v = unsafe { Vec::from_raw_parts(data, n, n) };
    unsafe { &mut *p }.feed(offset, v);
}

/// Finishes: JSON of the element and run counts, the checker's verdict, the IR's
/// digest and the parser's description at `vz_out()`, its length, or minus the length of a
/// rejection's message.
///
/// # Safety
/// `p` from `vz_new` (consumed).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_finish(p: *mut AnyParser) -> i64 {
    finish_out(unsafe { Box::from_raw(p) }.finish())
}

// ---- runs: a parser, the read planner, the projection and the mirror

use crate::run::{Format, Run};

/// The core's error at `vz_out()` (minus its length), recording whether it is a failure of refkv's
/// rather than a rejection of the input (`vz_failed`).
fn err_out(e: Error) -> i64 {
    FAILED.store(!e.is_rejection(), std::sync::atomic::Ordering::Relaxed);
    -(set_out(e.to_string().into_bytes()) as i64)
}

/// Whether the last error was a failure of refkv's, not a rejection of the input.
static FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the last error a run's or a store run's call gave (a negative result) was a failure of
/// refkv's on an input it accepted (1: a payload over the limit only with its checksums,
/// spec/zarrify.md §1.2 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>, a
/// response that does not match its request, or a bug: `crate::error::Error`), not a rejection of
/// the input (0).
#[unsafe(no_mangle)]
pub extern "C" fn vz_failed() -> u32 {
    FAILED.load(std::sync::atomic::Ordering::Relaxed) as u32
}

/// A run of the format named `format` (UTF-8 of `nf` bytes, from `vz_alloc`, consumed: a name of
/// `Format::from_name`, such as `tiff`; an HDF5 run becomes an IMS one when its parser finds the
/// file is IMS: the output's summary names the format) over a source of `size` bytes, remote or
/// not, read by the host at most `concurrency` requests at a time: the run (a pointer, positive),
/// or minus the length of an error's message at `vz_out()` for a name that is no format's (a
/// failure of the host's: `vz_failed`).
///
/// # Safety
/// `format` and `nf` from `vz_alloc(nf)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_run_new(format: *mut u8, nf: usize, size: u64, remote: u32, concurrency: u32) -> i64 {
    let name = String::from_utf8(unsafe { Vec::from_raw_parts(format, nf, nf) }).unwrap_or_default();
    match Format::from_name(&name) {
        Some(f) => Box::into_raw(Box::new(Run::new(f, size, remote != 0, concurrency as usize))) as usize as i64,
        None => err_out(Error::Internal(format!("no format {name:?}"))),
    }
}

/// Bytes the host holds already (from `offset`; `data`/`n` from `vz_alloc`, consumed).
///
/// # Safety
/// `p` from `vz_run_new` or `vz_run_chosen`; `data`, `n` from `vz_alloc(n)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_run_seed(p: *mut Run, offset: u64, data: *mut u8, n: usize) {
    let v = unsafe { Vec::from_raw_parts(data, n, n) };
    unsafe { &mut *p }.planner.seed(offset, v);
}

/// A request the host made itself (`n` bytes in `seconds`), for the cost model.
///
/// # Safety
/// `p` from `vz_run_new` or `vz_run_chosen`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_run_observe(p: *mut Run, n: u64, seconds: f64) {
    unsafe { &mut *p }.planner.observe(n, seconds);
}

/// The planner's settings: the cost of a byte fetched (seconds; negative: the
/// default) and the size at or below which a remote source is read whole.
///
/// # Safety
/// `p` from `vz_run_new` or `vz_run_chosen`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_run_settings(p: *mut Run, byte_cost: f64, whole_below: u64) {
    let r = unsafe { &mut *p };
    if byte_cost >= 0.0 {
        r.planner.byte_cost = byte_cost;
    }
    r.planner.whole_below = whole_below;
}

/// Whether the server answers multi-range requests: −1 unknown (probe), 0 no, 1 yes.
///
/// # Safety
/// `p` from `vz_run_new` or `vz_run_chosen`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_run_multirange(p: *mut Run, v: i32) {
    unsafe { &mut *p }.planner.multirange = match v {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
}

/// The requests to make now: 1 + the byte length at `vz_out()` of u32 count, then per
/// request a u32 span count and its spans as u64 (start, end) pairs (one span: a
/// plain range request; several: a multi-range one); 0 when the run is done; or
/// minus the length of an error's message (`vz_failed` tells a failure from a rejection).
///
/// # Safety
/// `p` from `vz_run_new` or `vz_run_chosen`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_run_poll(p: *mut Run) -> i64 {
    match unsafe { &mut *p }.poll() {
        Ok(None) => 0,
        Ok(Some(reqs)) => {
            let mut b = Vec::new();
            b.extend_from_slice(&(reqs.len() as u32).to_le_bytes());
            for q in reqs {
                b.extend_from_slice(&(q.spans.len() as u32).to_le_bytes());
                for (a, e) in q.spans {
                    b.extend_from_slice(&a.to_le_bytes());
                    b.extend_from_slice(&e.to_le_bytes());
                }
            }
            1 + set_out(b) as i64
        }
        Err(e) => err_out(e),
    }
}

/// Whether the file names siblings (`Run::beside`), once `vz_run_poll` gave 0: 1 when the run has
/// no output, and the host starts over with a store run of the format; else 0.
///
/// # Safety
/// `p` from `vz_run_new` or `vz_run_chosen`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_run_beside(p: *mut Run) -> i32 {
    unsafe { &*p }.beside() as i32
}

/// Request `k` of the last poll completed in `seconds`: with `ok`, `data`/`n` (from
/// `vz_alloc`, consumed) are its spans' bytes one after another; without, a
/// multi-range request the server did not answer with its ranges (`data` null).
/// 0, or minus the length of an error's message (`vz_failed` tells a failure from a rejection).
///
/// # Safety
/// `p` from `vz_run_new` or `vz_run_chosen`; `data`, `n` from `vz_alloc(n)` or null and 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_run_complete(p: *mut Run, k: u32, ok: u32, data: *mut u8, n: usize, seconds: f64) -> i64 {
    let r = unsafe { &mut *p };
    let parts = if ok != 0 {
        let v = if data.is_null() { Vec::new() } else { unsafe { Vec::from_raw_parts(data, n, n) } };
        let reqs = r.planner.round_spans(k as usize);
        let mut parts = Vec::with_capacity(reqs.len());
        let mut at = 0usize;
        for (a, e) in reqs {
            let len = (e - a) as usize;
            if at + len > v.len() {
                return err_out(Error::Failed("a response of the wrong length".into()));
            }
            parts.push(v[at..at + len].to_vec());
            at += len;
        }
        if at != v.len() {
            return err_out(Error::Failed("a response of the wrong length".into()));
        }
        Some(parts)
    } else {
        None
    };
    match r.complete(k as usize, parts, seconds) {
        Ok(()) => 0,
        Err(e) => err_out(e),
    }
}

/// The run's planner counts and model (JSON at `vz_out()`): its length.
///
/// # Safety
/// `p` from `vz_run_new` or `vz_run_chosen`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_run_stats(p: *mut Run) -> i64 {
    set_out(unsafe { &*p }.planner.stats_json().to_string().into_bytes()) as i64
}

/// Finishes the run (consumed) and projects it, for a host that records the ranges' checksums
/// with `flags` bit 0 (`Run::into_output`): the output
/// (`Out::encode`) at `vz_out()`, its length, or minus the length of a refusal's message
/// (`vz_failed` tells a failure from a rejection). `url` (UTF-8, from `vz_alloc`, consumed) is the
/// source's.
///
/// # Safety
/// `p` from `vz_run_new` or `vz_run_chosen`; `url`, `n` from `vz_alloc(n)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_run_output(p: *mut Run, url: *mut u8, n: usize, flags: u32) -> i64 {
    let r = *unsafe { Box::from_raw(p) };
    let url = String::from_utf8(unsafe { Vec::from_raw_parts(url, n, n) }).unwrap_or_default();
    match r.into_output(&url, flags & 1 != 0) {
        Ok(o) => set_out(o.encode()) as i64,
        Err(e) => err_out(e),
    }
}

/// Drops a run without finishing it.
///
/// # Safety
/// `p` from `vz_run_new` or `vz_run_chosen`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_run_free(p: *mut Run) {
    drop(unsafe { Box::from_raw(p) });
}

// ---- store runs (src/run/store.rs; design/IR.md §4
// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>)

use crate::run::store::{StoreFormat, StoreRun};

/// A store run of the store format named `format` (UTF-8, e.g. `zarr2`) over the
/// listing `listing` (the JSON `[[key, size], ...]`; both from `vz_alloc`, consumed), the
/// host reading at most `concurrency` objects at a time: the run (a pointer, positive), or
/// minus the length of an error's message at `vz_out()` (`vz_failed` tells a failure from a
/// rejection).
///
/// # Safety
/// `format`/`nf` and `listing`/`nl` from `vz_alloc`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_store_new(format: *mut u8, nf: usize, listing: *mut u8, nl: usize, concurrency: u32) -> i64 {
    let f = String::from_utf8(unsafe { Vec::from_raw_parts(format, nf, nf) }).unwrap_or_default();
    let l = unsafe { Vec::from_raw_parts(listing, nl, nl) };
    let made = (|| -> crate::error::Res<StoreRun> {
        let f = StoreFormat::from_name(&f).ok_or_else(|| Error::Internal(format!("no store format {f:?}")))?;
        let keys: Vec<(String, u64)> = serde_json::from_slice(&l).map_err(|e| Error::Internal(format!("the listing: {e}")))?;
        StoreRun::new(f, keys, concurrency as usize)
    })();
    match made {
        Ok(r) => Box::into_raw(Box::new(r)) as usize as i64,
        Err(e) => err_out(e),
    }
}

/// The object reads to make now: 1 + the byte length at `vz_out()` of a u32 count, then per
/// request the u32 index of its object in the listing, a u32 span count and the spans as
/// u64 (start, end) pairs (each a range request; a whole object is one span); 0 when the
/// run is done; or minus the length of an error's message (`vz_failed` tells a failure from a rejection).
///
/// # Safety
/// `p` from `vz_store_new` or `vz_store_chosen`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_store_poll(p: *mut StoreRun) -> i64 {
    match unsafe { &mut *p }.poll() {
        Ok(None) => 0,
        Ok(Some(reqs)) => {
            let mut b = Vec::new();
            b.extend_from_slice(&(reqs.len() as u32).to_le_bytes());
            for q in reqs {
                b.extend_from_slice(&(q.object as u32).to_le_bytes());
                b.extend_from_slice(&(q.spans.len() as u32).to_le_bytes());
                for (a, e) in q.spans {
                    b.extend_from_slice(&a.to_le_bytes());
                    b.extend_from_slice(&e.to_le_bytes());
                }
            }
            1 + set_out(b) as i64
        }
        Err(e) => err_out(e),
    }
}

/// Request `k` of the last poll completed: `data`/`n` (from `vz_alloc`, consumed) are its
/// spans' bytes one after another. 0, or minus the length of an error's message (`vz_failed` tells a failure from a rejection).
///
/// # Safety
/// `p` from `vz_store_new` or `vz_store_chosen`; `data`, `n` from `vz_alloc(n)` (or null and 0).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_store_complete(p: *mut StoreRun, k: u32, data: *mut u8, n: usize) -> i64 {
    let r = unsafe { &mut *p };
    let v = if data.is_null() { Vec::new() } else { unsafe { Vec::from_raw_parts(data, n, n) } };
    let lens: Vec<u64> = r.round_spans(k as usize).iter().map(|s| s.1 - s.0).collect();
    let mut parts = Vec::with_capacity(lens.len());
    let mut at = 0usize;
    for len in lens {
        let len = len as usize;
        if at + len > v.len() {
            return err_out(Error::Failed("a response of the wrong length".into()));
        }
        parts.push(v[at..at + len].to_vec());
        at += len;
    }
    if at != v.len() {
        return err_out(Error::Failed("a response of the wrong length".into()));
    }
    match r.complete(k as usize, parts) {
        Ok(()) => 0,
        Err(e) => err_out(e),
    }
}

/// Finishes the store run (consumed), for a host that records the ranges' checksums with `flags`
/// bit 0 (`StoreRun::into_output`): the output (`Out::encode`, its
/// references to objects of part kind 3) at `vz_out()`, its length, or minus the length of a
/// refusal's message (`vz_failed` tells a failure from a rejection). `url` (UTF-8, from
/// `vz_alloc`, consumed) is the store's.
///
/// # Safety
/// `p` from `vz_store_new` or `vz_store_chosen`; `url`, `n` from `vz_alloc(n)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_store_output(p: *mut StoreRun, url: *mut u8, n: usize, flags: u32) -> i64 {
    let r = *unsafe { Box::from_raw(p) };
    let url = String::from_utf8(unsafe { Vec::from_raw_parts(url, n, n) }).unwrap_or_default();
    match r.into_output(&url, flags & 1 != 0) {
        Ok(o) => set_out(o.encode()) as i64,
        Err(e) => err_out(e),
    }
}

/// The keys the listing ignores, before the first poll (`StoreRun::ignore`): `json` (from
/// `vz_alloc`, consumed) is `[[key, ...], [folder, ...]]`, the relative keys the store reader
/// ignored and recorded, which the projection records, and the empty `d/` keys, which a SAFE
/// directory's parser reads as directories. 0, or minus the length of an error's message (`vz_failed` tells a failure from a rejection).
///
/// # Safety
/// `p` from `vz_store_new` or `vz_store_chosen`; `json`, `n` from `vz_alloc(n)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_store_ignore(p: *mut StoreRun, json: *mut u8, n: usize) -> i64 {
    let r = unsafe { &mut *p };
    let b = unsafe { Vec::from_raw_parts(json, n, n) };
    let got = serde_json::from_slice::<(Vec<String>, Vec<String>)>(&b).map_err(|e| Error::Internal(format!("the ignored keys: {e}")))
        .and_then(|(keys, folders)| r.ignore(keys, folders));
    match got {
        Ok(()) => 0,
        Err(e) => err_out(e),
    }
}

/// The scope of the input, before the first poll (`StoreRun::scope`): `json` (from `vz_alloc`,
/// consumed) is `[key, ...]`, each a key or a directory's key followed by `/`. 0, or minus the
/// length of an error's message (`vz_failed` tells a failure from a rejection).
///
/// # Safety
/// `p` from `vz_store_new` or `vz_store_chosen`; `json`, `n` from `vz_alloc(n)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_store_scope(p: *mut StoreRun, json: *mut u8, n: usize) -> i64 {
    let r = unsafe { &mut *p };
    let b = unsafe { Vec::from_raw_parts(json, n, n) };
    match serde_json::from_slice::<Vec<String>>(&b).map_err(|e| Error::Internal(format!("the scope: {e}"))).and_then(|w| r.scope(w)) {
        Ok(()) => 0,
        Err(e) => err_out(e),
    }
}

/// The keys of a pending batch of probes (`StoreRun::probes`; `vz_store_poll` gave a count of
/// 0): a JSON array of keys at `vz_out()`, its length. The host answers each, in order, with
/// `vz_store_found`, then polls again.
///
/// # Safety
/// `p` from `vz_store_new` or `vz_store_chosen`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_store_probes(p: *mut StoreRun) -> i64 {
    let keys: Vec<String> = unsafe { &*p }.probes();
    set_out(serde_json::to_string(&keys).unwrap_or_default().into_bytes()) as i64
}

/// The answer to the next probe of the batch: the key's size, or −1 when it does not exist. 0,
/// or minus the length of an error's message (`vz_failed` tells a failure from a rejection).
///
/// # Safety
/// `p` from `vz_store_new` or `vz_store_chosen`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_store_found(p: *mut StoreRun, size: i64) -> i64 {
    match unsafe { &mut *p }.found(if size < 0 { None } else { Some(size as u64) }) {
        Ok(()) => 0,
        Err(e) => err_out(e),
    }
}

/// The profile the run's store is decided to be so far (`StoreRun::profile`): its UTF-8 at
/// `vz_out()`, the length returned.
///
/// # Safety
/// `p` from `vz_store_new` or `vz_store_chosen`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_store_profile(p: *mut StoreRun) -> i64 {
    set_out(unsafe { &*p }.profile().as_bytes().to_vec()) as i64
}

/// Drops a store run without finishing it.
///
/// # Safety
/// `p` from `vz_store_new` or `vz_store_chosen`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_store_free(p: *mut StoreRun) {
    drop(unsafe { Box::from_raw(p) });
}

/// The store run of the profile the store chooser `c` chose (`StoreRun::chosen`), the host reading
/// at most `concurrency` objects at a time: it takes the chooser (consumed, whatever this gives),
/// whose listing it runs over, reading the store as the refinement chosen where one was, and whose
/// reads it counts and is served from. The run (a pointer, positive), or minus the length of an
/// error's message (`vz_failed` tells a failure from a rejection).
///
/// # Safety
/// `c` from `vz_store_choose_new`, not freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_store_chosen(c: *mut StoreChooser, concurrency: u32) -> i64 {
    let c = unsafe { Box::from_raw(c) };
    match StoreRun::chosen(*c, concurrency as usize, Default::default()) {
        Ok(r) => Box::into_raw(Box::new(r)) as usize as i64,
        Err(e) => err_out(e),
    }
}

// ---- choosing a store's profile, apart from parsing it (src/run/choose.rs)

use crate::run::choose::{StoreChoice, StoreChooser};

/// A chooser of the profile of the store whose listing is `listing` (the JSON `[[key, size],
/// ...]`, from `vz_alloc`, consumed): the chooser (a pointer, positive), or minus the length of an
/// error's message.
///
/// # Safety
/// `listing`/`nl` from `vz_alloc`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_store_choose_new(listing: *mut u8, nl: usize) -> i64 {
    let l = unsafe { Vec::from_raw_parts(listing, nl, nl) };
    match serde_json::from_slice::<Vec<(String, u64)>>(&l) {
        // the defaults, the limits of the run that takes it (`vz_store_chosen`)
        Ok(keys) => Box::into_raw(Box::new(StoreChooser::new(keys, &crate::limits::Limits::default()))) as usize as i64,
        Err(e) => err_out(Error::Internal(format!("the listing: {e}"))),
    }
}

/// The store format the store chooser's listing's root keys chose (`StoreChooser::format`), as
/// UTF-8 at `vz_out()`, whose length this gives; 0 when no store format's keys choose the store.
/// A refusal while choosing names it, as a store run's does.
///
/// # Safety
/// `c` from `vz_store_choose_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_store_choose_format(c: *mut StoreChooser) -> i64 {
    match unsafe { &*c }.format() {
        Some(f) => set_out(f.as_bytes().to_vec()) as i64,
        None => 0,
    }
}

/// The store chooser's next step (`StoreChooser::step`), as JSON at `vz_out()`, whose length this
/// gives: `{"read": [key, ...]}`, the documents to read whole and feed (`vz_store_choose_feed`);
/// `{"chosen": name}`, the profile; or `{}`, when no store format's keys choose the store. Minus
/// the length of an error's message.
///
/// # Safety
/// `c` from `vz_store_choose_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_store_choose_step(c: *mut StoreChooser) -> i64 {
    match unsafe { &mut *c }.step() {
        Ok(StoreChoice::Read(keys)) => set_out(serde_json::json!({ "read": keys }).to_string().into_bytes()) as i64,
        Ok(StoreChoice::Chosen(p)) => set_out(serde_json::json!({ "chosen": p }).to_string().into_bytes()) as i64,
        Ok(StoreChoice::None) => set_out(b"{}".to_vec()) as i64,
        Err(e) => err_out(e),
    }
}

/// The bytes of the document the store chooser asked for: its key (UTF-8 of `nk` bytes) and its
/// bytes (`n`), both from `vz_alloc`, consumed. 0, or minus the length of an error's message (a
/// failure, `vz_failed`: a document not asked for, or not its listed size).
///
/// # Safety
/// `c` from `vz_store_choose_new`; `key`/`nk` and `data`/`n` from `vz_alloc`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_store_choose_feed(c: *mut StoreChooser, key: *mut u8, nk: usize, data: *mut u8, n: usize) -> i64 {
    let key = String::from_utf8(unsafe { Vec::from_raw_parts(key, nk, nk) }).unwrap_or_default();
    let data = unsafe { Vec::from_raw_parts(data, n, n) };
    match unsafe { &mut *c }.feed(&key, data) {
        Ok(()) => 0,
        Err(e) => err_out(e),
    }
}

/// Drops a store chooser.
///
/// # Safety
/// `c` from `vz_store_choose_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vz_store_choose_free(c: *mut StoreChooser) {
    drop(unsafe { Box::from_raw(c) });
}

// ---- test hooks (feature `test-hooks`, built by `wasm/build.sh test` into
// rust/target/web-test; never in the shipped module)
