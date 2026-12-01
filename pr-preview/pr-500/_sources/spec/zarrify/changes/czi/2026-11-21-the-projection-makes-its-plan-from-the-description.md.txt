Changed 2026-11-21, with no change to any output of this convention: the profile's parser returns
its description of the file ([§7.10](../../../../formats/czi/spec.md#710-the-description)) in place of facts that held
the image's placement, images, tiles, scales and position; the projection makes those, and the
image's checks ([§7.3](../../../../formats/czi/spec.md#73-rejection)), from the description, as refkv's plan of the
image. An image across files ([§7.9](../../../../formats/czi/spec.md#79-several-files)) has a description too: the
named file's, with each part's.
