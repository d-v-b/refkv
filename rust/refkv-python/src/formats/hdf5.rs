//! The HDF5 profile's class (`Hdf5`).

use crate::formats::View;
use crate::{out_py, refused};
use pyo3::prelude::*;
use refkv_core::ir::Ir;
use refkv_core::layouts::Origin;
use std::sync::Arc;

/// An HDF5 input a run parsed (`Run.view()`, `StoreRun.view()`): its IR and its description (a
/// store run's, of each file it read), shared with the run and never changed, so that a layout
/// asks for the HDF5 convention's hierarchy from any thread, while the run is used for something
/// else or after it is gone.
#[pyclass(name = "Hdf5", module = "refkv._core", frozen)]
pub struct PyHdf5 {
    ir: Arc<Ir>,
    description: refkv_core::run::Shared,
    store: bool,
    chunking: refkv_core::out::Chunking,
}

#[pymethods]
impl PyHdf5 {
    /// The HDF5 convention's hierarchy (`project::hdf5::hierarchy`): its nodes as JSON, its
    /// documents and chunks in `out_py`'s form (the url empty) but for the edge chunks it copies,
    /// and those, each `(key, offset, length, padding)` of the file; or Rejected, and Failed for a failure of refkv's.
    #[allow(clippy::type_complexity)]
    fn hierarchy<'py>(&self, py: Python<'py>) -> PyResult<(String, Bound<'py, PyAny>, Vec<(String, u64, u64, u64)>)> {
        let (nodes, out, copies) = py
            .detach(|| refkv_core::project::hdf5::hierarchy(&self.ir, &*self.description, self.store, &self.chunking))
            .map_err(refused)?;
        // written and dropped a level at a time: a compound's nodes nest as deep as its datatype
        let nodes = serde_json::Value::Array(nodes.take());
        let text = refkv_core::infra::deep::to_text(&nodes);
        refkv_core::infra::deep::drop_json(nodes);
        Ok((text, out_py(py, &out)?, copies))
    }
    /// The key of the file a store run was named by, whose object URL the hierarchy's root names
    /// as its source; None for a file run.
    fn named_key(&self) -> Option<String> {
        self.description.named_key().filter(|_| self.store).map(str::to_string)
    }
}

pub fn view(py: Python<'_>, v: &View) -> PyResult<Py<PyAny>> {
    Ok(Py::new(py, PyHdf5 { ir: Arc::clone(&v.ir), description: Arc::clone(&v.description), store: matches!(v.origin, Origin::Store(_)), chunking: v.chunking })?.into_any())
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyHdf5>()
}
