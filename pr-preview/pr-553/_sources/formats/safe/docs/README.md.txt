# Sentinel-2 SAFE

refkv turns a product into a Zarr hierarchy by writing a small archive of references
to its files' bytes, without copying them ([overview](../../../docs/zarrify/README.md)). This page is
about Sentinel-2 Level-1C and Level-2A products, as a `.SAFE` directory or a `.SAFE.zip`; the convention and the profile are
[formats/safe/spec.md](../../../formats/safe/spec.md).

## Source metadata

The hierarchy keeps the product's identity on the root (its URI, level, type, baseline, tile,
sensing time and CRS), and each band's radiometric values on its array. Every file of the product is
kept: a `.SAFE` directory's under `refkv_source/objects/` (an empty file by its key alone, in
`refkv_source`'s `empty`), and a `.SAFE.zip` whole at `refkv_source/file`
([safe §6.3](../spec.md#63-the-source-metadata-node)). The format's document says it in full
([safe §6](../spec.md#6-source-metadata)).

## Supported and not supported

### In the browser

The browser code ([js/](../../../js/README.md)) reads Sentinel-2 SAFE (Level-1C and Level-2A, a `.SAFE.zip` file or a `.SAFE` directory listed with S3 ListObjectsV2):

- One group per resolution (`r10m`, `r20m`, `r60m`) and one array per band,
  one chunk per JPEG 2000 tile, with the zarr-conventions `proj` and
  `spatial` metadata; the radiometric offsets and quantification values on
  each spectral band, and every file of the product referenced under `refkv_source`.

## Try it

[example.py](example.py) zarrifies a public product and plots it with matplotlib. Its
dependencies are in its header (PEP 723), so it runs on its own, with refkv from PyPI:

```bash
uv run formats/safe/docs/example.py
```
