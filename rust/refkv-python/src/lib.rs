//! refkv's Python bindings to the Rust core (rust/refkv-core), compiled into the package
//! as the module `refkv._core`: runs (a format's parser and the read planner, sans-IO), and
//! the IR's columns, tables and per-element reads.

mod formats;
mod phkv;
mod vzip;

use refkv_core::ir::check;
use refkv_core::layouts::Origin;
use refkv_core::ir::*;
use refkv_core::ir::types::{self, Val};
use pyo3::exceptions::{PyException, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyCapsule, PyDict, PyList};
use refkv_core::array::arrow::arrow_array::ffi::FFI_ArrowArray;
use refkv_core::array::arrow::arrow_array::ffi_stream::FFI_ArrowArrayStream;
use refkv_core::array::arrow::arrow_array::{Array, RecordBatch, RecordBatchIterator, StructArray};
use refkv_core::array::arrow::arrow_schema::ffi::FFI_ArrowSchema;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pyo3::create_exception!(refkv._core, Rejected, PyException);
pyo3::create_exception!(refkv._core, BudgetExceeded, Rejected);
pyo3::create_exception!(refkv._core, Failed, PyValueError);
pyo3::create_exception!(refkv._core, SealRefused, PyValueError);

/// The core's error, by its variant (`refkv_core::error::Error`): Rejected for a rejection of the
/// input, Failed for a failure of refkv's on an input it accepted, such as a payload over the limit
/// only with its checksums (spec/zarrify.md §1.2
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>), or a bug.
pub(crate) fn refused(e: refkv_core::error::Error) -> PyErr {
    if let Some(limit) = e.limit() {
        // a limit the caller may raise: BudgetExceeded, a Rejected that names it as `limit`
        return Python::attach(|py| {
            let err = BudgetExceeded::new_err(e.to_string());
            match err.value(py).setattr("limit", limit) {
                Ok(()) => err,
                Err(set) => set,
            }
        });
    }
    if e.is_rejection() { Rejected::new_err(e.to_string()) } else { Failed::new_err(e.to_string()) }
}

/// The limits a caller sets (`refkv_core::limits`), from `{name: value}`: ValueError for a name of no
/// limit, or a value below 0 or past 2^64 - 1, the first by name.
fn limits_of(given: Option<HashMap<String, i128>>) -> PyResult<refkv_core::limits::Limits> {
    // the names first, then the values, each by name: the first of several bad ones reported is
    // the same each run
    let mut given: Vec<(String, i128)> = given.unwrap_or_default().into_iter().collect();
    given.sort();
    given.iter().try_for_each(|(name, _)| refkv_core::limits::check(name)).map_err(PyValueError::new_err)?;
    let mut set = Vec::with_capacity(given.len());
    for (name, value) in &given {
        let v = u64::try_from(*value).map_err(|_| PyValueError::new_err(format!("the limit {name:?} is {value}, not an integer from 0 to 2^64 - 1")))?;
        set.push((name.as_str(), v));
    }
    refkv_core::limits::Limits::new(set).map_err(PyValueError::new_err)
}
pyo3::create_exception!(refkv._core, Violation, PyException);
pyo3::create_exception!(refkv._core, NoCodec, PyValueError);

fn bytes_of<T: Copy, const N: usize>(v: &[T], f: impl Fn(T) -> [u8; N]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len() * N);
    for &x in v {
        out.extend_from_slice(&f(x));
    }
    out
}

fn to_py<'py>(py: Python<'py>, v: &Val) -> PyResult<Bound<'py, PyAny>> {
    Ok(match v {
        Val::Int(i) => {
            if let Ok(x) = i64::try_from(*i) {
                x.into_pyobject(py)?.into_any()
            } else {
                (*i as u64).into_pyobject(py)?.into_any()
            }
        }
        Val::Float(f) => f.into_pyobject(py)?.into_any(),
        Val::Str(s) => s.into_pyobject(py)?.into_any(),
        Val::Bytes(b) => PyBytes::new(py, b).into_any(),
        Val::List(items) => {
            let out: Vec<Bound<'py, PyAny>> = items
                .iter()
                .map(|x| to_py(py, x))
                .collect::<PyResult<_>>()?;
            PyList::new(py, out)?.into_any()
        }
        Val::Rec(fields) => {
            let d = PyDict::new(py);
            for (k, x) in fields {
                d.set_item(k, to_py(py, x)?)?;
            }
            d.into_any()
        }
    })
}

#[pyclass(name = "Ir", module = "refkv._core")]
pub struct PyIr {
    pub ir: Arc<Ir>,
    types: Mutex<HashMap<u32, Option<types::Ty>>>,
}

impl PyIr {
    pub fn new(ir: Ir) -> Self {
        PyIr::of(Arc::new(ir))
    }
    /// An IR a run keeps (`Run::parsed`), shared with it.
    pub fn of(ir: Arc<Ir>) -> Self {
        PyIr {
            ir,
            types: Mutex::new(HashMap::new()),
        }
    }
    fn idx(&self, i: i64) -> PyResult<u32> {
        if i < 0 || i as usize >= self.ir.len() {
            return Err(PyValueError::new_err(format!("no element {i}")));
        }
        Ok(i as u32)
    }
}

#[pymethods]
impl PyIr {
    fn __len__(&self) -> usize {
        self.ir.len()
    }

    #[getter]
    fn size(&self) -> u64 {
        self.ir.size
    }

