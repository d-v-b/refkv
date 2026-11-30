//! The QPTIFF profile (spec/zarrify/qptiff.md): an Akoya QPTIFF is a TIFF, which the TIFF
//! parser reads (formats/tiff/) and finds to be QPTIFF; its projection is project.rs.

/// The QPTIFF profile's file run: a TIFF the TIFF parser found to be an Akoya QPTIFF
/// (spec/zarrify/qptiff.md §7
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/qptiff.md#7-qptiff-profile>), as
/// NDPI. Its files are not sniffed: they are TIFFs.
pub struct Profile;

impl crate::run::FileProfile for Profile {
    type Description = crate::formats::tiff::description::Description;
    // refkv's plan is still JSON (`tiff::plan::plan`), which the projection makes itself
    type Plan = ();
    fn plan(&self, _: &crate::ir::Ir, _: &crate::formats::tiff::description::Description, _: &crate::out::Chunking) -> crate::error::Res<()> {
        Ok(())
    }
    fn parser(&self, size: u64) -> crate::run::AnyParser {
        crate::run::AnyParser::of::<crate::formats::tiff::Tiff>(size)
    }
    fn project(&self, ir: &crate::ir::Ir, description: &crate::formats::tiff::description::Description, url: &str, copied: &crate::project::Copied, _chunking: &crate::out::Chunking) -> crate::error::Res<crate::out::Out> {
        crate::project::qptiff::project(ir, description, url, copied)
    }
    fn reads(&self, ir: &crate::ir::Ir, description: &crate::formats::tiff::description::Description, _chunking: &crate::out::Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
        crate::project::qptiff::reads(ir, description)
    }
}
