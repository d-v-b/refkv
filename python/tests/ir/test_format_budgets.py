"""A format's budget that an input passes is an error naming the limit, `BudgetExceeded`, which the
caller handles by raising that limit (spec/zarrify.md §1.10
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>): a limit a valid input can
pass has a name, `<profile>.<name>`, beside the IR's own (`records`, `elements`, `descriptions`,
`rows`). A limit the format's own specification sets (FITS's 999 axes, NDPI's 65535-pixel sides)
is no budget: an input past it is invalid, a plain rejection.

The rejection tables (formats/<dir>/conformance/rejects.json) say which inputs pass a budget: a
message starting `budget: ` names its limit, and each input that passes a resource limit is one."""

import json
import re
from collections.abc import Callable
from pathlib import Path

import paths
import pytest
from outputs import zarrified

from refkv import _core
from refkv.build import read
from refkv.errors import BudgetExceeded
from refkv.layouts import Layout
from refkv.zarrify import zarrify



def states(limit: BudgetExceeded, value: int) -> bool:
    """Whether the budget error's message states `value`, the limit in force, before its
    `(limit "<name>")`: a caller who set the limit reads the value it set, not the default."""
    body = str(limit).split(' (limit "')[0]
    return re.search(rf"(?<![\d.]){value}(?![\d.])", body) is not None


# the IR's own limits, which python/tests/ir/test_budget_errors.py covers
IR = {"records", "elements", "descriptions", "rows"}

TABLES = paths.each("rejects")
REJECTS = {case["test"]: (paths.of(d).fixtures, case) for d, t in TABLES.items()
           for case in json.loads(t.read_text())["cases"]}

# rejected inputs that pass a limit a valid input can pass too (a resource's, not the format's):
# each is a budget's refusal, naming its limit
RESOURCE = [
    "hdf5_reject_too_deep",
    "edge_reject_lif_xlef_depth",
    "nd2_reject_inflate_limit",
    "nd2_reject_profile_records",
    "nd2_reject_too_many_components",
    "nd2_reject_position_channels",
    "nd2_reject_positions",
    "nd2_reject_nesting_101",
    "reject_container_count",
    "reject_container_depth",
    "reject_ifd_count",
    "reject_channels",
    "reject_tile_level",
    "safe_reject_zip_deflated_too_large",
    "safe_reject_zip_inflated_total",
    "tiff_edge_reject_plane_limit",
    "edge_reject_lif_planes",
    "n5_reject_json_too_deep",
    "safe_reject_xml_too_deep",
    "dicom_reject_depth",
]

