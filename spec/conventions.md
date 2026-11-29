# refkv's Zarr conventions

This document held the rules every format's convention shared. Each format's document,
`zarrify/<p>.md`, now states the ones its output follows, for that format alone, in its last part,
**The convention's general rules** ([docs/format-documents.md](../docs/format-documents.md) is the
grammar of a document), so that each document reads alone, a tagged one included (d-v-b/refkv#459,
step 2d). What remains here points to where each rule went, so that links to it still lead
somewhere; it states no rule. Its changes are in [zarrify/changes/conventions/](zarrify/changes/conventions/).

<!-- profiles:conventions-table -->
The table is rendered from the registry, [zarrify/profiles/](zarrify/profiles/), when the documentation site is built: see it on [the site](https://d-v-b.github.io/refkv/spec/conventions.html).
<!-- /profiles -->

## 1. Conventions

Each format's convention and its CMO are its document's section 1, **Declaration**, and its version
is stated in the document's header; the rule of versions every convention follows is
[spec/zarrify.md, Profiles](zarrify.md#profiles), **Conventions and versions**.

## 2. Attributes

Stated in each document whose output follows it: [czi §8](zarrify/czi.md#8-attributes), [dicom §10](zarrify/dicom.md#10-attributes), [envi §9](zarrify/envi.md#9-attributes), [fits §10](zarrify/fits.md#10-attributes), [flac §9](zarrify/flac.md#9-attributes), [grib §9](zarrify/grib.md#9-attributes), [h5j §9](zarrify/h5j.md#9-attributes), [hdf4 §10](zarrify/hdf4.md#10-attributes), [hdf5 §9](zarrify/hdf5.md#9-attributes), [ims §8](zarrify/ims.md#8-attributes), [lif §10](zarrify/lif.md#10-attributes), [mp3 §9](zarrify/mp3.md#9-attributes), [mp4 §9](zarrify/mp4.md#9-attributes), [mrc-dataset §6](zarrify/mrc-dataset.md#6-attributes), [mrc §9](zarrify/mrc.md#9-attributes), [n5 §9](zarrify/n5.md#9-attributes), [nd2 §8](zarrify/nd2.md#8-attributes), [ndpi §8](zarrify/ndpi.md#8-attributes), [netcdf3 §8](zarrify/netcdf3.md#8-attributes), [nifti §8](zarrify/nifti.md#8-attributes), [npy §9](zarrify/npy.md#9-attributes), [nrrd §9](zarrify/nrrd.md#9-attributes), [ome-zarr §12](zarrify/ome-zarr.md#12-attributes), [precomputed §12](zarrify/precomputed.md#12-attributes), [qptiff §8](zarrify/qptiff.md#8-attributes), [safe §9](zarrify/safe.md#9-attributes), [safetensors §10](zarrify/safetensors.md#10-attributes), [tiff §8](zarrify/tiff.md#8-attributes), [vsi §10](zarrify/vsi.md#10-attributes), [zarr2 §8](zarrify/zarr2.md#8-attributes), [zarr3 §8](zarrify/zarr3.md#8-attributes).

## 3. Arrays

Stated in each document whose output follows it: [czi §9](zarrify/czi.md#9-arrays), [dicom §11](zarrify/dicom.md#11-arrays), [envi §10](zarrify/envi.md#10-arrays), [fits §11](zarrify/fits.md#11-arrays), [flac §10](zarrify/flac.md#10-arrays), [grib §10](zarrify/grib.md#10-arrays), [h5j §10](zarrify/h5j.md#10-arrays), [hdf4 §11](zarrify/hdf4.md#11-arrays), [hdf5 §10](zarrify/hdf5.md#10-arrays), [ims §9](zarrify/ims.md#9-arrays), [lif §11](zarrify/lif.md#11-arrays), [mp3 §10](zarrify/mp3.md#10-arrays), [mp4 §10](zarrify/mp4.md#10-arrays), [mrc-dataset §7](zarrify/mrc-dataset.md#7-arrays), [mrc §10](zarrify/mrc.md#10-arrays), [n5 §10](zarrify/n5.md#10-arrays), [nd2 §9](zarrify/nd2.md#9-arrays), [ndpi §9](zarrify/ndpi.md#9-arrays), [netcdf3 §9](zarrify/netcdf3.md#9-arrays), [nifti §9](zarrify/nifti.md#9-arrays), [npy §10](zarrify/npy.md#10-arrays), [nrrd §10](zarrify/nrrd.md#10-arrays), [ome-zarr §13](zarrify/ome-zarr.md#13-arrays), [precomputed §13](zarrify/precomputed.md#13-arrays), [qptiff §9](zarrify/qptiff.md#9-arrays), [safe §10](zarrify/safe.md#10-arrays), [safetensors §11](zarrify/safetensors.md#11-arrays), [tiff §9](zarrify/tiff.md#9-arrays), [vsi §11](zarrify/vsi.md#11-arrays), [zarr2 §9](zarrify/zarr2.md#9-arrays), [zarr3 §9](zarrify/zarr3.md#9-arrays).

## 4. Images

Stated in each document whose output follows it: [czi §10](zarrify/czi.md#10-images), [dicom §12](zarrify/dicom.md#12-images), [envi §11](zarrify/envi.md#11-images), [h5j §11](zarrify/h5j.md#11-images), [ims §10](zarrify/ims.md#10-images), [lif §12](zarrify/lif.md#12-images), [mrc §11](zarrify/mrc.md#11-images), [n5 §11](zarrify/n5.md#11-images), [nd2 §10](zarrify/nd2.md#10-images), [ndpi §10](zarrify/ndpi.md#10-images), [nifti §10](zarrify/nifti.md#10-images), [nrrd §11](zarrify/nrrd.md#11-images), [ome-zarr §14](zarrify/ome-zarr.md#14-images), [precomputed §14](zarrify/precomputed.md#14-images), [qptiff §10](zarrify/qptiff.md#10-images), [tiff §10](zarrify/tiff.md#10-images), [vsi §12](zarrify/vsi.md#12-images).

## 5. Units

Stated in each document whose output follows it: [czi §11](zarrify/czi.md#11-units), [h5j §12](zarrify/h5j.md#12-units), [ims §11](zarrify/ims.md#11-units), [lif §13](zarrify/lif.md#13-units), [mrc §12](zarrify/mrc.md#12-units), [n5 §12](zarrify/n5.md#12-units), [nd2 §11](zarrify/nd2.md#11-units), [ndpi §11](zarrify/ndpi.md#11-units), [nifti §11](zarrify/nifti.md#11-units), [nrrd §12](zarrify/nrrd.md#12-units), [precomputed §15](zarrify/precomputed.md#15-units), [qptiff §11](zarrify/qptiff.md#11-units), [tiff §11](zarrify/tiff.md#11-units).

## 6. Source metadata as JSON

Stated in each document whose output follows it: [czi §12](zarrify/czi.md#12-source-metadata-as-json), [dicom §13](zarrify/dicom.md#13-source-metadata-as-json), [envi §12](zarrify/envi.md#12-source-metadata-as-json), [fits §12](zarrify/fits.md#12-source-metadata-as-json), [flac §11](zarrify/flac.md#11-source-metadata-as-json), [h5j §13](zarrify/h5j.md#13-source-metadata-as-json), [hdf4 §12](zarrify/hdf4.md#12-source-metadata-as-json), [hdf5 §11](zarrify/hdf5.md#11-source-metadata-as-json), [lif §14](zarrify/lif.md#14-source-metadata-as-json), [mp3 §11](zarrify/mp3.md#11-source-metadata-as-json), [mp4 §11](zarrify/mp4.md#11-source-metadata-as-json), [mrc §13](zarrify/mrc.md#13-source-metadata-as-json), [n5 §13](zarrify/n5.md#13-source-metadata-as-json), [nd2 §12](zarrify/nd2.md#12-source-metadata-as-json), [ndpi §12](zarrify/ndpi.md#12-source-metadata-as-json), [netcdf3 §10](zarrify/netcdf3.md#10-source-metadata-as-json), [nifti §12](zarrify/nifti.md#12-source-metadata-as-json), [npy §11](zarrify/npy.md#11-source-metadata-as-json), [nrrd §13](zarrify/nrrd.md#13-source-metadata-as-json), [ome-zarr §15](zarrify/ome-zarr.md#15-source-metadata-as-json), [precomputed §16](zarrify/precomputed.md#16-source-metadata-as-json), [safe §11](zarrify/safe.md#11-source-metadata-as-json), [safetensors §12](zarrify/safetensors.md#12-source-metadata-as-json), [tiff §12](zarrify/tiff.md#12-source-metadata-as-json), [vsi §13](zarrify/vsi.md#13-source-metadata-as-json), [zarr2 §10](zarrify/zarr2.md#10-source-metadata-as-json), [zarr3 §10](zarrify/zarr3.md#10-source-metadata-as-json).

## 7. Source values as arrays

Stated in each document whose output follows it: [fits §13](zarrify/fits.md#13-source-values-as-arrays), [flac §12](zarrify/flac.md#12-source-values-as-arrays), [hdf4 §13](zarrify/hdf4.md#13-source-values-as-arrays), [hdf5 §12](zarrify/hdf5.md#12-source-values-as-arrays), [mrc §14](zarrify/mrc.md#14-source-values-as-arrays), [netcdf3 §11](zarrify/netcdf3.md#11-source-values-as-arrays), [nifti §13](zarrify/nifti.md#13-source-values-as-arrays), [npy §12](zarrify/npy.md#12-source-values-as-arrays), [nrrd §14](zarrify/nrrd.md#14-source-values-as-arrays), [safetensors §13](zarrify/safetensors.md#13-source-values-as-arrays).

## 8. The source's bytes

Stated in each document whose output follows it: [czi §13](zarrify/czi.md#13-the-sources-bytes), [dicom §14](zarrify/dicom.md#14-the-sources-bytes), [envi §13](zarrify/envi.md#13-the-sources-bytes), [fits §14](zarrify/fits.md#14-the-sources-bytes), [flac §13](zarrify/flac.md#13-the-sources-bytes), [grib §11](zarrify/grib.md#11-the-sources-bytes), [h5j §14](zarrify/h5j.md#14-the-sources-bytes), [hdf4 §14](zarrify/hdf4.md#14-the-sources-bytes), [hdf5 §13](zarrify/hdf5.md#13-the-sources-bytes), [ims §12](zarrify/ims.md#12-the-sources-bytes), [lif §15](zarrify/lif.md#15-the-sources-bytes), [mp3 §12](zarrify/mp3.md#12-the-sources-bytes), [mp4 §12](zarrify/mp4.md#12-the-sources-bytes), [mrc-dataset §8](zarrify/mrc-dataset.md#8-the-sources-bytes), [mrc §15](zarrify/mrc.md#15-the-sources-bytes), [n5 §14](zarrify/n5.md#14-the-sources-bytes), [nd2 §13](zarrify/nd2.md#13-the-sources-bytes), [ndpi §13](zarrify/ndpi.md#13-the-sources-bytes), [netcdf3 §12](zarrify/netcdf3.md#12-the-sources-bytes), [nifti §14](zarrify/nifti.md#14-the-sources-bytes), [npy §13](zarrify/npy.md#13-the-sources-bytes), [nrrd §15](zarrify/nrrd.md#15-the-sources-bytes), [ome-zarr §16](zarrify/ome-zarr.md#16-the-sources-bytes), [precomputed §17](zarrify/precomputed.md#17-the-sources-bytes), [qptiff §12](zarrify/qptiff.md#12-the-sources-bytes), [safe §12](zarrify/safe.md#12-the-sources-bytes), [safetensors §14](zarrify/safetensors.md#14-the-sources-bytes), [tiff §13](zarrify/tiff.md#13-the-sources-bytes), [vsi §14](zarrify/vsi.md#14-the-sources-bytes), [zarr2 §11](zarrify/zarr2.md#11-the-sources-bytes), [zarr3 §11](zarrify/zarr3.md#11-the-sources-bytes).

## 9. Dataset layouts

Stated in each document whose output follows it: [grib §12](zarrify/grib.md#12-dataset-layouts), [mrc-dataset §9](zarrify/mrc-dataset.md#9-dataset-layouts), [mrc §16](zarrify/mrc.md#16-dataset-layouts).

## 10. Coded streams

Stated in each document whose output follows it: [flac §14](zarrify/flac.md#14-coded-streams), [h5j §15](zarrify/h5j.md#15-coded-streams), [mp3 §13](zarrify/mp3.md#13-coded-streams), [mp4 §13](zarrify/mp4.md#13-coded-streams).

## 11. Format documents

The grammar of a format's document is [docs/format-documents.md](../docs/format-documents.md).

### 11.1 Parts

[docs/format-documents.md §1](../docs/format-documents.md#1-parts).

### 11.2 Declaration

[docs/format-documents.md §2](../docs/format-documents.md#2-declaration).

### 11.3 The source's bytes

[docs/format-documents.md §3](../docs/format-documents.md#3-the-sources-bytes).

### 11.4 Equivalence

[docs/format-documents.md §4](../docs/format-documents.md#4-equivalence).

### 11.5 Layout tables

[docs/format-documents.md §5](../docs/format-documents.md#5-layout-tables).

## 12. GRIB messages

The codec `refkv.grib` is GRIB's own: [grib §3.4](zarrify/grib.md#34-the-codec-refkvgrib).

## The shared types

Each type every convention may use is stated, under its name, in each document that uses it, in
the section listed (a document's own links to it name it by its anchor, `#type-<name>`):

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**: [czi](zarrify/czi.md#1-declaration), [dicom](zarrify/dicom.md#1-declaration), [envi](zarrify/envi.md#1-declaration), [fits](zarrify/fits.md#1-declaration), [flac](zarrify/flac.md#1-declaration), [grib](zarrify/grib.md#1-declaration), [h5j](zarrify/h5j.md#1-declaration), [hdf4](zarrify/hdf4.md#1-declaration), [hdf5](zarrify/hdf5.md#1-declaration), [ims](zarrify/ims.md#1-declaration), [lif](zarrify/lif.md#1-declaration), [mp3](zarrify/mp3.md#1-declaration), [mp4](zarrify/mp4.md#1-declaration), [mrc-dataset](zarrify/mrc-dataset.md#1-declaration), [mrc](zarrify/mrc.md#1-declaration), [n5](zarrify/n5.md#1-declaration), [nd2](zarrify/nd2.md#1-declaration), [ndpi](zarrify/ndpi.md#1-declaration), [netcdf3](zarrify/netcdf3.md#1-declaration), [nifti](zarrify/nifti.md#1-declaration), [npy](zarrify/npy.md#1-declaration), [nrrd](zarrify/nrrd.md#1-declaration), [ome-zarr](zarrify/ome-zarr.md#1-declaration), [precomputed](zarrify/precomputed.md#1-declaration), [qptiff](zarrify/qptiff.md#1-declaration), [safe](zarrify/safe.md#1-declaration), [safetensors](zarrify/safetensors.md#1-declaration), [tiff](zarrify/tiff.md#1-declaration), [vsi](zarrify/vsi.md#1-declaration), [zarr2](zarrify/zarr2.md#1-declaration), [zarr3](zarrify/zarr3.md#1-declaration).

<a id="type-declaration"></a>**`Declaration`**: [czi](zarrify/czi.md#8-attributes), [dicom](zarrify/dicom.md#10-attributes), [envi](zarrify/envi.md#9-attributes), [fits](zarrify/fits.md#10-attributes), [flac](zarrify/flac.md#9-attributes), [grib](zarrify/grib.md#9-attributes), [h5j](zarrify/h5j.md#9-attributes), [hdf4](zarrify/hdf4.md#10-attributes), [hdf5](zarrify/hdf5.md#9-attributes), [ims](zarrify/ims.md#8-attributes), [lif](zarrify/lif.md#10-attributes), [mp3](zarrify/mp3.md#9-attributes), [mp4](zarrify/mp4.md#9-attributes), [mrc-dataset](zarrify/mrc-dataset.md#6-attributes), [mrc](zarrify/mrc.md#9-attributes), [n5](zarrify/n5.md#9-attributes), [nd2](zarrify/nd2.md#8-attributes), [ndpi](zarrify/ndpi.md#8-attributes), [netcdf3](zarrify/netcdf3.md#8-attributes), [nifti](zarrify/nifti.md#8-attributes), [npy](zarrify/npy.md#9-attributes), [nrrd](zarrify/nrrd.md#9-attributes), [ome-zarr](zarrify/ome-zarr.md#12-attributes), [precomputed](zarrify/precomputed.md#12-attributes), [qptiff](zarrify/qptiff.md#8-attributes), [safe](zarrify/safe.md#9-attributes), [safetensors](zarrify/safetensors.md#10-attributes), [tiff](zarrify/tiff.md#8-attributes), [vsi](zarrify/vsi.md#10-attributes), [zarr2](zarrify/zarr2.md#8-attributes), [zarr3](zarrify/zarr3.md#8-attributes).

<a id="type-rootproperty"></a>**`RootProperty`**: [czi](zarrify/czi.md#8-attributes), [dicom](zarrify/dicom.md#10-attributes), [envi](zarrify/envi.md#9-attributes), [fits](zarrify/fits.md#10-attributes), [flac](zarrify/flac.md#9-attributes), [grib](zarrify/grib.md#9-attributes), [h5j](zarrify/h5j.md#9-attributes), [hdf4](zarrify/hdf4.md#10-attributes), [hdf5](zarrify/hdf5.md#9-attributes), [ims](zarrify/ims.md#8-attributes), [lif](zarrify/lif.md#10-attributes), [mp3](zarrify/mp3.md#9-attributes), [mp4](zarrify/mp4.md#9-attributes), [mrc-dataset](zarrify/mrc-dataset.md#6-attributes), [mrc](zarrify/mrc.md#9-attributes), [n5](zarrify/n5.md#9-attributes), [nd2](zarrify/nd2.md#8-attributes), [ndpi](zarrify/ndpi.md#8-attributes), [netcdf3](zarrify/netcdf3.md#8-attributes), [nifti](zarrify/nifti.md#8-attributes), [npy](zarrify/npy.md#9-attributes), [nrrd](zarrify/nrrd.md#9-attributes), [ome-zarr](zarrify/ome-zarr.md#12-attributes), [precomputed](zarrify/precomputed.md#12-attributes), [qptiff](zarrify/qptiff.md#8-attributes), [safe](zarrify/safe.md#9-attributes), [safetensors](zarrify/safetensors.md#10-attributes), [tiff](zarrify/tiff.md#8-attributes), [vsi](zarrify/vsi.md#10-attributes), [zarr2](zarrify/zarr2.md#8-attributes), [zarr3](zarrify/zarr3.md#8-attributes).

<a id="type-nodeproperty"></a>**`NodeProperty`**: [czi](zarrify/czi.md#8-attributes), [dicom](zarrify/dicom.md#10-attributes), [fits](zarrify/fits.md#10-attributes), [grib](zarrify/grib.md#9-attributes), [h5j](zarrify/h5j.md#9-attributes), [hdf4](zarrify/hdf4.md#10-attributes), [hdf5](zarrify/hdf5.md#9-attributes), [lif](zarrify/lif.md#10-attributes), [mp4](zarrify/mp4.md#9-attributes), [n5](zarrify/n5.md#9-attributes), [netcdf3](zarrify/netcdf3.md#8-attributes), [nifti](zarrify/nifti.md#8-attributes), [ome-zarr](zarrify/ome-zarr.md#12-attributes), [precomputed](zarrify/precomputed.md#12-attributes), [safe](zarrify/safe.md#9-attributes), [safetensors](zarrify/safetensors.md#10-attributes), [tiff](zarrify/tiff.md#8-attributes), [vsi](zarrify/vsi.md#10-attributes), [zarr2](zarrify/zarr2.md#8-attributes), [zarr3](zarrify/zarr3.md#8-attributes).

<a id="type-source"></a>**`Source`**: [czi](zarrify/czi.md#8-attributes), [dicom](zarrify/dicom.md#10-attributes), [envi](zarrify/envi.md#9-attributes), [fits](zarrify/fits.md#10-attributes), [flac](zarrify/flac.md#9-attributes), [grib](zarrify/grib.md#9-attributes), [h5j](zarrify/h5j.md#9-attributes), [hdf4](zarrify/hdf4.md#10-attributes), [hdf5](zarrify/hdf5.md#9-attributes), [ims](zarrify/ims.md#8-attributes), [lif](zarrify/lif.md#10-attributes), [mp3](zarrify/mp3.md#9-attributes), [mp4](zarrify/mp4.md#9-attributes), [mrc-dataset](zarrify/mrc-dataset.md#6-attributes), [mrc](zarrify/mrc.md#9-attributes), [n5](zarrify/n5.md#9-attributes), [nd2](zarrify/nd2.md#8-attributes), [ndpi](zarrify/ndpi.md#8-attributes), [netcdf3](zarrify/netcdf3.md#8-attributes), [nifti](zarrify/nifti.md#8-attributes), [npy](zarrify/npy.md#9-attributes), [nrrd](zarrify/nrrd.md#9-attributes), [ome-zarr](zarrify/ome-zarr.md#12-attributes), [precomputed](zarrify/precomputed.md#12-attributes), [qptiff](zarrify/qptiff.md#8-attributes), [safe](zarrify/safe.md#9-attributes), [safetensors](zarrify/safetensors.md#10-attributes), [tiff](zarrify/tiff.md#8-attributes), [vsi](zarrify/vsi.md#10-attributes), [zarr2](zarrify/zarr2.md#8-attributes), [zarr3](zarrify/zarr3.md#8-attributes).

<a id="type-arraydocument"></a>**`ArrayDocument`**: [czi](zarrify/czi.md#9-arrays), [dicom](zarrify/dicom.md#11-arrays), [envi](zarrify/envi.md#10-arrays), [fits](zarrify/fits.md#11-arrays), [flac](zarrify/flac.md#10-arrays), [grib](zarrify/grib.md#10-arrays), [h5j](zarrify/h5j.md#10-arrays), [hdf4](zarrify/hdf4.md#11-arrays), [hdf5](zarrify/hdf5.md#10-arrays), [ims](zarrify/ims.md#9-arrays), [lif](zarrify/lif.md#11-arrays), [mp3](zarrify/mp3.md#10-arrays), [mp4](zarrify/mp4.md#10-arrays), [mrc-dataset](zarrify/mrc-dataset.md#7-arrays), [mrc](zarrify/mrc.md#10-arrays), [n5](zarrify/n5.md#10-arrays), [nd2](zarrify/nd2.md#9-arrays), [ndpi](zarrify/ndpi.md#9-arrays), [netcdf3](zarrify/netcdf3.md#9-arrays), [nifti](zarrify/nifti.md#9-arrays), [npy](zarrify/npy.md#10-arrays), [nrrd](zarrify/nrrd.md#10-arrays), [precomputed](zarrify/precomputed.md#13-arrays), [qptiff](zarrify/qptiff.md#9-arrays), [safe](zarrify/safe.md#10-arrays), [safetensors](zarrify/safetensors.md#11-arrays), [tiff](zarrify/tiff.md#9-arrays), [vsi](zarrify/vsi.md#11-arrays), [zarr2](zarrify/zarr2.md#9-arrays).

<a id="type-groupdocument"></a>**`GroupDocument`**: [czi](zarrify/czi.md#9-arrays), [dicom](zarrify/dicom.md#11-arrays), [fits](zarrify/fits.md#11-arrays), [flac](zarrify/flac.md#10-arrays), [grib](zarrify/grib.md#10-arrays), [h5j](zarrify/h5j.md#10-arrays), [hdf4](zarrify/hdf4.md#11-arrays), [hdf5](zarrify/hdf5.md#10-arrays), [lif](zarrify/lif.md#11-arrays), [mp3](zarrify/mp3.md#10-arrays), [mp4](zarrify/mp4.md#10-arrays), [mrc-dataset](zarrify/mrc-dataset.md#7-arrays), [n5](zarrify/n5.md#10-arrays), [nd2](zarrify/nd2.md#9-arrays), [netcdf3](zarrify/netcdf3.md#9-arrays), [nifti](zarrify/nifti.md#9-arrays), [npy](zarrify/npy.md#10-arrays), [ome-zarr](zarrify/ome-zarr.md#13-arrays), [precomputed](zarrify/precomputed.md#13-arrays), [safe](zarrify/safe.md#10-arrays), [safetensors](zarrify/safetensors.md#11-arrays), [tiff](zarrify/tiff.md#9-arrays), [vsi](zarrify/vsi.md#11-arrays), [zarr2](zarrify/zarr2.md#9-arrays), [zarr3](zarrify/zarr3.md#9-arrays).

<a id="type-imagegroup"></a>**`ImageGroup`**: [czi](zarrify/czi.md#10-images), [dicom](zarrify/dicom.md#12-images), [envi](zarrify/envi.md#11-images), [h5j](zarrify/h5j.md#11-images), [ims](zarrify/ims.md#10-images), [lif](zarrify/lif.md#12-images), [mrc](zarrify/mrc.md#11-images), [nd2](zarrify/nd2.md#10-images), [ndpi](zarrify/ndpi.md#10-images), [nifti](zarrify/nifti.md#10-images), [nrrd](zarrify/nrrd.md#11-images), [qptiff](zarrify/qptiff.md#10-images), [tiff](zarrify/tiff.md#10-images), [vsi](zarrify/vsi.md#12-images).

<a id="type-omeimage"></a>**`OmeImage`**: [czi](zarrify/czi.md#10-images), [dicom](zarrify/dicom.md#12-images), [envi](zarrify/envi.md#11-images), [h5j](zarrify/h5j.md#11-images), [ims](zarrify/ims.md#10-images), [lif](zarrify/lif.md#12-images), [mrc](zarrify/mrc.md#11-images), [nd2](zarrify/nd2.md#10-images), [ndpi](zarrify/ndpi.md#10-images), [nifti](zarrify/nifti.md#10-images), [nrrd](zarrify/nrrd.md#11-images), [precomputed](zarrify/precomputed.md#14-images), [qptiff](zarrify/qptiff.md#10-images), [tiff](zarrify/tiff.md#10-images), [vsi](zarrify/vsi.md#12-images).

<a id="type-multiscale"></a>**`Multiscale`**: [czi](zarrify/czi.md#10-images), [dicom](zarrify/dicom.md#12-images), [envi](zarrify/envi.md#11-images), [h5j](zarrify/h5j.md#11-images), [ims](zarrify/ims.md#10-images), [lif](zarrify/lif.md#12-images), [mrc](zarrify/mrc.md#11-images), [nd2](zarrify/nd2.md#10-images), [ndpi](zarrify/ndpi.md#10-images), [nifti](zarrify/nifti.md#10-images), [nrrd](zarrify/nrrd.md#11-images), [precomputed](zarrify/precomputed.md#14-images), [qptiff](zarrify/qptiff.md#10-images), [tiff](zarrify/tiff.md#10-images), [vsi](zarrify/vsi.md#12-images).

<a id="type-axis"></a>**`Axis`**: [czi](zarrify/czi.md#10-images), [dicom](zarrify/dicom.md#12-images), [envi](zarrify/envi.md#11-images), [h5j](zarrify/h5j.md#11-images), [ims](zarrify/ims.md#10-images), [lif](zarrify/lif.md#12-images), [mrc](zarrify/mrc.md#11-images), [nd2](zarrify/nd2.md#10-images), [ndpi](zarrify/ndpi.md#10-images), [nifti](zarrify/nifti.md#10-images), [nrrd](zarrify/nrrd.md#11-images), [precomputed](zarrify/precomputed.md#14-images), [qptiff](zarrify/qptiff.md#10-images), [tiff](zarrify/tiff.md#10-images), [vsi](zarrify/vsi.md#12-images).

<a id="type-dataset"></a>**`Dataset`**: [czi](zarrify/czi.md#10-images), [dicom](zarrify/dicom.md#12-images), [envi](zarrify/envi.md#11-images), [h5j](zarrify/h5j.md#11-images), [ims](zarrify/ims.md#10-images), [lif](zarrify/lif.md#12-images), [mrc](zarrify/mrc.md#11-images), [nd2](zarrify/nd2.md#10-images), [ndpi](zarrify/ndpi.md#10-images), [nifti](zarrify/nifti.md#10-images), [nrrd](zarrify/nrrd.md#11-images), [precomputed](zarrify/precomputed.md#14-images), [qptiff](zarrify/qptiff.md#10-images), [tiff](zarrify/tiff.md#10-images), [vsi](zarrify/vsi.md#12-images).

<a id="type-scale"></a>**`Scale`**: [czi](zarrify/czi.md#10-images), [dicom](zarrify/dicom.md#12-images), [envi](zarrify/envi.md#11-images), [h5j](zarrify/h5j.md#11-images), [ims](zarrify/ims.md#10-images), [lif](zarrify/lif.md#12-images), [mrc](zarrify/mrc.md#11-images), [n5](zarrify/n5.md#11-images), [nd2](zarrify/nd2.md#10-images), [ndpi](zarrify/ndpi.md#10-images), [nifti](zarrify/nifti.md#10-images), [nrrd](zarrify/nrrd.md#11-images), [precomputed](zarrify/precomputed.md#14-images), [qptiff](zarrify/qptiff.md#10-images), [tiff](zarrify/tiff.md#10-images), [vsi](zarrify/vsi.md#12-images).

<a id="type-translation"></a>**`Translation`**: [czi](zarrify/czi.md#10-images), [ims](zarrify/ims.md#10-images), [mrc](zarrify/mrc.md#11-images), [n5](zarrify/n5.md#11-images), [nd2](zarrify/nd2.md#10-images), [ndpi](zarrify/ndpi.md#10-images), [nifti](zarrify/nifti.md#10-images), [nrrd](zarrify/nrrd.md#11-images), [precomputed](zarrify/precomputed.md#14-images), [qptiff](zarrify/qptiff.md#10-images), [tiff](zarrify/tiff.md#10-images), [vsi](zarrify/vsi.md#12-images).

<a id="type-omero"></a>**`Omero`**: [czi](zarrify/czi.md#10-images), [dicom](zarrify/dicom.md#12-images), [h5j](zarrify/h5j.md#11-images), [ims](zarrify/ims.md#10-images), [lif](zarrify/lif.md#12-images), [mrc](zarrify/mrc.md#11-images), [nd2](zarrify/nd2.md#10-images), [ndpi](zarrify/ndpi.md#10-images), [nifti](zarrify/nifti.md#10-images), [nrrd](zarrify/nrrd.md#11-images), [precomputed](zarrify/precomputed.md#14-images), [qptiff](zarrify/qptiff.md#10-images), [tiff](zarrify/tiff.md#10-images), [vsi](zarrify/vsi.md#12-images).

<a id="type-omerochannel"></a>**`OmeroChannel`**: [czi](zarrify/czi.md#10-images), [dicom](zarrify/dicom.md#12-images), [h5j](zarrify/h5j.md#11-images), [ims](zarrify/ims.md#10-images), [lif](zarrify/lif.md#12-images), [mrc](zarrify/mrc.md#11-images), [nd2](zarrify/nd2.md#10-images), [ndpi](zarrify/ndpi.md#10-images), [nifti](zarrify/nifti.md#10-images), [nrrd](zarrify/nrrd.md#11-images), [precomputed](zarrify/precomputed.md#14-images), [qptiff](zarrify/qptiff.md#10-images), [tiff](zarrify/tiff.md#10-images), [vsi](zarrify/vsi.md#12-images).

<a id="type-window"></a>**`Window`**: [czi](zarrify/czi.md#10-images), [dicom](zarrify/dicom.md#12-images), [h5j](zarrify/h5j.md#11-images), [ims](zarrify/ims.md#10-images), [lif](zarrify/lif.md#12-images), [mrc](zarrify/mrc.md#11-images), [nd2](zarrify/nd2.md#10-images), [ndpi](zarrify/ndpi.md#10-images), [nifti](zarrify/nifti.md#10-images), [nrrd](zarrify/nrrd.md#11-images), [precomputed](zarrify/precomputed.md#14-images), [qptiff](zarrify/qptiff.md#10-images), [tiff](zarrify/tiff.md#10-images), [vsi](zarrify/vsi.md#12-images).

<a id="type-collectionroot"></a>**`CollectionRoot`**: [czi](zarrify/czi.md#10-images), [lif](zarrify/lif.md#12-images), [nd2](zarrify/nd2.md#10-images), [vsi](zarrify/vsi.md#12-images).

<a id="type-seriesgroup"></a>**`SeriesGroup`**: [czi](zarrify/czi.md#10-images), [lif](zarrify/lif.md#12-images), [nd2](zarrify/nd2.md#10-images), [vsi](zarrify/vsi.md#12-images).

<a id="type-sourcearray"></a>**`SourceArray`**: [flac](zarrify/flac.md#12-source-values-as-arrays).

<a id="table-source"></a>**The source's entries**: [czi](zarrify/czi.md#13-the-sources-bytes), [dicom](zarrify/dicom.md#14-the-sources-bytes), [envi](zarrify/envi.md#13-the-sources-bytes), [fits](zarrify/fits.md#14-the-sources-bytes), [flac](zarrify/flac.md#13-the-sources-bytes), [grib](zarrify/grib.md#11-the-sources-bytes), [h5j](zarrify/h5j.md#14-the-sources-bytes), [hdf4](zarrify/hdf4.md#14-the-sources-bytes), [hdf5](zarrify/hdf5.md#13-the-sources-bytes), [ims](zarrify/ims.md#12-the-sources-bytes), [lif](zarrify/lif.md#15-the-sources-bytes), [mp3](zarrify/mp3.md#12-the-sources-bytes), [mp4](zarrify/mp4.md#12-the-sources-bytes), [mrc](zarrify/mrc.md#15-the-sources-bytes), [n5](zarrify/n5.md#14-the-sources-bytes), [nd2](zarrify/nd2.md#13-the-sources-bytes), [ndpi](zarrify/ndpi.md#13-the-sources-bytes), [netcdf3](zarrify/netcdf3.md#12-the-sources-bytes), [nifti](zarrify/nifti.md#14-the-sources-bytes), [npy](zarrify/npy.md#13-the-sources-bytes), [nrrd](zarrify/nrrd.md#15-the-sources-bytes), [ome-zarr](zarrify/ome-zarr.md#16-the-sources-bytes), [precomputed](zarrify/precomputed.md#17-the-sources-bytes), [qptiff](zarrify/qptiff.md#12-the-sources-bytes), [safe](zarrify/safe.md#12-the-sources-bytes), [safetensors](zarrify/safetensors.md#14-the-sources-bytes), [tiff](zarrify/tiff.md#13-the-sources-bytes), [vsi](zarrify/vsi.md#14-the-sources-bytes), [zarr2](zarrify/zarr2.md#11-the-sources-bytes), [zarr3](zarrify/zarr3.md#11-the-sources-bytes).

<a id="type-datasetgroup"></a>**`DatasetGroup`**: [mrc-dataset](zarrify/mrc-dataset.md#9-dataset-layouts).

<a id="type-datavariable"></a>**`DataVariable`**: [mrc-dataset](zarrify/mrc-dataset.md#9-dataset-layouts).

<a id="type-coordinatevariable"></a>**`CoordinateVariable`**: [grib](zarrify/grib.md#12-dataset-layouts), [mrc-dataset](zarrify/mrc-dataset.md#9-dataset-layouts).

<a id="type-streamconfiguration"></a>**`StreamConfiguration`**: [flac](zarrify/flac.md#14-coded-streams), [h5j](zarrify/h5j.md#15-coded-streams), [mp3](zarrify/mp3.md#13-coded-streams), [mp4](zarrify/mp4.md#13-coded-streams).

<a id="type-streamchunk"></a>**`A chunk's bytes`**: [flac](zarrify/flac.md#14-coded-streams), [h5j](zarrify/h5j.md#15-coded-streams), [mp3](zarrify/mp3.md#13-coded-streams), [mp4](zarrify/mp4.md#13-coded-streams).

<a id="type-integer"></a>**`Integer`**: [czi](zarrify/czi.md#12-source-metadata-as-json), [dicom](zarrify/dicom.md#13-source-metadata-as-json), [fits](zarrify/fits.md#12-source-metadata-as-json), [flac](zarrify/flac.md#11-source-metadata-as-json), [h5j](zarrify/h5j.md#13-source-metadata-as-json), [hdf4](zarrify/hdf4.md#12-source-metadata-as-json), [hdf5](zarrify/hdf5.md#11-source-metadata-as-json), [mp3](zarrify/mp3.md#11-source-metadata-as-json), [mp4](zarrify/mp4.md#11-source-metadata-as-json), [mrc](zarrify/mrc.md#13-source-metadata-as-json), [nd2](zarrify/nd2.md#12-source-metadata-as-json), [ndpi](zarrify/ndpi.md#12-source-metadata-as-json), [netcdf3](zarrify/netcdf3.md#10-source-metadata-as-json), [nifti](zarrify/nifti.md#12-source-metadata-as-json), [npy](zarrify/npy.md#11-source-metadata-as-json), [safe](zarrify/safe.md#11-source-metadata-as-json), [tiff](zarrify/tiff.md#12-source-metadata-as-json), [vsi](zarrify/vsi.md#13-source-metadata-as-json).

<a id="type-float"></a>**`Float`**: [czi](zarrify/czi.md#12-source-metadata-as-json), [dicom](zarrify/dicom.md#13-source-metadata-as-json), [hdf4](zarrify/hdf4.md#12-source-metadata-as-json), [hdf5](zarrify/hdf5.md#11-source-metadata-as-json), [mrc](zarrify/mrc.md#13-source-metadata-as-json), [nd2](zarrify/nd2.md#12-source-metadata-as-json), [ndpi](zarrify/ndpi.md#12-source-metadata-as-json), [nifti](zarrify/nifti.md#12-source-metadata-as-json), [safe](zarrify/safe.md#11-source-metadata-as-json), [tiff](zarrify/tiff.md#12-source-metadata-as-json), [vsi](zarrify/vsi.md#13-source-metadata-as-json).

<a id="type-text"></a>**`Text`**: [czi](zarrify/czi.md#12-source-metadata-as-json), [dicom](zarrify/dicom.md#13-source-metadata-as-json), [envi](zarrify/envi.md#12-source-metadata-as-json), [flac](zarrify/flac.md#11-source-metadata-as-json), [hdf4](zarrify/hdf4.md#12-source-metadata-as-json), [hdf5](zarrify/hdf5.md#11-source-metadata-as-json), [mp3](zarrify/mp3.md#11-source-metadata-as-json), [mp4](zarrify/mp4.md#11-source-metadata-as-json), [mrc](zarrify/mrc.md#13-source-metadata-as-json), [nd2](zarrify/nd2.md#12-source-metadata-as-json), [ndpi](zarrify/ndpi.md#12-source-metadata-as-json), [netcdf3](zarrify/netcdf3.md#10-source-metadata-as-json), [nifti](zarrify/nifti.md#12-source-metadata-as-json), [npy](zarrify/npy.md#11-source-metadata-as-json), [nrrd](zarrify/nrrd.md#13-source-metadata-as-json), [tiff](zarrify/tiff.md#12-source-metadata-as-json).

<a id="type-name"></a>**`Name`**: [czi](zarrify/czi.md#12-source-metadata-as-json), [dicom](zarrify/dicom.md#13-source-metadata-as-json), [envi](zarrify/envi.md#12-source-metadata-as-json), [h5j](zarrify/h5j.md#13-source-metadata-as-json), [hdf4](zarrify/hdf4.md#12-source-metadata-as-json), [hdf5](zarrify/hdf5.md#11-source-metadata-as-json), [nd2](zarrify/nd2.md#12-source-metadata-as-json), [ndpi](zarrify/ndpi.md#12-source-metadata-as-json), [netcdf3](zarrify/netcdf3.md#10-source-metadata-as-json), [nifti](zarrify/nifti.md#12-source-metadata-as-json), [nrrd](zarrify/nrrd.md#13-source-metadata-as-json), [tiff](zarrify/tiff.md#12-source-metadata-as-json).

<a id="type-base64"></a>**`Base64`**: [czi](zarrify/czi.md#12-source-metadata-as-json), [dicom](zarrify/dicom.md#13-source-metadata-as-json), [flac](zarrify/flac.md#11-source-metadata-as-json), [hdf4](zarrify/hdf4.md#12-source-metadata-as-json), [hdf5](zarrify/hdf5.md#11-source-metadata-as-json), [mrc](zarrify/mrc.md#13-source-metadata-as-json), [nd2](zarrify/nd2.md#12-source-metadata-as-json), [ndpi](zarrify/ndpi.md#12-source-metadata-as-json), [nifti](zarrify/nifti.md#12-source-metadata-as-json), [safe](zarrify/safe.md#11-source-metadata-as-json), [tiff](zarrify/tiff.md#12-source-metadata-as-json), [vsi](zarrify/vsi.md#13-source-metadata-as-json).

<a id="table-collection"></a>**A collection's entries**: [czi](zarrify/czi.md#10-images), [lif](zarrify/lif.md#12-images), [nd2](zarrify/nd2.md#10-images), [vsi](zarrify/vsi.md#12-images).

<a id="type-bytes"></a>**bytes**: [fits](zarrify/fits.md#13-source-values-as-arrays), [flac](zarrify/flac.md#12-source-values-as-arrays).

<a id="type-contiguous"></a>**contiguous values**: [fits](zarrify/fits.md#13-source-values-as-arrays), [hdf4](zarrify/hdf4.md#13-source-values-as-arrays), [hdf5](zarrify/hdf5.md#12-source-values-as-arrays), [mrc](zarrify/mrc.md#14-source-values-as-arrays), [netcdf3](zarrify/netcdf3.md#11-source-values-as-arrays), [nifti](zarrify/nifti.md#13-source-values-as-arrays), [npy](zarrify/npy.md#12-source-values-as-arrays), [nrrd](zarrify/nrrd.md#14-source-values-as-arrays), [safetensors](zarrify/safetensors.md#13-source-values-as-arrays).

<a id="type-stream"></a>**a stream**: no format's output uses this form now.

<a id="type-family"></a>**a family of byte values**: no format's output uses this form now.