    /// The dense columns as little-endian bytes: kind u1, parent u4, name u4,
    /// nidx u8, type u4, space u4, start u8, len u8.
    fn columns<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new(py);
        let ir = &self.ir;
        d.set_item("kind", PyBytes::new(py, &ir.kind))?;
        d.set_item(
            "parent",
            PyBytes::new(py, &bytes_of(&ir.parent, u32::to_le_bytes)),
        )?;
        d.set_item(
            "name",
            PyBytes::new(py, &bytes_of(&ir.name, u32::to_le_bytes)),
        )?;
        d.set_item(
            "nidx",
            PyBytes::new(py, &bytes_of(&ir.nidx, u64::to_le_bytes)),
        )?;
        d.set_item(
            "type",
            PyBytes::new(py, &bytes_of(&ir.ty, u32::to_le_bytes)),
        )?;
        d.set_item(
            "space",
            PyBytes::new(py, &bytes_of(&ir.space, u32::to_le_bytes)),
        )?;
        d.set_item(
            "start",
            PyBytes::new(py, &bytes_of(&ir.start, u64::to_le_bytes)),
        )?;
        d.set_item(
            "len",
            PyBytes::new(py, &bytes_of(&ir.len, u64::to_le_bytes)),
        )?;
        Ok(d)
    }

    fn names(&self) -> Vec<String> {
        self.ir.names.list.clone()
    }
    fn types(&self) -> Vec<String> {
        self.ir.types.list.clone()
    }
    fn forms(&self) -> Vec<String> {
        self.ir.forms.list.iter().map(|f| f.text()).collect()
    }
    /// (run root, count, stride)
    fn runs(&self) -> Vec<(u32, u64, u64)> {
        self.ir.runs.clone()
    }
    /// (element, form id)
    fn form_ids(&self) -> Vec<(u32, u32)> {
        self.ir.form_of.clone()
    }
    /// (element, target)
    fn targets(&self) -> Vec<(u32, u32)> {
        self.ir.targets.clone()
    }
    /// (element, kind it had): aliases finish() made
    fn was(&self) -> Vec<(u32, u8)> {
        self.ir.was.clone()
    }
    /// (element, offset, length) into `value_bytes()`
    fn value_index(&self) -> Vec<(u32, u64, u32)> {
        self.ir.values.clone()
    }
    fn value_bytes<'py>(&self, py: Python<'py>) -> Bound<'py, PyBytes> {
        PyBytes::new(py, &self.ir.vbytes)
    }

    fn kind(&self, i: i64) -> PyResult<u8> {
        Ok(self.ir.kind[self.idx(i)? as usize])
    }
    fn parent(&self, i: i64) -> PyResult<i64> {
        let p = self.ir.parent[self.idx(i)? as usize];
        Ok(if p == NONE { -1 } else { p as i64 })
    }
    fn name(&self, i: i64) -> PyResult<String> {
        Ok(self.ir.name_of(self.idx(i)?))
    }
    fn nidx(&self, i: i64) -> PyResult<Option<u64>> {
        let k = self.ir.nidx[self.idx(i)? as usize];
        Ok(if k == NO_INDEX { None } else { Some(k) })
    }
    fn path(&self, i: i64) -> PyResult<String> {
        Ok(self.ir.path(self.idx(i)?))
    }
    /// The key of element `i` of a store IR (an object's, or a directory's) as the store lists it:
    /// its path with each name read back as the key segment it names, unescaped.
    fn key(&self, i: i64) -> PyResult<String> {
        Ok(self.ir.key(self.idx(i)?))
    }
    #[pyo3(name = "type")]
    fn type_(&self, i: i64) -> PyResult<String> {
        Ok(self
            .ir
            .types
            .get(self.ir.ty[self.idx(i)? as usize])
            .to_string())
    }
    fn space(&self, i: i64) -> PyResult<u32> {
        Ok(self.ir.space[self.idx(i)? as usize])
    }
    fn extent(&self, i: i64) -> PyResult<(u64, u64)> {
        let i = self.idx(i)? as usize;
        Ok((self.ir.start[i], self.ir.len[i]))
    }
    fn run(&self, i: i64) -> PyResult<Option<(u64, u64)>> {
        Ok(self.ir.run(self.idx(i)?))
    }
    fn form(&self, i: i64) -> PyResult<Option<String>> {
        Ok(self.ir.form(self.idx(i)?).map(|f| f.text()))
    }
    fn target(&self, i: i64) -> PyResult<i64> {
        let t = self.ir.target(self.idx(i)?);
        Ok(if t == NONE { -1 } else { t as i64 })
    }
    fn was_kind(&self, i: i64) -> PyResult<Option<u8>> {
        Ok(self.ir.was_kind(self.idx(i)?))
    }
    fn raw<'py>(&self, py: Python<'py>, i: i64) -> PyResult<Option<Bound<'py, PyBytes>>> {
        Ok(self
            .ir
            .value_bytes(self.idx(i)?)
            .map(|b| PyBytes::new(py, b)))
    }
    /// The decoded value: decode(type, its bytes), or None when the parser kept no bytes.
    fn value<'py>(&self, py: Python<'py>, i: i64) -> PyResult<Option<Bound<'py, PyAny>>> {
        let i = self.idx(i)?;
        let Some(raw) = self.ir.value_bytes(i) else {
            return Ok(None);
        };
        let tid = self.ir.ty[i as usize];
        // the cache's lock is released before to_py makes Python objects: on a free-threaded
        // build, a thread blocked on it while attached would hold up a stop-the-world pause
        // (the garbage collector's) that the holder's allocation waits for
        let v = {
            let mut cache = self.types.lock().unwrap();
            let ty = cache
                .entry(tid)
                .or_insert_with(|| types::parse(self.ir.types.get(tid)).ok());
            let Some(ty) = ty else { return Ok(None) };
            types::decode(ty, raw).map_err(|e| PyValueError::new_err(e.to_string()))?
        };
        Ok(Some(to_py(py, &v)?))
    }
    fn children(&self, i: i64) -> PyResult<Vec<u32>> {
        Ok(self.ir.children(self.idx(i)?).to_vec())
    }
    fn child(&self, i: i64, name: &str) -> PyResult<Option<u32>> {
        let i = self.idx(i)?;
        Ok(self
            .ir
            .children(i)
            .iter()
            .copied()
            .find(|&c| self.ir.name_of(c) == name))
    }
    /// Coverage, injectivity, the root and the names, and the other invariants
    /// (design/IR.md §1
    /// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#1-elements>); raises
    /// Violation.
    fn check(&self) -> PyResult<()> {
        check::check(&self.ir).map_err(|e| Violation::new_err(e.to_string()))
    }
    /// The leaves in source order, as ranges (adjacent ones merged).
    fn leaves(&self) -> PyResult<Vec<(u64, u64)>> {
        check::leaves(&self.ir).map_err(|e| Violation::new_err(e.to_string()))
    }
    fn memory(&self) -> usize {
        self.ir.memory()
    }
    /// The data members of element `i`, runs expanded: four lists (name index,
    /// start, length, form id).
    fn members(&self, i: i64) -> PyResult<(Vec<u64>, Vec<u64>, Vec<u64>, Vec<u32>)> {
        let m = self.ir.members(self.idx(i)?);
        Ok((
            m.iter().map(|x| x.0).collect(),
            m.iter().map(|x| x.1).collect(),
            m.iter().map(|x| x.2).collect(),
            m.iter().map(|x| x.3).collect(),
        ))
    }
    /// The shared data sources recipes name.
    fn shared<'py>(&self, py: Python<'py>) -> Vec<Bound<'py, PyBytes>> {
        self.ir.shared.iter().map(|b| PyBytes::new(py, b)).collect()
    }
    /// A store IR's objects in id order: (key, virtual offset of its byte 0, size) (conventions
    /// design/IR.md §4 <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>), for reading
    /// an object described in place at virtual offsets; empty for a file IR.
    fn object_bases(&self) -> Vec<(String, u64, u64)> {
        let src = self.ir.sources();
        src.objects.iter().map(|&o| (self.ir.key(o), src.base[o as usize], self.ir.len[o as usize])).collect()
    }
    /// A digest of every row (for comparing builds).
    fn digest(&self) -> u64 {
        self.ir.digest()
    }
    /// The arrays the source stores (spec/stored-array.md §2.5
    /// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#25-the-json-form>): one JSON
    /// document, the chain table and the descriptions.
    fn stored_arrays(&self) -> String {
        self.ir.stored.document(&self.ir).to_string()
    }
    /// The Zarr v3 data type that refkv's convention presents the elements of the stored array at
    /// position `array` as, from its stored type alone (`refkv_core::project::data_type::of`): a
    /// JSON object of `data_type`, `fill_value` (the type's zero), `endian` (`"little"`, `"big"`
    /// or null) and `trailing` (the length of a trailing axis of bytes, or null). None where the
    /// array has no stored type; ValueError where the convention presents none of it, or for a
    /// position the IR does not describe (OverflowError for one no `u32` holds).
    fn presented_type(&self, array: u32) -> PyResult<Option<String>> {
        let arrays = &self.ir.stored.arrays;
        let a = arrays.get(array as usize).ok_or_else(|| PyValueError::new_err(format!("no stored array {array}: the IR describes {}", arrays.len())))?;
        let Some(t) = &a.stored_type else { return Ok(None) };
        let d = refkv_core::project::data_type::of(t).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let endian = d.little.map(|l| if l { "little" } else { "big" });
        Ok(Some(serde_json::json!({"data_type": d.zarr, "fill_value": d.fill, "endian": endian, "trailing": d.trailing}).to_string()))
    }
    /// The rows of the chunk map (spec/stored-array.md §4
    /// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#4-the-chunk-map>) of the
    /// stored array at position `array` among the descriptions, in the map's order, each
    /// (coords, element, member, range, ranges, chain, skips): the unit's coordinates in storage
    /// order; the element that holds its bytes; where that element is in a run's subtree, the
    /// position of the run's member the unit is in; where the unit is part of the element, its
    /// (offset, length) within the element's bytes; or its ranges, each (object key or None for
    /// the parsed source, offset, length); the chain it is encoded with, None for its array's
    /// first; and the codecs it skips. Each is None where it does not apply. What `chunk_map()` gives as Arrow, for
    /// a caller without an Arrow reader.
    #[allow(clippy::type_complexity)]
    fn units(&self, array: u32) -> Vec<(Vec<u64>, Option<u32>, Option<u64>, Option<(u64, u64)>, Option<Vec<(Option<String>, u64, u64)>>, Option<u32>, Option<u64>)> {
        let map = &self.ir.stored.map;
        (0..map.len())
            .filter(|&k| map.array[k] == array)
            .map(|k| {
                let ranges = map.ranges_of(k).map(|r| {
                    r.map(|x| (map.range_object[x].map(|o| map.objects[o as usize].clone()), map.range_offset[x], map.range_length[x])).collect()
                });
                (map.coords_of(k).to_vec(), map.element[k], map.member[k], map.range[k], ranges, map.chain[k], map.skips[k])
            })
            .collect()
    }
    /// The chunk map (spec/stored-array.md §4
    /// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#4-the-chunk-map>): an object
    /// of the Arrow PyCapsule interface, one record batch.
    fn chunk_map(&self) -> PyResult<PyChunkMap> {
        let batch = refkv_core::array::arrow::batch(&self.ir.stored.map).map_err(|e| Failed::new_err(e.to_string()))?;
        Ok(PyChunkMap { batch })
    }
    /// The manifest (spec/stored-array.md §4.3
    /// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#43-the-manifest>): the chunk
    /// map resolved into the sources' terms, an object of the Arrow PyCapsule interface, one record
    /// batch.
    fn manifest(&self) -> PyResult<PyChunkMap> {
        let m = refkv_core::manifest::manifest(&self.ir).map_err(refused)?;
        let batch = refkv_core::manifest::arrow::batch(&m).map_err(|e| Failed::new_err(e.to_string()))?;
        Ok(PyChunkMap { batch })
    }
    /// The arrays table (spec/stored-array.md §4.4
    /// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#44-the-arrays-table>): a row
    /// for each stored array, units or none, an object of the Arrow PyCapsule interface, one record
    /// batch.
    fn arrays(&self) -> PyResult<PyChunkMap> {
        let t = refkv_core::manifest::arrays::arrays(&self.ir).map_err(refused)?;
        let batch = refkv_core::manifest::arrays::arrow::batch(&t).map_err(|e| Failed::new_err(e.to_string()))?;
        Ok(PyChunkMap { batch })
    }
    fn runs_count(&self) -> usize {
        self.ir.runs.len()
    }
    fn budget<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new(py);
        if let Some(b) = &self.ir.budget {
            d.set_item("records", (b.spent_records, b.records))?;
            d.set_item("elements", (b.spent_elements, b.elements))?;
            d.set_item("descriptions", (b.spent_descriptions, b.descriptions))?;
            d.set_item("rows", (b.spent_rows, b.rows))?;
        }
        Ok(d)
    }

    /// An IR from its columns, for tests of the checker: each element's name (default `""`)
    /// and name index (default none) are `name` and `nidx` when given.
    #[staticmethod]
    #[allow(clippy::too_many_arguments)]
    #[pyo3(signature = (size, kind, parent, start, len, space, runs, targets, name=None, nidx=None))]
    fn from_table(
        size: u64,
        kind: Vec<u8>,
        parent: Vec<i64>,
        start: Vec<u64>,
        len: Vec<u64>,
        space: Vec<u32>,
        runs: Vec<(u32, u64, u64)>,
        targets: Vec<(u32, u32)>,
        name: Option<Vec<String>>,
        nidx: Option<Vec<Option<u64>>>,
    ) -> PyResult<PyIr> {
        let n = kind.len();
        let mut ir = Ir {
            size,
            budget: None,
            ..Default::default()
        };
        ir.types.id("");
        ir.names.id("");
        ir.kind = kind;
        ir.parent = parent
            .iter()
            .map(|&p| if p < 0 { NONE } else { p as u32 })
            .collect();
        ir.name = match name {
            Some(v) => v.iter().map(|s| ir.names.id(s)).collect(),
            None => vec![0; n],
        };
        ir.nidx = match nidx {
            Some(v) => v.into_iter().map(|x| x.unwrap_or(NO_INDEX)).collect(),
            None => vec![NO_INDEX; n],
        };
        ir.ty = vec![0; n];
        ir.space = space;
        ir.start = start;
        ir.len = len;
        ir.runs = runs;
        ir.targets = targets;
        ir.finished = true;
        if [
            ir.parent.len(),
            ir.start.len(),
            ir.len.len(),
            ir.space.len(),
            ir.name.len(),
            ir.nidx.len(),
        ]
        .iter()
        .any(|&m| m != n)
        {
            return Err(PyValueError::new_err("columns of different lengths"));
        }
        ir.build_children();
        Ok(PyIr::new(ir))
    }
}

