Changed 2026-12-04, rejecting more inputs: [§7.5](../spec.md#75-frames) reads each JPEG 2000 and
HTJ2K frame's SIZ, `YBR_FULL_422`'s among them, and rejects a frame that holds no codestream, or
whose components are not `S`, differ in sign, are of more bits than Bits Allocated, are signed with
Pixel Representation 0, or, with Pixel Representation 1, are unsigned and one of fewer bits than Bits
Allocated. Such frames used to be read, and a decoder gave them
other values than the image's: an unsigned 12-bit codestream under Pixel Representation 1 decoded to
4095 where the image holds -1, and a 16-bit codestream under Bits Allocated 8 to samples of two
bytes. Lossless JPEG and JPEG-LS frames were already checked so. A codestream in a JP2 file is read
from its codestream box, so that such frames are still read, and a `YBR_FULL_422` frame in a JP2
file, which used to be rejected, is now read where its codestream's SIZ is half-width chroma.