# each format's budget: an input of the format (a fixture key, `paths.fixture`) and a value of the
# limit it passes
CASES: dict[str, tuple[str, int]] = {
    "bytes_read": ("npy/npy_c_float64.npy", 10),
    # a file whose detector reads past its first bytes (an OME-TIFF's IFDs)
    "choose_rounds": ("tiff/ome_set_c.ome.tif", 0),
    "czi.max_attachments": ("czi/czi_parts_primary.czi", 0),
    "czi.max_entries": ("czi/czi_gray8_single.czi", 0),
    "czi.max_images": ("czi/czi_gray8_single.czi", 0),
    "czi.max_levels": ("czi/czi_gray8_single.czi", 0),
    "dicom.max_depth": ("dicom/dicom_explicit_sequences_mono8.dcm", 1),
    "envi.max_header": ("envi/envi_bsq_uint8.hdr", 1),
    "files": ("nifti/nifti_pair_n1_le_int16.hdr", 0),
    "fits.max_hdus": ("fits/fits_comp_gzip1.fits", 1),
    "fits.max_header": ("fits/fits_primary_uint8.fits", 80),
    "fits.max_stream": ("fits/fits_gzip_image.fits.gz", 1),
    "fits.max_table": ("fits/fits_comp_gzip1.fits", 0),
    "grib.max_padding": ("grib/grib_padding.grib2", 99),
    "grib.max_section": ("grib/grib_simple.grib2", 1),
    "h5j.max_channels": ("h5j/h5j_8bit.h5j", 0),
    "hdf4.attribute_bytes": ("hdf4/hdf4_methods.hdf", 1),
    "hdf4.chunk_table_bytes": ("hdf4/hdf4_small.hdf", 1),
    "hdf4.header_bytes": ("hdf4/hdf4_methods.hdf", 1),
    "hdf4.max_blocks": ("hdf4/hdf4_methods.hdf", 0),
    "hdf4.max_chunks": ("hdf4/hdf4_small.hdf", 0),
    "hdf4.max_descriptors": ("hdf4/hdf4_methods.hdf", 1),
    "hdf4.max_linked_blocks": ("hdf4/hdf4_tables.hdf", 0),
    "hdf4.max_rounds": ("hdf4/hdf4_methods.hdf", 0),
    # the HDF5 reader's, which an Imaris file's version 2 B-trees pass too
    "hdf5.max_btree2_depth": ("ims/ims_latest_dense_links.ims", 0),
    "hdf5.max_datatype_depth": ("hdf5/hdf5_compounds.h5", 0),
    "hdf5.max_header_blocks": ("hdf5/hdf5_latest.h5", 1),
    "hdf5.max_objects": ("hdf5/hdf5_fill_out_of_range.h5", 1),
    "hdf5.max_rounds": ("hdf5/hdf5_fill_out_of_range.h5", 1),
    "hdf5.max_skipped_bytes": ("hdf5/hdf5_masks.h5", 15),
    "hdf5.max_storage_bytes": ("hdf5/hdf5_strings.h5", 1),
    "hdf5.max_strings": ("hdf5/hdf5_strings.h5", 1),
    "hdf5.walk_depth": ("hdf5/hdf5_links_latest.h5", 1),
    "ims.max_channels": ("ims/ims_latest_extensible.ims", 0),
    "ims.max_color_tables": ("ims/ims_latest_table_color.ims", 1),
    "ims.max_datasets": ("ims/ims_latest_extensible.ims", 0),
    "ims.max_levels": ("ims/ims_latest_extensible.ims", 0),
    "ims.max_objects": ("ims/ims_latest_extensible.ims", 0),
    "ims.max_rounds": ("ims/ims_latest_long_names.ims", 1),
    "ims.walk_depth": ("ims/ims_2d_deep_chunks.ims", 1),
    "json_bytes": ("zarr3/zarr3_hierarchy", 10),
    "json_depth": ("zarr3/zarr3_hierarchy", 1),
    "lif.max_channels": ("lif/lif_2d_uint8.lif", 0),
    "lif.max_depth": ("lif/lif_xlef_tree.xlef", 1),
    "lif.max_dimensions": ("lif/lif_2d_uint8.lif", 1),
    "lif.max_document": ("lif/lif_xlef_tree.xlef", 1),
    "lif.max_documents": ("lif/lif_xlef_tree.xlef", 1),
    "lif.max_series": ("lif/lif_2d_uint8.lif", 0),
    "lif.max_xml": ("lif/lif_2d_uint8.lif", 8),
    "mp4.jpeg_head": ("mp4/mov_mjpeg_late_header.mov", 4096),
    "mp4.max_group": ("mp4/mov_h264_aac.mov", 1),
    "mp4.max_moov": ("mp4/mp4_hevc_gray12.mp4", 1024),
    "mp4.max_samples": ("mp4/mp4_hevc_gray12.mp4", 1),
    "nd2.components": ("nd2/nd2_float_uncalibrated.nd2", 0),
    "nd2.inflate": ("nd2/nd2_compressed_positions.nd2", 64),
    "nd2.lv_depth": ("nd2/nd2_float_uncalibrated.nd2", 0),
    "nd2.position_channels": ("nd2/nd2_float_uncalibrated.nd2", 0),
    "nd2.positions": ("nd2/nd2_float_uncalibrated.nd2", 0),
    "nd2.profile_records": ("nd2/nd2_float_uncalibrated.nd2", 1),
    "ndpi.max_ifds": ("ndpi/edge_ndpi_focal_coarse.ndpi", 1),
    "ndpi.max_stream_read": ("ndpi/ndpi_jpegxr_cy5.ndpi", 8),
    "netcdf3.header_bytes": ("netcdf3/netcdf3_classic.nc", 8),
    "nifti.max_header": ("nifti/nifti_pair_n1_le_int16.hdr", 1),
    "nrrd.max_header": ("nrrd/nrrd_raw_uint8_2d.nrrd", 8),
    "nrrd.max_skip": ("nrrd/nrrd_line_skip.nrrd", 1),
    "objects": ("zarr3/zarr3_hierarchy", 1),
    "precomputed.max_channels": ("precomputed/precomputed_jpeg_rgb", 2),
    "qptiff.max_ifds": ("qptiff/qptiff_component_float32_strips.qptiff", 1),
    "qptiff.max_padding": ("qptiff/qptiff_component_float32_strips.qptiff", 0),
    "qptiff.max_tail_read": ("qptiff/qptiff_fl_uint8_lzw.qptiff", 1),
    "references": ("npy/npy_c_float64.npy", 0),
    "repeats": ("fits/fits_bzip2_table.fits.bz2", 0),
    "requests": ("npy/npy_c_float64.npy", 0),
    "safe.max_boxes": ("safe/safe_l1c.SAFE.zip", 2),
    "safe.max_deflated": ("safe/safe_l2a_deflated_xml.SAFE.zip", 100),
    "safe.max_inflated": ("safe/safe_l2a_deflated_xml.SAFE.zip", 100),
    "safe.max_rest": ("safe/safe_l1c.SAFE.zip", 10),
    "safe.max_tail": ("safe/safe_l1c.SAFE.zip", 16),
    "safe.max_xml": ("safe/safe_l1c.SAFE.zip", 1000),
    "safe.max_xml_depth": ("safe/safe_l1c.SAFE.zip", 2),
    "tiff.max_ifds": ("tiff/eer_v2_frames.tif", 1),
    "tiff.max_padding": ("tiff/bilevel_lzw_strips_short.tif", 0),
    "tiff.max_planes": ("tiff/eer_v2_frames.tif", 1),
    "tiff.max_tail_read": ("tiff/bilevel_lzw_strips_short.tif", 1),
    "vsi.max_channels": ("vsi/vsi_raw_tzc.vsi", 1),
    "vsi.max_coordinates": ("vsi/vsi_raw_gray_pyramid.vsi", 2),
    "vsi.max_depth": ("vsi/vsi_raw_gray_pyramid.vsi", 1),
    "vsi.max_fields": ("vsi/vsi_raw_gray_pyramid.vsi", 1),
    "vsi.max_ifds": ("vsi/vsi_raw_gray_pyramid.vsi", 1),
    "vsi.max_levels": ("vsi/vsi_raw_gray_pyramid.vsi", 1),
    "vsi.max_tiles": ("vsi/vsi_raw_gray_pyramid.vsi", 1),
    "vsi.max_vsi": ("vsi/vsi_raw_gray_pyramid.vsi", 1024),
    "zarr3.max_inflated": ("zarr3/zarr3_deflated_documents.zip", 1),
}

