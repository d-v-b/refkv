Changed 2026-12-03, with no change to the output of any fixture: the parser reads the channels from the
HDF5 description's objects, not from the nodes of the HDF5 hierarchy
([§8.6](../spec.md#86-the-description)). In the description, `channels` list each object
`/Channels/Channel_<n>`, also one that is no node, which has an `unread` and which the plan leaves out
as before. They lose `attributes`, which `objects` give, and `offset` and `length` are 0 where the bytes
are not read. An input that only the HDF5 hierarchy rejects
has a description, and the projection rejects it with the same message. Some inputs differ.
As [§8.2](../spec.md#82-channels) and [§8.3](../spec.md#83-checks) already had it, objects that are no
node count toward the limit of 1024 channels: past it a file is the HDF5 profile's, and a named H5J
input is rejected. `pad_right` and `pad_bottom` are read also where the HDF5 hierarchy leaves them out
for its budget of attributes: they can crop a channel where they did not, and where one is no padding
or is not less than the pictures' size, no channel is zarrified, so the file is the HDF5 profile's, and a named H5J input is rejected. A
message quotes at most 200 characters of their values. The order of the checks changes: a named H5J
input that fails one of these has its message also where the HDF5 hierarchy rejects the file. The
message names the channels that are no node.