/// An IR's chunk map as one Arrow record batch, for the Arrow PyCapsule interface
/// (<https://arrow.apache.org/docs/format/CDataInterface/PyCapsuleInterface.html>): pyarrow,
/// polars or nanoarrow read it without a copy. A requested schema is ignored: the batch is given
/// in its own.
#[pyclass(name = "ChunkMap", module = "refkv._core", frozen)]
pub struct PyChunkMap {
    batch: RecordBatch,
}

fn arrow_err(e: impl std::fmt::Display) -> PyErr {
    Failed::new_err(e.to_string())
}

#[pymethods]
impl PyChunkMap {
    fn __len__(&self) -> usize {
        self.batch.num_rows()
    }
    /// The schema, a capsule named `arrow_schema`.
    fn __arrow_c_schema__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyCapsule>> {
        let schema = FFI_ArrowSchema::try_from(self.batch.schema().as_ref()).map_err(arrow_err)?;
        PyCapsule::new_with_value(py, schema, c"arrow_schema")
    }
    /// The batch as a struct array: capsules named `arrow_schema` and `arrow_array`.
    #[pyo3(signature = (requested_schema=None))]
    fn __arrow_c_array__<'py>(&self, py: Python<'py>, requested_schema: Option<Bound<'py, PyAny>>)
                              -> PyResult<(Bound<'py, PyCapsule>, Bound<'py, PyCapsule>)> {
        let _ = requested_schema;
        let schema = FFI_ArrowSchema::try_from(self.batch.schema().as_ref()).map_err(arrow_err)?;
        let array = FFI_ArrowArray::new(&StructArray::from(self.batch.clone()).to_data());
        Ok((PyCapsule::new_with_value(py, schema, c"arrow_schema")?, PyCapsule::new_with_value(py, array, c"arrow_array")?))
    }
    /// A stream of the one batch, a capsule named `arrow_array_stream`.
    #[pyo3(signature = (requested_schema=None))]
    fn __arrow_c_stream__<'py>(&self, py: Python<'py>, requested_schema: Option<Bound<'py, PyAny>>) -> PyResult<Bound<'py, PyCapsule>> {
        let _ = requested_schema;
        let reader = RecordBatchIterator::new(vec![Ok(self.batch.clone())], self.batch.schema());
        PyCapsule::new_with_value(py, FFI_ArrowArrayStream::new(Box::new(reader)), c"arrow_array_stream")
    }
}

/// The values the CZI layout reads from a metadata XML (JSON), as the parser streams them.
#[pyfunction]
fn czi_xml_values(data: &[u8]) -> String {
    refkv_core::formats::czi::cxml::values(data, 1 << 26).to_json().to_string()
}

/// The y chunk lengths (JSON) and bands (rows a band holds, bands a tile row) of a
/// CZI level of r tile rows of height h (the last h2), w pixels of q bytes wide.
#[pyfunction]
fn czi_bands(h: u64, h2: u64, r: u64, w: u64, q: u64, uncompressed: bool) -> (String, u64, u64) {
    let (y, rows, per) = refkv_core::project::czi::plan::bands(h, h2, r, w, q, uncompressed, 1 << 24, 1 << 20);
    (y.to_string(), rows, per)
}

/// A run: a format's parser and the read planner (sans-IO). The host loops
/// `poll()` (the requests to make now, each a list of (start, end) spans: one
/// span a plain range request, several a multi-range one) and `complete(k,
/// parts, seconds)` (each span's bytes, or None for a multi-range request the
/// server did not answer with its ranges), until `poll()` gives None; then
/// `finish()` gives the IR, the description (JSON) and the planner's counts (JSON).
#[pyclass(name = "Run", module = "refkv._core")]
pub struct PyRun {
    r: Option<refkv_core::run::Run>,
    chunking: refkv_core::out::Chunking,
}

/// How refkv's convention cuts a source into chunks (`out::Chunking`): the edge chunk payload past
/// which a projection copies (`copy_threshold`), the frames of an MP3 chunk and the most of an MP4
/// or H5J one (`chunk_frames`), and the frames of a FLAC shard (`shard_frames`), each the
/// convention's when not given. A run holds one from its start (`Run(..., chunking=)`,
/// `StoreRun(..., chunking=)`); another than the convention's is for tests, and its output is not
/// the convention's.
#[pyclass(name = "Chunking", module = "refkv._core", frozen, eq, hash, from_py_object)]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PyChunking(pub refkv_core::out::Chunking);

#[pymethods]
impl PyChunking {
    #[new]
    #[pyo3(signature = (*, copy_threshold=None, chunk_frames=None, shard_frames=None))]
    fn new(copy_threshold: Option<usize>, chunk_frames: Option<usize>, shard_frames: Option<usize>) -> Self {
        PyChunking(refkv_core::out::Chunking::new(copy_threshold, chunk_frames, shard_frames))
    }
    #[getter]
    fn copy_threshold(&self) -> usize {
        self.0.copy_threshold
    }
    #[getter]
    fn chunk_frames(&self) -> usize {
        self.0.chunk_frames
    }
    #[getter]
    fn shard_frames(&self) -> usize {
        self.0.shard_frames
    }
    fn __repr__(&self) -> String {
        let c = self.0;
        format!("Chunking(copy_threshold={}, chunk_frames={}, shard_frames={})", c.copy_threshold, c.chunk_frames, c.shard_frames)
    }
}

impl PyRun {
    fn get(&mut self) -> PyResult<&mut refkv_core::run::Run> {
        self.r.as_mut().ok_or_else(|| PyValueError::new_err("finished"))
    }

    /// The host's run `r`, its planner set for experiments as the host asks.
    fn planned(mut r: refkv_core::run::Run, amplification: Option<f64>, byte_cost: Option<f64>, whole_below: Option<u64>,
               chunking: refkv_core::out::Chunking) -> PyRun {
        r.planner.cap_override = amplification;
        if let Some(c) = byte_cost {
            r.planner.byte_cost = c;
        }
        if let Some(w) = whole_below {
            r.planner.whole_below = w;
        }
        PyRun { r: Some(r), chunking }
    }
}

