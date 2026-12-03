Changed 2026-12-03, with no change to which inputs are rejected: [§7.8](../spec.md#78-the-description)
states that the parser leaves two rejections, of an omero window that is not finite and of a chunk
whose reference payload is past its limit, to an output of the convention. A file that one of these
and also another rule reject may be rejected with the other's reason, which a store of files records.