# refkv's limits of the tables a parse result makes on request (`Parsed.manifest()`,
# `Parsed.arrays()`), which no zarrified output makes: an input and a value of the limit it passes
TABLE_CASES: dict[str, tuple[str, int]] = {
    "arrays": ("npy/npy_c_float64.npy", 0),
    "manifest": ("npy/npy_c_float64.npy", 0),
}


def soft_link_chain(directory: Path) -> Path:
    """An HDF5 file of the groups g0, g1 and g2, each but the last with a soft link `next` to the one
    after: its own nodes 1 group deep, its links presenting g2 3 groups deep."""
    h5py = pytest.importorskip("h5py")
    path = directory / "chain.h5"
    with h5py.File(path, "w") as f:
        for i in range(3):
            group = f.create_group(f"g{i}")
            if i < 2:
                group["next"] = h5py.SoftLink(f"/g{i + 1}")
    return path


# the budgets a layout enforces (a Python layout's, not the parse's): an input (a fixture, or what
# makes one in a directory), a value of the limit it passes, and the layout, by name
LAYOUT_CASES: dict[str, tuple[str | Callable[[Path], Path], int, str]] = {
    "hdf5.layout_depth": (soft_link_chain, 1, "refkv.experimental-virtualizarr"),
    "hdf5.layout_work": ("hdf5/hdf5_links_latest.h5", 0, "refkv.experimental-virtualizarr"),
}