#[pymethods]
impl PyRun {
    #[new]
    #[pyo3(signature = (format, size, remote, concurrency, amplification=None, byte_cost=None, whole_below=None, chunking=None, limits=None))]
    #[allow(clippy::too_many_arguments)]
    fn new(format: &str, size: u64, remote: bool, concurrency: usize, amplification: Option<f64>, byte_cost: Option<f64>,
           whole_below: Option<u64>, chunking: Option<PyChunking>, limits: Option<HashMap<String, i128>>) -> PyResult<Self> {
        let f = refkv_core::run::Format::from_name(format).ok_or_else(|| PyValueError::new_err(format!("no format {format:?}")))?;
        let chunking = chunking.map(|c| c.0).unwrap_or_default();
        let limits = limits_of(limits)?;
        let r = refkv_core::run::Run::with_limits(f, size, remote, concurrency, chunking, &limits);
        Ok(PyRun::planned(r, amplification, byte_cost, whole_below, chunking))
    }
    /// The run of the profile `chooser` chose (`Run::chosen`), within the chooser's limits: it
    /// takes the chooser, whose reads it counts as its own and is served from, with no request.
    #[staticmethod]
    #[pyo3(signature = (chooser, remote, concurrency, amplification=None, byte_cost=None, whole_below=None, chunking=None))]
    #[allow(clippy::too_many_arguments)]
    fn chosen(mut chooser: PyRefMut<'_, PyChooser>, remote: bool, concurrency: usize, amplification: Option<f64>, byte_cost: Option<f64>,
              whole_below: Option<u64>, chunking: Option<PyChunking>) -> PyResult<Self> {
        let c = chooser.0.take().ok_or_else(|| PyValueError::new_err("the chooser was taken"))?;
        let chunking = chunking.map(|c| c.0).unwrap_or_default();
        let r = refkv_core::run::Run::chosen(c, remote, concurrency, chunking).map_err(refused)?;
        Ok(PyRun::planned(r, amplification, byte_cost, whole_below, chunking))
    }
    /// How the run's projection cuts the source, given at its start.
    #[getter]
    fn chunking(&self) -> PyChunking {
        PyChunking(self.chunking)
    }
    fn poll(&mut self, py: Python<'_>) -> PyResult<Option<Vec<Vec<(u64, u64)>>>> {
        let r = self.get()?;
        let got = py.detach(|| r.poll()).map_err(refused)?;
        Ok(got.map(|v| v.into_iter().map(|q| q.spans).collect()))
    }
    #[pyo3(signature = (k, parts, seconds))]
    fn complete(&mut self, k: usize, parts: Option<Vec<Vec<u8>>>, seconds: f64) -> PyResult<()> {
        self.get()?.complete(k, parts, seconds).map_err(refused)
    }
    /// A request the host made itself (n bytes in `seconds`), for the cost model.
    fn observe(&mut self, n: u64, seconds: f64) -> PyResult<()> {
        self.get()?.planner.observe(n, seconds);
        Ok(())
    }
    /// Bytes the host holds already (from offset): ranges in them need no request.
    fn seed(&mut self, offset: u64, data: Vec<u8>) -> PyResult<()> {
        self.get()?.planner.seed(offset, data);
        Ok(())
    }
    #[getter]
    fn multirange(&mut self) -> PyResult<Option<bool>> {
        Ok(self.get()?.planner.multirange)
    }
    #[setter]
    fn set_multirange(&mut self, v: Option<bool>) -> PyResult<()> {
        self.get()?.planner.multirange = v;
        Ok(())
    }
    /// The run's format: "hdf5" becomes "ims" once its parser finds the file is IMS.
    #[getter]
    fn format(&mut self) -> PyResult<&'static str> {
        Ok(self.get()?.format.name())
    }
    /// Whether the file names siblings (`Run::beside`), once `poll` gave None: the run has no
    /// output, and the host starts over with a store run of `format`.
    #[getter]
    fn beside(&mut self) -> PyResult<bool> {
        Ok(self.get()?.beside())
    }
    /// The planner's counts and model (JSON).
    fn stats(&mut self) -> PyResult<String> {
        Ok(self.get()?.planner.stats_json().to_string())
    }
    /// Finishes and projects: (the output in `out_py`'s form, the IR). `layouts`, when given, names the layouts written beside the
    /// image (a format's dataset layout, "dataset"; conventions §9
    /// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#9-dataset-layouts>); by
    /// default, every one. `checksums`: the host records the ranges' checksums, so that a
    /// sharded array's ranges are not joined across inner chunks (spec/zarrify.md §2.1
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#21-virtual-shards>).
    /// `written`: the host writes this output as it is; false for one it only builds another from,
    /// which is not held to the payload limit with checksums (`run::output`).
    #[pyo3(signature = (url, layouts=None, checksums=false, written=true))]
    fn output<'py>(&mut self, py: Python<'py>, url: &str, layouts: Option<Vec<String>>, checksums: bool,
                   written: bool) -> PyResult<(Bound<'py, PyAny>, PyIr)> {
        let r = self.r.take().ok_or_else(|| PyValueError::new_err("finished"))?;
        let chunking = r.chunking();
        let (o, ir) = py
            .detach(|| -> refkv_core::error::Res<_> {
                let f = r.finish_copied()?;
                let options = refkv_core::run::Options { layouts: layouts.as_deref(), checksums, written, chunking };
                Ok((f.output(url, &options)?, f.ir))
            })
            .map_err(refused)?;
        Ok((out_py(py, &o)?, PyIr::new(ir)))
    }
    fn finish(&mut self, py: Python<'_>) -> PyResult<(PyIr, String, String)> {
        let r = self.r.take().ok_or_else(|| PyValueError::new_err("finished"))?;
        let (ir, description, stats) = py.detach(|| r.finish()).map_err(refused)?;
        // written and dropped a level at a time: a description may be as deep as its input
        let text = refkv_core::infra::deep::to_text(&description);
        refkv_core::infra::deep::drop_json(description);
        Ok((PyIr::new(ir), text, stats.to_string()))
    }
    /// Leaves the built-in projection's reads out of the run, before its first poll
    /// (`Run::defer_projection`): `poll()` gives None once the IR is whole, `ir()` gives it, and
    /// a host that wants the built-in output calls `begin_projection()`, polls again until
    /// None, then `project(...)`, as often as it likes.
    fn defer_projection(&mut self) -> PyResult<()> {
        self.get()?.defer_projection();
        Ok(())
    }
    /// Asks for the stored arrays described in full, before the run is done (`Run::describe`):
    /// the parser may read what only that description needs.
    fn describe(&mut self) -> PyResult<()> {
        self.get()?.describe().map_err(refused)
    }
    /// The caller named the run's profile, before the first poll (`Run::named`): a container's run
    /// reads the file as the container's alone.
    fn named(&mut self) -> PyResult<()> {
        self.get()?.named().map_err(refused)
    }
    /// Asks for the built-in projection's reads (`Run::begin_projection`).
    fn begin_projection(&mut self) -> PyResult<()> {
        self.get()?.begin_projection().map_err(refused)
    }
    /// The profile's description of the source (JSON), of a run that is done (`Run::description`).
    fn description(&mut self) -> PyResult<String> {
        let (_, description) = self.get()?.parsed().map_err(refused)?;
        description.to_text().map_err(refused)
    }
    /// The IR of a run that is done, shared with the run, which is kept.
    fn ir(&mut self) -> PyResult<PyIr> {
        let (ir, _) = self.get()?.parsed().map_err(refused)?;
        Ok(PyIr::of(Arc::clone(ir)))
    }
    /// The input as its format's own class gives it (`formats`), its IR and description shared
    /// with the run; None for a format that has none.
    fn view(&mut self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let r = self.get()?;
        let (ir, description) = r.shared().map_err(refused)?;
        formats::view(py, r.format.name(), &formats::View { ir, description, origin: Origin::File(r.format), held: None, chunking: r.chunking() })
    }
    /// What makes the references to the source's bytes of a run that is done (`SourceEntries`):
    /// its IR and description, shared with the run, which is kept.
    fn source(&mut self) -> PyResult<PySourceEntries> {
        let r = self.get()?;
        let (ir, description) = r.shared().map_err(refused)?;
        Ok(PySourceEntries { profile: r.format.name().to_string(), ir, unlisted: description.unlisted() })
    }
    /// `output`, of a run that is kept (`Run::project`): the output alone, in `out_py`'s form.
    #[pyo3(signature = (url, layouts=None, checksums=false, written=true))]
    fn project<'py>(&mut self, py: Python<'py>, url: &str, layouts: Option<Vec<String>>, checksums: bool,
                    written: bool) -> PyResult<Bound<'py, PyAny>> {
        let r = &*self.get()?;
        let o = py.detach(|| r.project(url, layouts.as_deref(), checksums, written)).map_err(refused)?;
        out_py(py, &o)
    }
}

/// What makes the references to the bytes of an input a run parsed (`source::write`): its IR,
/// shared with the run and never changed, and the store's keys no object holds, so `entries()` may be called from any
/// thread, as often as the host likes, while the run is used for something else (its output) or
/// after it is gone.
#[pyclass(name = "SourceEntries", module = "refkv._core", frozen)]
pub struct PySourceEntries {
    /// the convention's profile: a store's, the run's profile
    profile: String,
    ir: Arc<Ir>,
    /// the store's keys no object holds, which `refkv_source` records (`Description::unlisted`)
    unlisted: refkv_core::parsed::Unlisted,
}

#[pymethods]
impl PySourceEntries {
    /// The entries under `refkv_source` that reference the source's bytes (`out_py`'s form, the url
    /// empty): `refkv_source/file`, a file's; for a store, every object that is not empty under
    /// `refkv_source/objects/`, with the keys of the empty objects and those its listing ignored
    /// on `refkv_source`'s source metadata. A built-in output leaves out the objects its other
    /// entries reference whole. Failed for a failure of refkv's.
    fn entries<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let o = py.detach(|| {
            let mut o = refkv_core::out::Out::new("");
            refkv_core::project::source::write(&mut o, &self.ir, &self.unlisted, &self.profile).map(|_| o)
        }).map_err(refused)?;
        out_py(py, &o)
    }
}

