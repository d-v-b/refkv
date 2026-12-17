Changed 2026-12-07: every structure the walk reads is described, within the IR's own limits
(`records`, `elements`, [spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)), and every
global heap collection an object's attributes name is read: past the IR's room of `2^21 + floor(size
/ 8)` elements the structures of objects other than the image's datasets had been gaps, and past 4096
collections an object's attributes named the rest had been gaps, whatever the caller's limits. The
source model's limits `walk_elements`, `walk_bytes_per_element` and `walk_collections` are gone; a
file whose description passes a limit of the IR's is refused naming it, and with the limit raised
is described in full ([source-model.md](../source-model.md#the-walk)). The IR's records leave the
room's elements and more, so no file that was described within the room changes.