def named(message: str) -> str | None:
    """The limit a budget's message names (`budget: <what> (limit "<name>")`), if it names one."""
    _, sep, tail = message.rpartition('(limit "')
    return tail.removesuffix('")') if sep and tail.endswith('")') else None


def output(path, **options) -> tuple[dict, dict]:
    _, out = zarrified(str(path), **options)
    return out.bytes_entries, out.refs


def test_each_resource_rejection_is_a_budget_naming_its_limit():
    """The table's message of each input past a resource's limit is a budget's, naming a limit
    refkv has."""
    wrong = {t: REJECTS[t][1]["message"] for t in RESOURCE
             if not REJECTS[t][1]["message"].startswith("budget: ")
             or named(REJECTS[t][1]["message"]) not in _core.LIMITS}
    assert wrong == {}


@pytest.mark.parametrize("test", sorted(t for t, (_, c) in REJECTS.items() if c["message"].startswith("budget: ")))
def test_a_budget_rejection_names_the_limit_the_caller_raises(test):
    """Each table's budget message names a limit refkv has, and reading the input refuses it as
    `BudgetExceeded` with that limit (the inputs are not read with it raised: they are made to pass
    it by far)."""
    directory, case = REJECTS[test]
    limit = named(case["message"])
    assert limit in _core.LIMITS, case["message"]
    with pytest.raises(BudgetExceeded) as e:
        output(directory / case["input"])
    assert e.value.limit == limit


def test_every_format_limit_has_a_case():
    """Each budget of a format has an input below that passes it at a value of the limit."""
    assert set(CASES) | set(TABLE_CASES) | set(LAYOUT_CASES) == set(_core.LIMITS) - IR
    assert not set(CASES) & set(TABLE_CASES)
    assert not (set(CASES) | set(TABLE_CASES)) & set(LAYOUT_CASES)
    assert set(_core.LIMITS) - IR, "no format names a budget"


@pytest.mark.parametrize("limit", sorted(CASES))
def test_a_format_limit_passed_is_an_error_and_raised_reads_in_full(limit):
    """At the case's value the input passes the limit, `BudgetExceeded` naming it and stating that
    value; raised, the input's output is the one it has at the defaults."""
    key, low = CASES[limit]
    path = paths.fixture(key)
    with pytest.raises(BudgetExceeded) as e:
        output(path, limits={limit: low})
    assert e.value.limit == limit
    assert states(e.value, low), str(e.value)
    assert output(path, limits={limit: 2**62}) == output(path)


@pytest.mark.parametrize("limit", sorted(LAYOUT_CASES))
def test_a_layout_limit_passed_is_an_error_and_raised_writes_in_full(tmp_path, limit):
    """At the case's value the layout's presentation passes the limit, `BudgetExceeded` naming it and
    stating that value, not the layout's own rejection; raised, the store is the one it is at the
    defaults."""
    key, low, name = LAYOUT_CASES[limit]
    path = str(paths.fixture(key) if isinstance(key, str) else key(tmp_path))
    with pytest.raises(BudgetExceeded) as e:
        zarrify(path, layout=Layout(name), limits={limit: low})
    assert e.value.limit == limit
    assert states(e.value, low), str(e.value)
    written = zarrify(path, layout=Layout(name), limits={limit: 2**62}).mapping
    assert dict(written) == dict(zarrify(path, layout=Layout(name)).mapping)


@pytest.mark.parametrize("limit", sorted(TABLE_CASES))
def test_a_table_limit_passed_is_an_error_and_raised_reads_in_full(limit):
    """At the case's value the parse result's table passes the limit, `BudgetExceeded` naming it and
    stating that value; raised, the table is the one it is at the defaults."""
    pa = pytest.importorskip("pyarrow")
    key, low = TABLE_CASES[limit]
    path = str(paths.fixture(key))

    def table(**opts):
        return pa.table(getattr(read(path, **opts), limit)())

    with pytest.raises(BudgetExceeded) as e:
        table(limits={limit: low})
    assert e.value.limit == limit
    assert states(e.value, low), str(e.value)
    assert table(limits={limit: 2**62}).equals(table())
