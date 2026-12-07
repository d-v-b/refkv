Changed 2026-12-07: an object exactly `hdf5.walk_depth` links from the root (64 by default) is now
read; only an object more than that many links deep refuses the input, naming the budget, as
[§8.3](../spec.md#83-checks) and the message (`budget: objects more than <n> links deep (limit
"hdf5.walk_depth")`) state. The walk had refused an input whose deepest object was exactly that many
links deep. An input with an object more than that many links deep refuses as before.
