Changed 2026-12-03, with no change to the output of an accepted input but at the
limit of channels, below: the parser reads the channels
from the HDF5 description's objects, not from the nodes of the HDF5 hierarchy
([§8.6](../spec.md#86-the-description)). In the description, `channels` list each object
`/Channels/Channel_<n>`, also one that is no node, which has an `unread` and which the plan leaves out
as before. They lose `attributes`, which `objects` give, and `offset` and `length` are 0 where the data
is not a contiguous dataset of bytes. An input that only the HDF5 hierarchy rejects has a description,
and the projection rejects it with the same message. Where a named H5J input also has no channel to
present, the message is that of [§8.3](../spec.md#83-checks), which names the channels that are no
nodes too. They count toward that section's limit of channels, past which the file is the HDF5
profile's.
