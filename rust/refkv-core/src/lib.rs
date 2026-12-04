//! refkv's Rust core: sans-IO parsers of each format into refkv's internal intermediate
//! representation (design/ARCHITECTURE.md §3
//! <https://github.com/d-v-b/refkv/blob/main/design/ARCHITECTURE.md#3-proposal-an-intermediate-representation>),
//! a compact columnar IR with runs, with its invariants, the checker of a source model schema, the
//! projections, the run and the hosts' rules. The core has no I/O and builds for wasm32; the Python
//! bindings are a crate of their own (rust/refkv-python/src/lib.rs, the module `refkv._core`).

pub mod array;
pub mod error;
pub mod expr;
pub mod formats;
pub mod host;
pub mod infra;
pub mod ir;
pub mod layouts;
pub mod manifest;
pub mod out;
pub mod parse;
pub mod parsed;
pub mod project;
pub mod routines;
pub mod rules;
pub mod run;
pub mod stored_type;
pub mod zarr_stored;

#[cfg(target_arch = "wasm32")]
pub mod wasm;

pub(crate) use parse::parser;
pub use parse::{parse_bytes, parse_typed, Parser};
