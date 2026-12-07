Changed 2026-12-07: a header is read as deep as it nests within the caller's `json_depth` (256
unless the caller sets it), a header nested deeper refusing the file, or the store whose shard it
is, naming the limit, whatever else it holds: an integer of 400 digits, a member twice, a number
out of binary64's range or text that is not JSON before that depth refuses as past `json_depth`
too, and with the limit raised the header reads, or is refused for what else it holds
([§8.2](../spec.md#82-checks), [§9.3](../spec.md#93-reading-and-checks)). The header is read once.
A header nested past 128 levels had been rejected naming no limit, whatever the caller's, and a
shard's described with that reason. No input of the manifest nests that deep, so no output of it
changes.
