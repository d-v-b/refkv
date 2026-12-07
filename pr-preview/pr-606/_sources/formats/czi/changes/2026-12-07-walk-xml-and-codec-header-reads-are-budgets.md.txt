Changed 2026-12-07: the 2^23 segments walked, the 2^26 bytes of the metadata XML and the 2^16
bytes of a subblock's data read for its codec header are the budgets `czi.max_walk`, `czi.max_xml`
and `czi.max_header` ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits),
[§7.2](../spec.md#72-structures-and-the-walk), [§7.3](../spec.md#73-rejection),
[§7.4](../spec.md#74-codec-headers)). Past one the input refuses naming it (`budget: more than
8388608 segments walked, the segment at <offset> past them (limit "czi.max_walk")`, `budget: the
metadata XML of <x> bytes is longer than 67108864 bytes (limit "czi.max_xml")`, `budget: the codec
header of the subblock at <offset> continues past the 65536 bytes read for it (limit
"czi.max_header")`), where the walk had ended in the tail, the XML had given the layout no values,
and the subblock had no coded size, whatever the caller's limits; with the budget raised they are
read. The TimeStamps, FocusPositions and EventList attachments are read whole and their values and
events held whatever their number, where past 2^16 bytes of values, 2^20 events or 2^26 bytes they
had been described without their values or as bytes. No fixture's output changes.
