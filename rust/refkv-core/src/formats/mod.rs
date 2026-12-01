//! Every format's module, `formats/<m>/mod.rs` (`<m>` the profile's name, `-` as `_`), by the
//! registry (formats/<name>/profile.json at the repository's root; build.rs), so that adding a
//! format adds its own directory and edits no shared list. A format's directory holds its parser,
//! its own modules (its description, plan, stored arrays, codecs, store run), its source model
//! (`schema.json`), and its projection (`project.rs`), which build.rs mounts as
//! `crate::project::<m>` beside the projections' shared helpers.

include!(concat!(env!("OUT_DIR"), "/modules.rs"));

/// The format families: each container's refinements (the profiles whose registry `chosen_by`
/// names it), which its parser asks, by the hooks its module's `refine.rs` defines, whether the
/// input is theirs; so no container names a refinement, and a refinement imports its container,
/// never the reverse (build.rs).
pub mod refinements {
    include!(concat!(env!("OUT_DIR"), "/refinements.rs"));
}
