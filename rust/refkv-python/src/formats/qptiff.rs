//! The QPTIFF profile's class: the TIFF profile's OME image (`tiff.rs`).

use crate::formats::View;
use pyo3::prelude::*;

pub fn view(py: Python<'_>, v: &View) -> PyResult<Py<PyAny>> {
    super::tiff::view(py, v)
}

pub fn register(_m: &Bound<'_, PyModule>) -> PyResult<()> {
    Ok(())
}