/// A store run (src/store.rs): `StoreRun(format, listing, concurrency)` over the listing
/// [(key, size)]; the host loops `poll()` (the requests to make now, concurrently: (object
/// index, key, spans [(start, end)])) and `complete(k, parts)` (each span's bytes) until
/// `poll()` gives None; then `output(url)` or `finish()`. `ignore(keys, folders)`,
/// before the first poll, gives the keys the listing ignores.
#[pyclass(name = "StoreRun", module = "refkv._core")]
pub struct PyStoreRun {
    r: Option<refkv_core::run::store::StoreRun>,
    /// the run finished without an output (`parse`), kept
    parsed: Option<StoreParsed>,
    chunking: refkv_core::out::Chunking,
}

/// A store run finished without an output (`StoreRun.parse`): its format, IR, description, the
/// run's profile, and the run's counts with what it read for the projection.
struct StoreParsed {
    format: refkv_core::run::store::StoreFormat,
    ir: Arc<Ir>,
    description: refkv_core::run::Shared,
    profile: &'static str,
    stats: serde_json::Value,
    read: Arc<refkv_core::run::store::Read>,
}

impl PyStoreRun {
    fn get(&mut self) -> PyResult<&mut refkv_core::run::store::StoreRun> {
        self.r.as_mut().ok_or_else(|| PyValueError::new_err("finished"))
    }
}

#[pymethods]
impl PyStoreRun {
    #[new]
    #[pyo3(signature = (format, listing, concurrency, chunking=None, limits=None))]
    fn new(format: &str, listing: Vec<(String, u64)>, concurrency: usize, chunking: Option<PyChunking>,
           limits: Option<HashMap<String, i128>>) -> PyResult<Self> {
        let f = refkv_core::run::store::StoreFormat::from_name(format).ok_or_else(|| PyValueError::new_err(format!("no store format {format:?}")))?;
        let chunking = chunking.map(|c| c.0).unwrap_or_default();
        let limits = limits_of(limits)?;
        let r = refkv_core::run::store::StoreRun::with_limits(f, listing, concurrency, chunking, &limits).map_err(refused)?;
        Ok(PyStoreRun { r: Some(r), parsed: None, chunking })
    }
    /// The store run of the profile `chooser` chose (`StoreRun::chosen`), over the chooser's
    /// listing and within its limits: it takes the chooser, reads the store as the profile chosen
    /// (a refinement of its store format, where one was chosen), and counts the documents the
    /// chooser read as its own, serving them with no request.
    #[staticmethod]
    #[pyo3(signature = (chooser, concurrency, chunking=None))]
    fn chosen(mut chooser: PyRefMut<'_, PyStoreChooser>, concurrency: usize, chunking: Option<PyChunking>) -> PyResult<Self> {
        let c = chooser.0.take().ok_or_else(|| PyValueError::new_err("the chooser was taken"))?;
        let chunking = chunking.map(|c| c.0).unwrap_or_default();
        let r = refkv_core::run::store::StoreRun::chosen(c, concurrency, chunking).map_err(refused)?;
        Ok(PyStoreRun { r: Some(r), parsed: None, chunking })
    }
    /// How the run's projection cuts the store's arrays, given at its start.
    #[getter]
    fn chunking(&self) -> PyChunking {
        PyChunking(self.chunking)
    }
    #[allow(clippy::type_complexity)]
    fn poll(&mut self, py: Python<'_>) -> PyResult<Option<Vec<(usize, String, Vec<(u64, u64)>)>>> {
        let r = self.get()?;
        let got = py.detach(|| r.poll()).map_err(refused)?;
        Ok(got.map(|v| v.into_iter().map(|q| (q.object, q.key, q.spans)).collect()))
    }
    fn complete(&mut self, k: usize, parts: Vec<Vec<u8>>) -> PyResult<()> {
        self.get()?.complete(k, parts).map_err(refused)
    }
    /// The run's counts (JSON).
    fn stats(&mut self) -> PyResult<String> {
        Ok(self.get()?.stats_json().to_string())
    }
    /// The keys of a pending batch of probes (`StoreRun::probes`): `poll()` gave an empty
    /// list, and the host answers each key, in order, with `found(size)` (None: it does not
    /// exist) before polling again.
    fn probes(&mut self) -> PyResult<Vec<String>> {
        Ok(self.get()?.probes())
    }
    /// The answer to the next probe of the batch: the key's size, or None when it does not exist.
    #[pyo3(signature = (size))]
    fn found(&mut self, size: Option<u64>) -> PyResult<()> {
        self.get()?.found(size).map_err(refused)
    }
    /// The answer to the next probe of the batch, found at another key by listing
    /// (`StoreRun::found_as`): its size and that key.
    fn found_as(&mut self, size: u64, key: &str) -> PyResult<()> {
        self.get()?.found_as(size, key).map_err(refused)
    }
    /// Asks for the stored arrays described in full, before the first poll
    /// (`StoreRun::describe`): the parser may read what only that description needs.
    fn describe(&mut self) -> PyResult<()> {
        self.get()?.describe().map_err(refused)
    }
    /// The caller named the run's profile, before the first poll (`StoreRun::named`): a
    /// container's run reads the store as the container's alone.
    fn named(&mut self) -> PyResult<()> {
        self.get()?.named().map_err(refused)
    }
    /// The caller named the refinement `profile` of the run's format, before the first poll
    /// (`StoreRun::refinement`): the run reads the store as that refinement's, and rejects one its
    /// test does not claim. (A run of a chosen refinement is made with `StoreRun.chosen`.)
    fn refinement(&mut self, profile: &str) -> PyResult<()> {
        self.get()?.refinement(profile).map_err(refused)
    }
    /// The keys the listing ignores, before the first poll (`StoreRun::ignore`): `keys`, the
    /// relative keys the store reader ignored and recorded (`Store.ignored`), which the
    /// projection records as its convention says, and `folders`, its empty `d/` keys
    /// (`Store.folders`), which a SAFE directory's parser reads as directories.
    #[pyo3(signature = (keys, folders=Vec::new()))]
    fn ignore(&mut self, keys: Vec<String>, folders: Vec<String>) -> PyResult<()> {
        self.get()?.ignore(keys, folders).map_err(refused)
    }
    /// The scope of the input, before the first poll (`StoreRun::scope`): the keys besides the
    /// listing's the host may be asked to probe, each a key or a directory's key followed by `/`.
    fn scope(&mut self, within: Vec<String>) -> PyResult<()> {
        self.get()?.scope(within).map_err(refused)
    }
    /// The profile the run's store is decided to be so far (`StoreRun::profile`).
    fn profile(&mut self) -> PyResult<String> {
        Ok(self.get()?.profile().to_string())
    }
    /// Finishes and projects: the output, sealed for a host that records the ranges' checksums
    /// when `checksums`, and the IR; Rejected or Failed (`refused`).
    #[pyo3(signature = (url, checksums=false))]
    fn output<'py>(&mut self, py: Python<'py>, url: &str, checksums: bool) -> PyResult<(Bound<'py, PyAny>, PyIr)> {
        let r = self.r.take().ok_or_else(|| PyValueError::new_err("finished"))?;
        let format = r.format;
        let (o, ir) = py
            .detach(|| -> refkv_core::error::Res<_> {
                let p = r.finish()?;
                Ok((refkv_core::run::store::store_output(format, &p.ir, &*p.description, p.profile, p.stats, &p.read, url, checksums)?, p.ir))
            })
            .map_err(refused)?;
        Ok((out_py(py, &o)?, PyIr::new(ir)))
    }
    fn finish(&mut self, py: Python<'_>) -> PyResult<(PyIr, String, String)> {
        let r = self.r.take().ok_or_else(|| PyValueError::new_err("finished"))?;
        let p = py.detach(|| r.finish()).map_err(refused)?;
        let description = p.description.to_text().map_err(refused)?;
        Ok((PyIr::new(p.ir), description, p.stats.to_string()))
    }
    /// Finishes without an output: the IR, which the run keeps with its description and counts, so
    /// that `project(...)` gives the built-in output of it, as often as the host likes.
    fn parse(&mut self, py: Python<'_>) -> PyResult<PyIr> {
        let r = self.r.take().ok_or_else(|| PyValueError::new_err("finished"))?;
        let format = r.format;
        let p = py.detach(|| r.finish()).map_err(refused)?;
        let ir = Arc::new(p.ir);
        self.parsed = Some(StoreParsed { format, ir: Arc::clone(&ir), description: p.description, profile: p.profile,
                                         stats: p.stats, read: Arc::new(p.read) });
        Ok(PyIr::of(ir))
    }
    /// The input as its format's own class gives it (`formats`), of a run `parse` finished: its
    /// IR and description shared with the run, with the bytes the run read for its projection;
    /// None for a format that has none.
    fn view(&mut self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let p = self.parsed.as_ref().ok_or_else(|| PyValueError::new_err("not parsed"))?;
        let v = formats::View { ir: Arc::clone(&p.ir), description: Arc::clone(&p.description), origin: Origin::Store(p.format), held: Some(Arc::clone(&p.read)),
                                chunking: p.read.chunking };
        formats::view(py, p.format.name(), &v)
    }
    /// The profile's description of the input (JSON), of a run `parse` finished.
    fn description(&mut self) -> PyResult<String> {
        let p = self.parsed.as_ref().ok_or_else(|| PyValueError::new_err("not parsed"))?;
        p.description.to_text().map_err(refused)
    }
    /// What makes the references to the store's objects of a run `parse` finished
    /// (`SourceEntries`): its IR and description, shared with the run.
    fn source(&mut self) -> PyResult<PySourceEntries> {
        let p = self.parsed.as_ref().ok_or_else(|| PyValueError::new_err("not parsed"))?;
        let unlisted = p.description.unlisted();
        Ok(PySourceEntries { profile: p.profile.to_string(), ir: Arc::clone(&p.ir), unlisted })
    }
    /// `output`, of a run `parse` finished: the output alone, in `out_py`'s form.
    #[pyo3(signature = (url, checksums=false))]
    fn project<'py>(&mut self, py: Python<'py>, url: &str, checksums: bool) -> PyResult<Bound<'py, PyAny>> {
        let p = self.parsed.as_ref().ok_or_else(|| PyValueError::new_err("not parsed"))?;
        let o = py
            .detach(|| refkv_core::run::store::store_output(p.format, &p.ir, &*p.description, p.profile, p.stats.clone(), &p.read, url, checksums))
            .map_err(refused)?;
        out_py(py, &o)
    }
}

