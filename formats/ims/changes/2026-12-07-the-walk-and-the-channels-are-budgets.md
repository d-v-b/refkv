Changed 2026-12-07: the walk refuses the input past more than 100000 objects, and 5 for each `Data`
dataset, naming the budget `ims.max_objects`, and past objects more than 64 links deep, naming the
budget `ims.walk_depth` ([§7.7](../spec.md#77-rejection)); a file with more than 1024 channels refuses
naming the budget `ims.max_channels` ([§2.2](../spec.md#22-the-imaris-layout)). Each of them a caller
raises, and with it raised the file is read in full. The walk had left out the objects past the first
of these bounds and stopped at level 64, and the metadata groups of a file of more than 64 channels had not been
read, whatever the caller's limits. Every channel's metadata group is now read, and the whole of a
color table its dataset holds, which the description gives with `color_table_size` (its bytes,
[§7.10](../spec.md#710-the-description)); refkv's convention still presents labels and colors for at
most 64 channels, and a table color only from a table of at most 2^18 bytes ([§4](../spec.md#4-output)),
so no output within the defaults changes but a file of more than 1024 channels, or whose color tables
are more than 2^24 bytes in all (the budget `ims.max_color_tables`, [§3](../spec.md#3-metadata), a
dataset's table counted by its data's bytes, whatever its text, before they are read), which is
refused, and a file of more than 64 channels whose channel metadata does not read, which is rejected as
one of at most 64 channels is ([§3](../spec.md#3-metadata)).
