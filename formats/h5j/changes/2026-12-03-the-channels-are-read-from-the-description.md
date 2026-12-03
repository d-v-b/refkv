Changed 2026-12-03, with no change to the output of any fixture: the parser reads the channels from the
HDF5 description's objects, not from the nodes of the HDF5 hierarchy
([§8.6](../spec.md#86-the-description)). In the description, `channels` list each object
`/Channels/Channel_<n>`, also one that is no node, which has an `unread` and which the plan leaves out
as before. They lose `attributes`, which `objects` give, and `offset` and `length` are 0 where the data
is not a contiguous dataset of one dimension of bytes. An input that only the HDF5 hierarchy rejects
has a description, and the projection rejects it with the same message. Some inputs differ, which are
now as [§8.2](../spec.md#82-channels) and [§8.3](../spec.md#83-checks) have them. Objects that are no
node count toward the limit of 1024 channels: past it a file is the HDF5 profile's, and a named H5J
input is rejected. `pad_right` and `pad_bottom` are read also where the HDF5 hierarchy leaves them out
for its budget of attributes, so they can crop a channel, or be its reason, where they did not. A
message quotes at most 200 characters of their values. A named H5J input that fails one of those checks has
its message also where the HDF5 hierarchy rejects the file, and the message names the channels
that are no node.