/// An `Out` as Python objects: (url, entries [(key, bytes)], refs [(key, parts)],
/// data sources [bytes], lazy prefixes [str], summary JSON); a part is (offset,
/// length) of source 0, (source, offset, length), bytes, or ("object", key, offset, length) of a
/// store's object.
///
/// Failed where the output has a clash (`Out::clash`), a projection's mistake: every output
/// given to Python is checked for one here.
pub(crate) fn out_py<'py>(py: Python<'py>, o: &refkv_core::out::Out) -> PyResult<Bound<'py, PyAny>> {
    use refkv_core::out::Part;
    let o = o.checked().map_err(refused)?;
    let entries = PyList::empty(py);
    for (k, v) in &o.entries {
        entries.append((k.as_str(), PyBytes::new(py, v)))?;
    }
    let refs = PyList::empty(py);
    for (k, parts) in &o.refs {
        let ps = PyList::empty(py);
        for p in parts {
            match p {
                Part::Src(a, n) => ps.append((*a, *n))?,
                Part::Data(s, a, n) => ps.append((*s, *a, *n))?,
                Part::Lit(b) => ps.append(PyBytes::new(py, b))?,
                Part::Obj(k, a, n) => ps.append(("object", k.as_str(), *a, *n))?,
            }
        }
        refs.append((k.as_str(), ps))?;
    }
    let data: Vec<Bound<'py, PyBytes>> = o.data.iter().map(|d| PyBytes::new(py, d)).collect();
    let t = (o.url.as_str(), entries, refs, data, o.lazy.clone(), refkv_core::infra::json::to_text(&o.summary));
    Ok(t.into_pyobject(py)?.into_any())
}

/// A part of a value for `seal`: bytes (literal), (0, url, offset, length), (1, data, offset,
/// length) or (2, length) of zero bytes.
fn piece(p: &Bound<'_, PyAny>) -> PyResult<refkv_core::run::seal::Piece> {
    use refkv_core::run::seal::Piece;
    if let Ok(b) = p.cast::<PyBytes>() {
        return Ok(Piece::Lit(b.as_bytes().to_vec()));
    }
    let t: Vec<u64> = p.extract()?;
    match t.as_slice() {
        [0, i, o, n] => Ok(Piece::Url(*i as usize, *o, *n)),
        [1, i, o, n] => Ok(Piece::Data(*i as usize, *o, *n)),
        [2, n] => Ok(Piece::Zeros(*n)),
        _ => Err(PyValueError::new_err(format!("internal: a part {t:?} is no piece"))),
    }
}

/// The core's `seal` (`refkv_core::run::seal::seal`) of the output whose bytes entries' keys are
/// `documents` and whose values are `values`, each (key, parts (`piece`)): `urls` are
/// (url, size, etag), `data` byte strings, `first` the url that is source 0. Returns (the table,
/// each source ("url", index), ("data", index) or ("zeros", length); the values in key order,
/// each (key, ranges), a range (source, offset, length) or bytes). Raises SealRefused with
/// (code, key, message).
#[pyfunction]
#[pyo3(signature = (urls, data, first, documents, values, max_sources, checksums))]
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn seal<'py>(py: Python<'py>, urls: Vec<(String, Option<u64>, Option<String>)>, data: Vec<Vec<u8>>, first: Option<usize>,
             documents: Vec<String>, values: Vec<(String, Bound<'py, PyList>)>, max_sources: usize, checksums: bool) -> PyResult<(Bound<'py, PyList>, Bound<'py, PyList>)> {
    use refkv_core::run::seal::{Limits, Range, Source, Url, Value};
    let urls: Vec<Url> = urls.into_iter().map(|(url, size, etag)| Url { url, size, etag }).collect();
    let mut vs = Vec::with_capacity(values.len());
    for (key, parts) in values {
        let pieces = parts.iter().map(|p| piece(&p)).collect::<PyResult<Vec<_>>>()?;
        vs.push(Value { key, pieces });
    }
    let limits = Limits { max_sources, checksums };
    let sealed = py.detach(|| refkv_core::run::seal::seal(&urls, &data, first, &documents, vs, &limits))
        .map_err(|e| SealRefused::new_err((e.code.name(), e.key, e.message)))?;
    let table = PyList::empty(py);
    for s in &sealed.sources {
        match s {
            Source::Url(i) => table.append(("url", *i))?,
            Source::Data(i) => table.append(("data", *i))?,
            Source::Zeros(n) => table.append(("zeros", *n))?,
        }
    }
    let out = PyList::empty(py);
    for (k, ranges) in &sealed.values {
        let rs = PyList::empty(py);
        for r in ranges {
            match r {
                Range::Src(s, o, n) => rs.append((*s, *o, *n))?,
                Range::Lit(b) => rs.append(PyBytes::new(py, b))?,
            }
        }
        out.append((k.as_str(), rs))?;
    }
    Ok((table, out))
}

/// The key under `refkv_source/objects/` of a store's object `key`, its last segment escaped
/// (spec/conventions.md §8
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#8-the-sources-bytes>).
#[pyfunction]
fn object_key(key: &str) -> String {
    refkv_core::project::store::object_key(key)
}

/// CRC-32C (Castagnoli, RFC 3720 §B.4) of `data`: a range's checksum (spec §4.2
/// <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#42-range>); given `crc`, the CRC-32C
/// of the bytes it is the CRC-32C of followed by `data`, so that a long range is checked in pieces.
#[pyfunction]
#[pyo3(name = "crc32c", signature = (data, crc=0))]
fn range_crc32c(py: Python<'_>, data: &[u8], crc: u32) -> u32 {
    py.detach(|| crc32c::crc32c_append(crc, data))
}

/// The format a file's first bytes (up to 65,600 of them) give (`Format::sniff`), if any: its
/// profile's name.
#[pyfunction]
fn sniff(head: &[u8]) -> Option<&'static str> {
    refkv_core::run::Format::sniff(head).map(|f| f.name())
}

/// The choice of a file's profile, apart from parsing it (`refkv_core::run::choose::Chooser`;
/// spec/zarrify.md §1.2 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>):
/// from the file's first bytes the host holds already (`held`, maybe none) and what the chooser
/// asks for: the rest of its first 552 bytes, of its first 65,600 when no detector claims the
/// file, and what the profiles' detectors read. The host loops `step()`, (ranges, None) the
/// (offset, length) ranges to read and `feed`, (None, name) the chosen profile, and (None, None)
/// when no profile's detector claims the file. Its reads are within the caller's `limits`, and the
/// chosen profile's run takes it (`Run.chosen`), counting them as its own.
#[pyclass(name = "Chooser", module = "refkv._core")]
pub struct PyChooser(Option<refkv_core::run::choose::Chooser>);

impl PyChooser {
    fn get(&mut self) -> PyResult<&mut refkv_core::run::choose::Chooser> {
        self.0.as_mut().ok_or_else(|| PyValueError::new_err("the chooser was taken"))
    }
}

#[pymethods]
impl PyChooser {
    #[new]
    #[pyo3(signature = (held, size, limits=None))]
    fn new(held: Vec<u8>, size: u64, limits: Option<HashMap<String, i128>>) -> PyResult<Self> {
        Ok(PyChooser(Some(refkv_core::run::choose::Chooser::limited(held, size, &limits_of(limits)?))))
    }
    fn step(&mut self) -> PyResult<(Option<Vec<(u64, u64)>>, Option<&'static str>)> {
        use refkv_core::run::choose::Choice;
        Ok(match self.get()?.step().map_err(refused)? {
            Choice::Read(r) => (Some(r), None),
            Choice::Chosen(f) => (None, Some(f.name())),
            Choice::None => (None, None),
        })
    }
    /// The bytes of a range the last `step` asked for (which counted it toward the caller's limits),
    /// read by a request of `seconds`: `Failed` for bytes of no range asked, or not its length.
    fn feed(&mut self, offset: u64, data: Vec<u8>, seconds: f64) -> PyResult<()> {
        self.get()?.feed(offset, data, seconds).map_err(refused)
    }
    /// The profile chosen, once it is (None before).
    fn chosen(&mut self) -> PyResult<Option<&'static str>> {
        Ok(self.get()?.chosen().map(|f| f.name()))
    }
    /// The limits the caller set, by name, which the chosen profile's run reads within.
    fn limits(&mut self) -> PyResult<HashMap<&'static str, u64>> {
        Ok(self.get()?.limits().iter().collect())
    }
}

