Changed 2026-12-05, giving arrays a type they lacked: a tile-compressed image's stored type no longer
depends on its grid ([stored-arrays.md](../stored-arrays.md)). An image with no grid now has its
pixels' type, but where readers do not agree on it: a quantized image with a tile in
`GZIP_COMPRESSED_DATA`, and a float image with a `ZSCALE`, `ZZERO`, `ZBLANK` or `BLANK` card.
