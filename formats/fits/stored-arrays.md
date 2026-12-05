# FITS: stored arrays

What the FITS parser describes as stored arrays ([stored-array.md](../../spec/stored-array.md)), part of [the FITS profile](spec.md).

Every HDU with an axis (`NAXIS` above 0) has
descriptions, whether or not the profile presents them, keyed by its `header` element
(`hdus/<i>/header`), a kind of element that may declare several arrays: each of an HDU's has an
index. An image (the primary HDU, or an `IMAGE` extension) has one array, index 0; a table
(`TABLE` or `BINTABLE`) two, its rows (0) and its heap (1); a tile-compressed image (a `BINTABLE`
with `ZIMAGE = T`) three, its image (0) and its table's rows (1) and heap (2). The parser's
description gives the key: each HDU's `elements` has its `header`'s id, which keys its arrays
unless it is of no axes, and so holds none ([fits.md §9.6](spec.md#96-the-description)). In a compressed file ([fits.md §2.1](spec.md#21-a-compressed-file))
the headers and the units' elements are in the `stream` element's space: a unit's bytes are the
decoded file's.

- **Declarations.** The header's element: its cards give the array's axes and what its
  elements are (`BITPIX`, `BSCALE`, `BZERO` and `BLANK`; a table's `TFORMn`; a tile-compressed
  image's `Z` cards). A tile-compressed image whose table has a `ZSCALE`, `ZZERO` or `ZBLANK`
  column, which gives each tile's scale, zero or blank value, has a second, the table's rows (the
  `table` element), each tile's values in its row, at the places the header's `TFORMn` give the
  columns. A parameter given as a place of a card is the card's 80 bytes, a range of the header's
  element, and is the card's value (FITS Standard 4.0 section 4.2), an integer or a string; but
  a parameter of `scale_offset`, whose place is the value's own bytes (below).
- **An image.** `shape` is `NAXISn` to `NAXIS1`, the slowest first, and for two or more axes
  `axes` is their reverse, since the header lists `NAXIS1` first. `item_bits` is |`BITPIX`|. It
  is one unit in one chain, empty or the value codec `scale_offset` alone (below): each axis `Each` of its length, or an empty `List` for an axis
  of length 0, under `short`. Its row is the HDU's `data` element, or, where the HDU's data is
  longer than the image (an `IMAGE` extension whose `PCOUNT` is not 0, or whose `GCOUNT` is not
  1), the range of that element that holds the image, its first bytes, as astropy reads it; an
  image of no elements has no row. The elements are as stored, big-endian; `BSCALE` and `BZERO`
  are the chain's value codec (below).
- **A table's rows** are an array of shape [`NAXIS2`], a row an element: `item_bits` is 8 ×
  `NAXIS1`. It is one unit, the `rows` element, in an empty chain, gridded as an image, with no
  row where the rows have no bytes. What a row's bytes are (its columns' fields, an ASCII
  table's text) is its stored type, from the header's `TFORMn`, `TTYPEn`, `TDIMn` and `TBCOLn`
  (below). Rows of no bytes
  (`NAXIS1` of 0) have no `item_bits` and no grid; nor have a binary table's rows where its
  `TFORMn` are not all forms the profile reads
  ([fits.md §4.1](spec.md#41-rows-as-a-struct)) or their fields' bytes are not
  `NAXIS1` in all, since readers do not agree on where such a row is: the standard's rows are
  `NAXIS1` bytes each, as the profile cuts them, and astropy's the fields' bytes, one row after
  another. An ASCII table's row is `NAXIS1` characters, which its fields need not fill.
- **A table's heap** is the `H` bytes from `THEAP` to the end of the data
  ([fits.md §4.3](spec.md#43-the-heap)), of shape [`H`] and `item_bits` 8: one
  unit, the `heap` element, in an empty chain. An empty heap is described too, with no row; an
  ASCII table's is empty unless its `PCOUNT` is not 0. Which of its bytes a row's descriptor
  names is the profile's.
- **A tile-compressed image's image** has `shape` `ZNAXISn` to `ZNAXIS1`, `axes` as an image's,
  and `item_bits` |`ZBITPIX`|, or, where it is quantized (below), 32. Its grid is its tiles:
  `Each` of `ZTILEn` to `ZTILE1` (with the defaults of
  [fits.md §3.3](spec.md#33-tile-compressed-images)), under `short`, an edge tile
  cut to the image. Each row of its table that holds a tile is a row of the chunk
  map, at the tile's coordinates (the table's rows are the tiles in storage order, `ZNAXIS1`'s
  fastest): the tile's bytes in the heap, a range of the element of its chunk of the heap
  (`hdus/<i>/heap/<j>`, [formats/fits/source-model.md](source-model.md)), or that element
  alone where the tile is all of it. A table row with both descriptors empty holds no tile, and
  has no row.
  - **The first chain** is that of a tile in `COMPRESSED_DATA`, by `ZCMPTYPE`: `fits_rice` for
    `RICE_1` and `RICE_ONE`, its `block_size` and `byte_pix` the places of the `ZVALi` cards of
    the parameters `BLOCKSIZE` and `BYTEPIX`
    ([fits.md §3.3](spec.md#33-tile-compressed-images)), each absent where the
    header has no such card; `gzip` for `GZIP_1`; `shuffle`, then `gzip`, for `GZIP_2`, the
    shuffle's `element_size` a value, the bytes of an element (4 under quantization), for which
    the header has no card; and no codec for `NOCOMPRESS`. Each chain begins with the image's
    value codec, where it has one (`scale_offset`, below).
  - **Quantization.** A float image (`ZBITPIX` below 0) whose table has the columns `ZSCALE` and
    `ZZERO` is quantized (FITS Standard 4.0 section 10.2): its elements are the integers its
    tiles store, each 4 bytes, big-endian, two's complement, which the codecs above code, and its
    description stops at them. The profile makes the image's floats of them with what the
    declarations give: the dither's name, the `ZQUANTIZ` card's value (`NO_DITHER`,
    `SUBTRACTIVE_DITHER_1` or `SUBTRACTIVE_DITHER_2`; without the card, `NO_DITHER`); the tile's
    scale and zero, its row's `ZSCALE` and `ZZERO`; and the integer of a pixel of no value, its
    row's `ZBLANK` where the table has that column, else the header's `ZBLANK` card, else its
    `BLANK` card, as astropy reads it, else none. An integer I is then NaN where it is that
    blank; else 0 where it is −2147483646 under `SUBTRACTIVE_DITHER_2`; else I × scale + zero
    without a dither, and (I − R + 0.5) × scale + zero under one, computed in binary64, each
    operation rounded, in that order, then rounded to |`ZBITPIX`| bits. R is the dither's next
    random number, of the 10,000 cfitsio's `fits_init_randoms` makes (from s = 1, s ← 16807 × s
    mod (2^31 − 1) each time, the number s / (2^31 − 1) as a binary32). The source stores no seed
    of a tile's dither: it is computed, the tile's index in the table (from 0, the tiles in
    storage order) plus `ZDITHER0`. A tile starts at the number at floor(500 × N), N the number at
    (seed − 1) mod 10000, and takes one for each pixel, whatever its integer; after the last
    number it takes up the N after its own (after the last, the first) and goes on from
    floor(500 × N).
  - **The second chain.** A tile in `GZIP_COMPRESSED_DATA` is a gzip stream of its elements as
    an image stores them, never quantized. Where the table has that column, the image is not
    quantized and the first chain is not `gzip` alone (after its value codec), the description
    has a second chain, `gzip` (after the same value codec), which those tiles' rows name; where
    the first chain is that, they are in it.
    A quantized image has no second chain: such a tile holds its floats, not the integers of its
    other tiles (below).
  - **`source`.** A `RICE_1` image whose `BYTEPIX` (4 where absent) is not the bytes of an
    element (not 4, where quantized), or whose elements are floats that are not quantized, has
    the one codec `source` as its first chain, with `format` `fits` and `id` the `ZCMPTYPE`
    card's string: `fits_rice` makes integers of `BYTEPIX` bytes, which
    are then not the image's elements. astropy converts their values to the image's type; the
    profile's codec does not.
  - **A tile's width.** A `GZIP_1`, `GZIP_2` or `NOCOMPRESS` tile, and one in
    `GZIP_COMPRESSED_DATA`, is described as holding its elements at their own size (4-byte
    integers under quantization), as the profile reads it. astropy takes the size of a tile's
    values from its decoded length, and converts those of a tile stored at another size: the
    parser reads no tile, so no description tells such a tile from the others.
  - **No grid** for an image that readers do not agree on, which keeps its shape, `item_bits`
    and declarations: an integer image whose table has the columns `ZSCALE` and `ZZERO` (astropy
    scales its values where there is no dither and refuses it where there is one; the profile
    reads them as stored); a float image without those columns whose header has a `ZSCALE` or a
    `ZZERO` card (cfitsio takes the cards as every tile's and dequantizes; astropy and the
    profile read the values as stored) or a `ZBLANK` or a `BLANK` card (astropy makes a stored
    value equal to it NaN; the profile reads it as stored); an image that is not quantized whose
    table has a `ZBLANK` column; a quantized image with neither that column nor a `ZBLANK` card
    whose `BLANK` card is no integer; a quantized image of which a tile is in
    `GZIP_COMPRESSED_DATA`, whose units would hold two kinds of elements, its floats and its
    integers; and an image whose table's rows are not its columns' fields (as a table's, above),
    whose descriptors are then not where the parser read them.
  - **Its table's rows and heap** are described as a binary table's: the rows one unit, the
    `table` element; the heap one unit, the range of the HDU's element (`hdus/<i>`) that holds
    it, since its bytes are in the elements of its tiles' chunks.
- **`scale_offset`** ([stored-array.md §3.2](../../spec/stored-array.md#32-the-list)). An
  image, and a tile-compressed image that is not quantized and whose first chain is not `source`,
  whose `BSCALE` or `BZERO` makes its values other than those it stores (FITS Standard 4.0
  section 4.4.2.5: `BZERO` + `BSCALE` × the stored value), has the value codec `scale_offset`
  first in each of its chains: its `slope` the place of `BSCALE`'s value and its `intercept` of
  `BZERO`'s, each absent where the header has no such card. The place is the value's own bytes in
  the card, from its first character to the space or `/` after its last. Its `output` is the
  integers of the other signedness where the cards' numbers are, exactly, the standard's
  convention for them (section 5.2.5), however the cards write them (`1`, `1.0`, `3.2768E4`), as
  astropy reads them but for a card binary64 does not hold, whose number astropy rounds to it
  first and refkv reads exactly (`BSCALE = 1.0000000000000000001`): with `BSCALE` absent or 1, a
  `BZERO` of 2^(n−1) on an image of 16, 32 or 64 bits, an unsigned `int` of those bits,
  big-endian; or of −128 on one of 8 bits, a signed 8-bit `int`. It is a big-endian `binary64`
  `float` otherwise. Where the numbers are exactly 1 and 0, or a card is no number or not a
  decimal the entry reads (a complex value, a string, a `HIERARCH` card, a number past
  `binary64`'s range), the chain has none, and the values are the profile's to scale. A `BLANK`
  card is the profile's: the value codec maps a blank pixel as any other. astropy computes the
  floats of an image of 8 or 16 bits, or of `binary32`, in `binary32`, `BSCALE`, `BZERO` and each
  step rounded to it, so that its values may differ from the codec's beyond their last bit (most
  where the sum cancels), and be infinite or NaN where a number or product passes `binary32`'s
  range and the codec's is finite.
- **`stored_type`** ([stored-array.md §2.6](../../spec/stored-array.md#26-the-stored-type)) is
  given where `item_bits` is and a reader can decode the elements, every number big-endian, as
  FITS stores them (FITS Standard 4.0, sections 5.2 and 5.3):
  - an image's, its `BITPIX`'s: 8, an unsigned 8-bit `int`; 16, 32 and 64, a signed `int`; −32
    and −64, a `float` of `binary32` and `binary64`;
  - a binary table's rows, a `struct` of its columns' fields, each at the bytes the columns before
    it take and named as [fits.md §4.1](spec.md#41-rows-as-a-struct) names it: `L` an `enum` of
    `true` (the byte `T`) and `false` (`F`) over an unsigned 8-bit `int`, its 0 (undefined) no
    member's, since a `bool` is false only where 0; `B` an unsigned 8-bit `int`; `I`, `J` and `K`
    a signed `int` of 16, 32 and 64 bits; `E` and `D` a `float`; `C` and `M` a `complex` over two
    `float`s; `A` a `string` of `ascii`, `null_terminated` (FITS Standard 4.0, section 7.3.3.1),
    over `bytes` of `r`, its trailing spaces, which astropy and cfitsio drop, kept as the string's
    (an ASCII table's text, below, ends at its spaces; the IR has no end that is a zero or the
    spaces before it), and the convention of substrings (`rAw`) not read;
    `X` an `array` of the `ceil(r / 8)` bytes that hold its bits, each an unsigned 8-bit `int`, the
    bits as stored; `P` and `Q` a `struct` of the descriptor's count `n` and offset `o`, each a
    signed `int` of 32 or 64 bits. Any other letter's `r` values are an `array` of `r` where `r` is
    above 1, and a column of `r = 0` has no member. A column's `TDIMn` (section 7.3.2) of at most
    999 axes shapes its field, its axes the slowest first: a column of numbers, logicals or
    complex numbers whose `TDIMn` holds exactly its `r` values, an `array` of that shape (one
    value too, where `TDIMn` has more than one axis); a column of characters, the first axis each
    string's width, an `array` of the others' shape of such strings, or the one string where there
    are no others. A column of characters whose `TDIMn` does not hold exactly its `r` characters,
    or is unreadable or of more than 999 axes, is `bytes` of `r`: the standard lets the axes hold
    fewer, the bytes after them undefined, which no string's type holds, and where its strings
    start is then not known. A column of numbers keeps its `r` values, the undefined ones among
    them, where its `TDIMn` holds fewer or is unreadable; the `TDIMn` of a column of bits or of a
    descriptor is not read. Where two columns have one name, the rows are `bytes` of `NAXIS1`. A string is
    declared `ascii`, as the standard has it, whatever bytes a file holds;
  - an ASCII table's rows, a `struct` of each column's text, a `string` of `ascii`,
    `space_padded`, over `bytes` of its `TFORMn`'s width (`Aw`, `Iw`, `Fw.d`, `Ew.d` or `Dw.d`),
    at its `TBCOLn`; a number's leading spaces are the string's, and the characters between
    columns are padding. Where a column has no such `TBCOLn` or `TFORMn`, passes the row,
    overlaps another or has another's name, or the table has no column, the rows are `bytes` of
    `NAXIS1`;
  - a heap's, `bytes` of 1: a row's descriptor gives where its values are and how many, and the
    column's `TFORMn` their type, which no stored type holds;
  - a tile-compressed image's, its pixels' type by `ZBITPIX`, as an image's, or a quantized
    image's integers, a signed 32-bit `int`: what `fits_rice`, `gzip` (after `shuffle` under
    `GZIP_2`) and no codec make, each big-endian, with a grid or not. An image whose first chain
    is `source` has none, since that codec's entry gives no byte order, and nor has one whose
    pixels' type readers do not agree on: a quantized image with a tile in `GZIP_COMPRESSED_DATA`,
    which holds floats, and a float image with a `ZSCALE`, `ZZERO`, `ZBLANK` or `BLANK` card,
    whose pixels some readers dequantize from integers.
- **The grid** is dense, but a tile-compressed image's, which is sparse, a table row whose
  descriptors are both empty leaving its tile out: FITS has no fill value. `BLANK`, the stored
  value of a pixel with none, is a declaration.