/// The choice of a store's profile, apart from parsing it (`refkv_core::run::choose::StoreChooser`;
/// spec/zarrify.md §1.4 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>):
/// from its listing (relative keys, sizes) and the documents its detectors read. The host loops
/// `step()`, (keys, None) the documents to read whole and `feed`, (None, name) the chosen profile,
/// and (None, None) when no store format's keys choose the store. The chosen profile's run takes
/// it (`StoreRun.chosen`), counting its reads as its own.
#[pyclass(name = "StoreChooser", module = "refkv._core")]
pub struct PyStoreChooser(Option<refkv_core::run::choose::StoreChooser>);

#[pymethods]
impl PyStoreChooser {
    #[new]
    #[pyo3(signature = (keys, limits=None))]
    fn new(keys: Vec<(String, u64)>, limits: Option<HashMap<String, i128>>) -> PyResult<Self> {
        Ok(PyStoreChooser(Some(refkv_core::run::choose::StoreChooser::new(keys, &limits_of(limits)?))))
    }
    /// The store format the store's root keys choose, which a refusal of the choice names; None
    /// when no store format's keys choose it.
    fn format(&self) -> PyResult<Option<&'static str>> {
        let c = self.0.as_ref().ok_or_else(|| PyValueError::new_err("the chooser was taken"))?;
        Ok(c.format())
    }
    fn step(&mut self) -> PyResult<(Option<Vec<String>>, Option<&'static str>)> {
        use refkv_core::run::choose::StoreChoice;
        let c = self.0.as_mut().ok_or_else(|| PyValueError::new_err("the chooser was taken"))?;
        Ok(match c.step().map_err(refused)? {
            StoreChoice::Read(keys) => (Some(keys), None),
            StoreChoice::Chosen(p) => (None, Some(p)),
            StoreChoice::None => (None, None),
        })
    }
    fn feed(&mut self, key: &str, data: Vec<u8>) -> PyResult<()> {
        let c = self.0.as_mut().ok_or_else(|| PyValueError::new_err("the chooser was taken"))?;
        c.feed(key, data).map_err(refused)
    }
    /// The profile chosen, once it is (None before).
    fn chosen(&self) -> PyResult<Option<&'static str>> {
        let c = self.0.as_ref().ok_or_else(|| PyValueError::new_err("the chooser was taken"))?;
        Ok(c.chosen())
    }
    /// The limits the caller set, by name, which the chosen profile's run reads within.
    fn limits(&self) -> PyResult<HashMap<&'static str, u64>> {
        let c = self.0.as_ref().ok_or_else(|| PyValueError::new_err("the chooser was taken"))?;
        Ok(c.limits().iter().collect())
    }
}

/// The profile registry (formats/<name>/profile.json, as the core holds it): its entries, by
/// name, as a JSON array.
#[pyfunction]
fn registry() -> String {
    serde_json::Value::Array(refkv_core::out::registry().to_vec()).to_string()
}

/// The planner's merge of ranges (offset, length) into requests (start, end), for a
/// gap threshold, an amplification cap and a concurrency (the policy's core, for tests).
#[pyfunction]
fn plan_spans(ranges: Vec<(u64, u64)>, threshold: u64, cap: f64, concurrency: usize) -> Vec<(u64, u64)> {
    refkv_core::run::plan::plan_spans(&ranges, threshold, cap, concurrency)
}

/// The `refkv.fits_tiles` codec (formats/fits/spec.md §3.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#33-tile-compressed-images>): a
/// chunk's pixels, as little-endian bytes of the array's data type in C order over
/// `chunk_shape`, from the chunk's bytes and the codec's configuration (JSON).
#[pyfunction]
fn fits_tiles_decode<'py>(py: Python<'py>, chunk: &[u8], config: &str, chunk_shape: Vec<u64>) -> PyResult<Bound<'py, PyBytes>> {
    let cfg: serde_json::Value = serde_json::from_str(config).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let cfg = refkv_core::project::fits::codec::Config::from_json(&cfg).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let out = py.detach(|| refkv_core::project::fits::codec::decode(chunk, &cfg, &chunk_shape)).map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok(PyBytes::new(py, &out))
}

/// The `refkv.h5_bitshuffle` codec (formats/hdf5/spec.md §3.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#34-the-codec-refkvh5_bitshuffle>): a chunk's bytes
/// from HDF5's bitshuffle filter, its elements of `elementsize` bytes, in blocks of `block_size`
/// elements, LZ4-compressed when `lz4`.
#[pyfunction]
fn h5_bitshuffle_decode<'py>(py: Python<'py>, chunk: &[u8], elementsize: usize, block_size: usize, lz4: bool) -> PyResult<Bound<'py, PyBytes>> {
    let out = py.detach(|| refkv_core::formats::hdf5::codec::decode(chunk, elementsize, block_size, lz4)).map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok(PyBytes::new(py, &out))
}

/// The `refkv.grib` codec (formats/grib/spec.md §3.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#34-the-codec-refkvgrib>): the values
/// of a field of the GRIB message `chunk`, as little-endian float64 in C order over
/// `chunk_shape`, NaN where missing, from the codec's configuration (JSON).
#[pyfunction]
fn grib_decode<'py>(py: Python<'py>, chunk: &[u8], config: &str, chunk_shape: Vec<u64>) -> PyResult<Bound<'py, PyBytes>> {
    let cfg: serde_json::Value = serde_json::from_str(config).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let cfg = refkv_core::formats::grib::codec::Config::from_json(&cfg).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let out = py.detach(|| refkv_core::formats::grib::codec::decode(chunk, &cfg, &chunk_shape)).map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok(PyBytes::new(py, &bytes_of(&out, f64::to_le_bytes)))
}

/// A coding routine of `refkv.routines` (`refkv.routines.coding`, and each format's own) (spec/layout.md
/// <https://github.com/d-v-b/refkv/blob/main/spec/layout.md>), or a host rule
/// (rust/refkv-core/src/host): the routine `name` of the parameters `params` (JSON), its result as
/// JSON. Raises NoCodec for parameters the format's section rejects, Rejected for an input a host
/// rule rejects, ValueError for parameters that are not the routine's.
#[pyfunction]
fn coding(py: Python<'_>, name: &str, params: &str) -> PyResult<String> {
    // without the GIL: a host rule may take a whole listing
    let r = py.detach(|| serde_json::from_str::<serde_json::Value>(params).map(|p| refkv_core::host::routine(name, &p).map(|v| v.to_string())));
    match r.map_err(|e| PyValueError::new_err(e.to_string()))? {
        Ok(v) => Ok(v),
        Err(refkv_core::project::routines::Refused::NoCodec(m)) => Err(NoCodec::new_err(m)),
        Err(refkv_core::project::routines::Refused::Bad(m)) => Err(PyValueError::new_err(m)),
        Err(refkv_core::project::routines::Refused::Rejected(m)) => Err(Rejected::new_err(m)),
    }
}

/// A chunk of `grid_chunks`: its coordinates, its range of the source (offset, length), the zero
/// bytes that pad it, and whether the range is to be copied (its padded reference would not fit).
type GridChunk = (Vec<u64>, u64, u64, u64, bool);

/// The C-order array of `shape`, of `item`-byte elements contiguous at `offset`, cut as
/// conventions §7
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#7-source-values-as-arrays> cuts
/// contiguous values into chunks of at most `limit` bytes (`out::grid_chunks`), an edge chunk
/// copied past `copy_threshold` (a run's `Chunking.copy_threshold`, as its projection copies): its
/// chunk shape and its chunks, or None when an element is larger than `limit` or the sizes
/// overflow.
#[pyfunction]
fn grid_chunks(py: Python<'_>, offset: u64, shape: Vec<u64>, item: u64, limit: u64, copy_threshold: usize) -> Option<(Vec<u64>, Vec<GridChunk>)> {
    use refkv_core::out::{Chunk, Part};
    py.detach(|| {
        let (grid, chunks) = refkv_core::out::grid_chunks(offset, &shape, item, limit, copy_threshold)?;
        let chunks = chunks.into_iter().map(|(coords, chunk)| match chunk {
            Chunk::Copy(o, n, pad) => Some((coords, o, n, pad, true)),
            Chunk::Ranges(parts) => match parts.as_slice() {
                [Part::Src(o, n)] => Some((coords, *o, *n, 0, false)),
                [Part::Src(o, n), Part::Lit(z)] => Some((coords, *o, *n, z.len() as u64, false)),
                _ => None,
            },
            Chunk::Bytes(_) => None,
        }).collect::<Option<Vec<GridChunk>>>()?;
        Some((grid, chunks))
    })
}

