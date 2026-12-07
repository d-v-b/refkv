Changed 2026-12-05: the 2^26 bytes a compressed profile chunk inflates to, the 2^20 LV records and
byte-array bytes of the profile's chunks, the 100 levels of LV records, the 1024 components of a
pixel, and the 2^16 positions and 2^20 positions x components of the image are the budgets
`nd2.inflate`, `nd2.profile_records`, `nd2.lv_depth`, `nd2.components`, `nd2.positions` and
`nd2.position_channels`, which a caller raises
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits), [§2.2](../spec.md#22-lite-variant),
[§3](../spec.md#3-metadata), [§7.1](../spec.md#71-chunks), [§7.3](../spec.md#73-frames)). An input
past one is a budget error naming it, Python's `BudgetExceeded`, in place of a rejection no caller
could raise: the messages `compressed LV data inflates to more than 67108864 bytes`, `the profile's
chunks hold more than 1048576 LV records and byte-array bytes`, `LV levels nested more than 100
deep` and `more than 2^16 positions, or more than 2^20 positions x components` gain the prefix
`budget: ` and the suffix ` (limit "<name>")`, and a pixel of more than 1024 components, which was
rejected as `image width and height must be at least 1, and components from 1 to 1024`, is
`budget: more than <limit> components (limit "nd2.components")` ([§3](../spec.md#3-metadata)). An
image of no width, height or components is rejected as `image width, height and components must be at least 1`, which no longer states the
components' limit. No ND2 input's output changes.
The two position budgets' message, `more than 2^16 positions, or more than 2^20 positions x
components`, is now one message each that states the limit in force, the caller's or else the
default, in decimal: `more than <limit> positions` (`nd2.positions`, by default 65536) and `more
than <limit> positions x components` (`nd2.position_channels`, by default 1048576)
([§7.3](../spec.md#73-frames)). The source metadata still decodes a chunk within 100 levels whatever the caller's `nd2.lv_depth`
is ([§5.1](../spec.md#51-decoded-chunks)): a chunk nested deeper, one of the profile's read with the
budget raised included, is in the file's bytes only, so that raising the budget does not change
which chunks the root holds decoded, and a chunk that decodes within them, nested deeper than a
caller's lower value, refuses the input with the budget's error.
