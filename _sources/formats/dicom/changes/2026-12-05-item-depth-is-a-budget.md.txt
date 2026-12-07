Changed 2026-12-05: the 64 levels of items nested in sequences are the budget `dicom.max_depth`,
which a caller raises ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits),
[§7.3](../spec.md#73-datasets-and-sequences)) for the sequences the profile walks; a sequence the
profile does not walk, and every sequence of defined length the source metadata and the IR read,
is still its bytes past 64 levels whatever the caller's value, and the elements after Pixel Data
still end past 64 levels ([§5.2](../spec.md#52-the-datasets-as-json)), so that raising the budget
does not change what is read as bytes; items there nested deeper than a caller's lower value refuse
the input with the budget's error. An input past it is a budget error naming it,
Python's `BudgetExceeded`, in place of a rejection no caller could raise: the message `items nested
more than 64 deep` gains the prefix `budget: ` and the suffix ` (limit "dicom.max_depth")`. No DICOM
input's output changes.