/// A part of a chunk of `Fits.arrays`: `("src", offset, length)` of the file, `("lit", bytes)`,
/// `("zeros", length)` of an edge chunk's padding, or `("copy", offset, length)` of the file, to
/// be copied.
pub(crate) fn piece_py<'py>(py: Python<'py>, piece: &refkv_core::project::fits::Piece) -> PyResult<Bound<'py, PyAny>> {
    use refkv_core::project::fits::Piece;
    Ok(match piece {
        Piece::Src(o, n) => ("src", *o, *n).into_pyobject(py)?.into_any(),
        Piece::Lit(b) => ("lit", PyBytes::new(py, b)).into_pyobject(py)?.into_any(),
        Piece::Zeros(n) => ("zeros", *n).into_pyobject(py)?.into_any(),
        Piece::Copy(o, n) => ("copy", *o, *n).into_pyobject(py)?.into_any(),
    })
}

/// Checks that each of `names` is a limit a caller may set (`LIMITS`): ValueError for the first that
/// is not, with the core's message (`refkv_core::limits::check`), which names refkv's own limits,
/// the rule a profile's follow, and the limits closest to it.
#[pyfunction]
fn check_limits(names: Vec<String>) -> PyResult<()> {
    names.iter().try_for_each(|n| refkv_core::limits::check(n)).map_err(PyValueError::new_err)
}

/// What frames a raw deflate stream as a gzip member, as the built-in projections write one: the
/// 10-byte header (`out::GZIP_HEADER`), and the trailer, the stream's CRC-32 and the size of what
/// it inflates to, modulo 2^32.
#[pyfunction]
fn gzip_frame<'py>(py: Python<'py>, crc32: u32, size: u64) -> (Bound<'py, PyBytes>, Bound<'py, PyBytes>) {
    let mut trailer = crc32.to_le_bytes().to_vec();
    trailer.extend_from_slice(&(size as u32).to_le_bytes());
    (PyBytes::new(py, &refkv_core::out::GZIP_HEADER), PyBytes::new(py, &trailer))
}

/// The JSON document `data` as the core reads a store's metadata document (`infra::json::parse`,
/// spec/zarrify.md §1.6 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#16-json-documents>),
/// as the values Python's `json.loads` gives with the host's readings of numbers
/// (python/src/refkv/host/documents.py): None, bool, an integer literal as an exact int, any other
/// number as float, str (an unpaired surrogate escape kept), list, and dict (a repeated member the
/// last one written, in the place of the first). Its bytes and depth are bounded by no limit here:
/// the host checks the caller's limits first. Rejected as the core rejects it.
#[pyfunction]
fn parse_json<'py>(py: Python<'py>, data: &[u8]) -> PyResult<Bound<'py, PyAny>> {
    let unbounded = refkv_core::limits::Limits::new([("json_bytes", u64::MAX), ("json_depth", u64::MAX)]).map_err(PyValueError::new_err)?;
    let within = refkv_core::infra::json::Within::of(&unbounded);
    let doc = py.detach(|| refkv_core::infra::json::parse(data, &within)).map_err(refused)?;
    let loads = PyModule::import(py, "json")?.getattr("loads")?;
    let int = py.get_type::<pyo3::types::PyInt>().into_any();
    // the arrays and objects being filled, outermost first: a list on the heap, not a call per
    // level, as the document is as deep as the caller's limit
    let mut open: Vec<Level<'_, 'py>> = Vec::new();
    let mut value = match json_value(py, &doc.value, &loads, &int)? {
        Ok(v) => return Ok(v),
        Err(level) => {
            open.push(level);
            None
        }
    };
    loop {
        let Some(top) = open.last_mut() else { unreachable!("the outermost array or object returns") };
        if let Some(v) = value.take() {
            match top {
                Level::Arr(list, _) => list.append(v)?,
                Level::Obj(dict, _, key) => dict.set_item(key.take().expect("a member's name"), v)?,
            }
        }
        let item = match top {
            Level::Arr(_, items) => items.next(),
            Level::Obj(_, members, key) => match members.next() {
                Some((k, v)) => {
                    *key = Some(json_text(py, k, &loads)?);
                    Some(v)
                }
                None => None,
            },
        };
        match item {
            Some(v) => match json_value(py, v, &loads, &int)? {
                Ok(v) => value = Some(v),
                Err(level) => open.push(level),
            },
            None => {
                let done = match open.pop().expect("an open array or object") {
                    Level::Arr(list, _) => list.into_any(),
                    Level::Obj(dict, _, _) => dict.into_any(),
                };
                if open.is_empty() {
                    return Ok(done);
                }
                value = Some(done);
            }
        }
    }
}

/// An array or object of a document `parse_json` converts: the Python list or dict, the values
/// still to convert, and the name of the member whose value is being converted.
enum Level<'a, 'py> {
    Arr(Bound<'py, PyList>, std::slice::Iter<'a, refkv_core::infra::json::Jv>),
    Obj(Bound<'py, PyDict>, std::slice::Iter<'a, (refkv_core::infra::json::Js, refkv_core::infra::json::Jv)>, Option<Bound<'py, PyAny>>),
}

/// A JSON value of `parse_json` as Python's: Ok a scalar's, Err an array's or object's level, to fill.
fn json_value<'a, 'py>(py: Python<'py>, v: &'a refkv_core::infra::json::Jv, loads: &Bound<'py, PyAny>, int: &Bound<'py, PyAny>) -> PyResult<Result<Bound<'py, PyAny>, Level<'a, 'py>>> {
    use refkv_core::infra::json::Jv;
    Ok(Ok(match v {
        Jv::Null => py.None().into_bound(py),
        Jv::Bool(b) => pyo3::types::PyBool::new(py, *b).to_owned().into_any(),
        Jv::Int(d) => match d.parse::<i64>() {
            Ok(i) => i.into_pyobject(py)?.into_any(),
            Err(_) => int.call1((d.as_str(),))?,
        },
        Jv::Float(x) => pyo3::types::PyFloat::new(py, *x).into_any(),
        Jv::Str(s) => json_text(py, s, loads)?,
        Jv::Arr(a) => return Ok(Err(Level::Arr(PyList::empty(py), a.iter()))),
        Jv::Obj(m) => return Ok(Err(Level::Obj(PyDict::new(py), m.iter(), None))),
    }))
}

/// A JSON string of `parse_json` as Python's str: one with an unpaired surrogate escape from its
/// literal, through `json.loads`, which keeps the surrogate.
fn json_text<'py>(py: Python<'py>, s: &refkv_core::infra::json::Js, loads: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    match s.as_str() {
        Some(t) => Ok(pyo3::types::PyString::new(py, t).into_any()),
        None => loads.call1((s.raw.as_str(),)),
    }
}

// Safe without the GIL (`gil_used = false`), so a free-threaded Python keeps it disabled on
// import: the core holds no process-wide setting (a run's `Chunking` is its own). A run (`Run`, `StoreRun`, ...) takes `&mut self` and is driven by one
// thread at a time: a second thread's call while one is under way raises RuntimeError
// ("Already borrowed"), on any build, since a call detaches while the core works.
#[pymodule(gil_used = false)]
#[pyo3(name = "_core")]
fn _core(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyIr>()?;
    m.add_class::<PyChunkMap>()?;
    m.add_class::<PyRun>()?;
    m.add_class::<PyStoreRun>()?;
    m.add_class::<PyChooser>()?;
    m.add_class::<PyStoreChooser>()?;
    m.add_function(wrap_pyfunction!(plan_spans, m)?)?;
    m.add_function(wrap_pyfunction!(range_crc32c, m)?)?;
    m.add_function(wrap_pyfunction!(object_key, m)?)?;
    m.add_function(wrap_pyfunction!(seal, m)?)?;
    m.add_function(wrap_pyfunction!(sniff, m)?)?;
    m.add_function(wrap_pyfunction!(registry, m)?)?;
    m.add_function(wrap_pyfunction!(fits_tiles_decode, m)?)?;
    m.add_function(wrap_pyfunction!(h5_bitshuffle_decode, m)?)?;
    m.add_function(wrap_pyfunction!(grib_decode, m)?)?;
    m.add_function(wrap_pyfunction!(coding, m)?)?;
    m.add_class::<PyChunking>()?;
    m.add_class::<PySourceEntries>()?;
    formats::register(m)?;
    m.add_function(wrap_pyfunction!(grid_chunks, m)?)?;
    m.add_function(wrap_pyfunction!(gzip_frame, m)?)?;
    m.add_function(wrap_pyfunction!(check_limits, m)?)?;
    m.add_function(wrap_pyfunction!(parse_json, m)?)?;
    m.add_function(wrap_pyfunction!(czi_xml_values, m)?)?;
    m.add_function(wrap_pyfunction!(czi_bands, m)?)?;
    m.add("Rejected", m.py().get_type::<Rejected>())?;
    m.add("BudgetExceeded", m.py().get_type::<BudgetExceeded>())?;
    m.add("LIMITS", refkv_core::limits::names())?;
    m.add("Failed", m.py().get_type::<Failed>())?;
    m.add("SealRefused", m.py().get_type::<SealRefused>())?;
    m.add("Violation", m.py().get_type::<Violation>())?;
    m.add("NoCodec", m.py().get_type::<NoCodec>())?;
    phkv::register(m)?;
    vzip::register(m)?;
    Ok(())
}
