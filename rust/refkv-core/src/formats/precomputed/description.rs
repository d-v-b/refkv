//! The precomputed store format's description of a store (spec/zarrify/precomputed.md §11.4
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/precomputed.md#114-the-description>):
//! `info` as parsed, which refkv's plan and projection (`project.rs`) read. Its JSON, a host's
//! `description()`, is its `Serialize`'s.

use serde::Serialize;

/// The description: `info`'s JSON text, as parsed, the documents the IR holds (`info`), and the
/// keys the listing ignored that the store reader recorded.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub info: String,
    pub documents: Vec<String>,
    /// the recorded ignored keys, in the order of their UTF-8 bytes (`StoreParser::ignored`);
    /// none written when there are none
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ignored: Vec<String>,
}

impl crate::parsed::Description for Description {
    fn unlisted(&self) -> crate::parsed::Unlisted {
        crate::parsed::Unlisted { ignored: self.ignored.clone(), empty_dirs: Vec::new() }
    }
}
