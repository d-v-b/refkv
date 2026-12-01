Changed 2026-11-29: the IR mirror leaves `refkv_source`, with the source model
([design/source-models/ome-zarr.md](../../../../design/source-models/ome-zarr.md)), as the Zarr v2
convention's does: every object that is not empty, not a present chunk's and not an OME-XML object
at its own key, the node documents among them, is referenced whole at `refkv_source/objects/<k>`,
and `refkv_source`'s source metadata is `{"empty": E, "ignored": I}`, each member only when it is
not empty, with no `ir`, so `refkv_source` declares the convention only when it has one
([§2](../../../../formats/ome-zarr/spec.md#2-hierarchy),
[conventions §8](../../../conventions.md#8-the-sources-bytes)).
