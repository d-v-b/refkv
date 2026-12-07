//! The reads of one input, shared by the choice of its profile and the run of that profile
//! (spec/zarrify.md §1.10 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>):
//! the caller's limits, the requests and the bytes read so far, and the bounds its documents are
//! parsed within. The chooser reads through it and hands it to the run of the profile it chose
//! (`crate::run::Run::chosen`, `crate::run::store::StoreRun::chosen`), so that what it read is
//! counted once, toward the same limits, and is not read again.

use crate::error::{Error, Res};
use crate::infra::json::{Jv, Within};
use crate::limits::Limits;

/// What a reader reads: a file's ranges, or a store's objects (its limits' defaults and the
/// words of its refusals).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Of {
    File,
    Store,
}

/// The limits, counts and bounds of one input's reads.
#[derive(Clone, Debug)]
pub struct Reader {
    of: Of,
    /// the limits the caller set (each IR the parser builds has them too)
    limits: Limits,
    /// the requests and the bytes the input may be read with (the limits `requests` and
    /// `bytes_read`, else defaults)
    most_requests: u64,
    most_bytes: u64,
    requests: u64,
    bytes: u64,
    /// the bounds of the caller's limits a document is parsed within (`json_bytes`, `json_depth`)
    pub json: Within,
}

impl Reader {
    /// The reader of a file of `size` bytes: by default `2^20 + size / 64` requests and
    /// `2^24 + 2 × size` bytes.
    pub fn file(size: u64, limits: &Limits) -> Reader {
        let requests = (1u64 << 20).saturating_add(size / 64);
        let bytes = (1u64 << 24).saturating_add(size.saturating_mul(2));
        Reader::of(Of::File, limits, requests, bytes)
    }

    /// The reader of a store whose listing is `keys`: by default `2^20 + 4 × o` requests and
    /// `2^24 + 2 × Z` bytes for `o` objects of `Z` bytes in all, raised by each object the run
    /// finds ([`Reader::found`]).
    pub fn store(keys: &[(String, u64)], limits: &Limits) -> Reader {
        let total = keys.iter().fold(0u64, |a, k| a.saturating_add(k.1));
        let requests = (1u64 << 20).saturating_add((keys.len() as u64).saturating_mul(4));
        let bytes = (1u64 << 24).saturating_add(total.saturating_mul(2));
        Reader::of(Of::Store, limits, requests, bytes)
    }

    fn of(of: Of, limits: &Limits, requests: u64, bytes: u64) -> Reader {
        Reader {
            of,
            limits: limits.clone(),
            most_requests: limits.or("requests", requests),
            most_bytes: limits.or("bytes_read", bytes),
            requests: 0,
            bytes: 0,
            json: Within::of(limits),
        }
    }

    /// The limits the caller set.
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// The requests made so far.
    pub fn requests(&self) -> u64 {
        self.requests
    }

    /// The bytes read so far.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// `requests` requests of `bytes` bytes in all, counted: past either limit, a budget error
    /// naming it. A caller charges reads before it makes them where it can, so that a read past
    /// the limits is refused before it is made.
    pub fn charge(&mut self, requests: u64, bytes: u64) -> Res<()> {
        self.requests = self.requests.saturating_add(requests);
        self.bytes = self.bytes.saturating_add(bytes);
        let (reads, read) = match self.of {
            Of::File => ("reads", "read"),
            Of::Store => ("object reads", "bytes read"),
        };
        if self.requests > self.most_requests {
            return Err(Error::over("requests", format!("more than {} {reads}", self.most_requests)));
        }
        if self.bytes > self.most_bytes {
            return Err(Error::over("bytes_read", format!("more than {} {read}", self.most_bytes)));
        }
        Ok(())
    }

    /// A store's object of `size` bytes, found by a probe: the defaults the caller did not set
    /// grow as they would have had the listing held it, by 4 requests and `2 × size` bytes.
    pub fn found(&mut self, size: u64) {
        if self.limits.get("requests").is_none() {
            self.most_requests = self.most_requests.saturating_add(4);
        }
        if self.limits.get("bytes_read").is_none() {
            self.most_bytes = self.most_bytes.saturating_add(size.saturating_mul(2));
        }
    }

    /// The store's document `key`, whose bytes are `data`, parsed within [`Reader::json`]
    /// (spec/zarrify.md §1.6 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#16-json-documents>):
    /// an error names the key.
    pub fn document(&self, key: &str, data: &[u8]) -> Res<Jv> {
        crate::infra::json::parse(data, &self.json).map(|d| d.value).map_err(|e| crate::infra::json::keyed(e, key))
    }
}
