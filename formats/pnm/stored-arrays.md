# PNM: stored arrays

What the PNM parser describes as stored arrays ([stored-array.md](../../spec/stored-array.md)), part of [the PNM profile](spec.md).

A PNM file's raster is one stored array, keyed by the file's `header` element, with no index. The
description's `elements.header` is that element's id ([pnm.md §8.5](spec.md#85-the-description)).

- **Declarations.** Ranges of the `header` element, in this order: the magic, (0, 2), which gives a
  pixel's samples, and the maxval's digits, which give a sample's bytes. The format fixes the byte
  order (the most significant byte first), which no place declares.
- **`shape`** is the height and the width, then, for a color image (`P6`), 3, a pixel's samples. `axes`
  is `[1, 0]`, or `[1, 0, 2]`: the header gives the width first, and the samples' axis, which it does
  not give, is last.
- **`item_bits`** is a sample's: 8 for the maxval 255, 16 for 65535.
- **The grid** is one unit, the whole array: each axis `Each` of its length, under `short`. Its row is
  the `data` element. The profile's checks ([pnm.md §8.2](spec.md#82-checks)) leave no axis of length
  0, and no raster that is not whole in the file, so no array of a PNM file lacks a grid but by the
  limits of [stored-array.md §6](../../spec/stored-array.md#6-in-the-ir).
- **The chain** is empty: the raster is as it is.
- **The grid** is dense: PNM has no fill value.

A file of several images is rejected ([pnm.md §8.2](spec.md#82-checks) says which bytes after the raster
tell), so none has a second array.
