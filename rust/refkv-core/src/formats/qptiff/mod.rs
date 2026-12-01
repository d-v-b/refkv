//! The QPTIFF profile (spec/zarrify/qptiff.md): an Akoya QPTIFF is a TIFF, which the TIFF
//! parser reads (formats/tiff/) and finds to be QPTIFF; its projection is project.rs.

/// The QPTIFF profile's file run: a TIFF the TIFF parser found to be an Akoya QPTIFF
/// (spec/zarrify/qptiff.md §7
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/qptiff.md#7-qptiff-profile>), as
/// NDPI. Its files are not sniffed: they are TIFFs.
pub struct Profile;

impl crate::run::FileProfile for Profile {
    type Description = serde_json::Value;
    type Plan = ();
    fn plan(&self, _: &crate::ir::Ir, _: &serde_json::Value, _: &crate::out::Chunking) -> crate::error::Res<()> {
        Ok(())
    }
    fn parser(&self, size: u64) -> crate::run::AnyParser {
        crate::run::AnyParser::of::<crate::formats::tiff::Tiff>(size)
    }
    fn project(&self, ir: &crate::ir::Ir, description: &serde_json::Value, url: &str, copied: &crate::project::Copied, _chunking: &crate::out::Chunking) -> crate::error::Res<crate::out::Out> {
        crate::project::qptiff::project(ir, description, url, copied)
    }
    fn reads(&self, ir: &crate::ir::Ir, description: &serde_json::Value, _chunking: &crate::out::Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
        crate::project::qptiff::reads(ir, description)
    }
}
