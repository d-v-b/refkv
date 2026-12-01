//! The QPTIFF profile (spec/zarrify/qptiff.md): an Akoya QPTIFF is a TIFF, which the TIFF
//! parser reads (formats/tiff/) and finds to be QPTIFF; its projection is project.rs.

/// The QPTIFF profile's file run: a TIFF the TIFF parser found to be an Akoya QPTIFF
/// (spec/zarrify/qptiff.md §7
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/qptiff.md#7-qptiff-profile>), as
/// NDPI. Its files are not sniffed: they are TIFFs.
pub struct Profile;

impl crate::run::FileProfile for Profile {
    type Description = crate::formats::tiff::description::Description;
    type Plan = crate::formats::tiff::plan::QptiffPlan;
    fn plan(&self, _: &crate::ir::Ir, description: &crate::formats::tiff::description::Description, _: &crate::out::Chunking) -> crate::error::Res<Self::Plan> {
        crate::formats::tiff::plan::plan_qptiff(description)
    }
    fn parser(&self, size: u64) -> crate::run::AnyParser {
        crate::run::AnyParser::of::<crate::formats::tiff::Tiff>(size)
    }
    fn project(&self, ir: &crate::ir::Ir, description: &crate::formats::tiff::description::Description, url: &str, copied: &crate::project::Copied, chunking: &crate::out::Chunking) -> crate::error::Res<crate::out::Out> {
        let plan = crate::run::FileProfile::plan(self, ir, description, chunking)?;
        crate::project::qptiff::project(ir, &plan, url, copied)
    }
    fn reads(&self, ir: &crate::ir::Ir, description: &crate::formats::tiff::description::Description, chunking: &crate::out::Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
        crate::project::qptiff::reads(ir, &crate::run::FileProfile::plan(self, ir, description, chunking)?)
    }
}
