Changed 2026-12-03, with no change to the output of any fixture: the parser reads the channels from
the HDF5 description's objects, not from the nodes of the HDF5 hierarchy, so the description's
`channels` list each object `/Channels/Channel_<n>`, also one that is no node, and lose `attributes`,
which `objects` give ([§8.6](../spec.md#86-the-description)). The plan leaves out the channels that are
no nodes, as before. Three inputs differ: a named H5J input with no channel to present that the HDF5
hierarchy also rejects has the former's message; a message of [§8.3](../spec.md#83-checks) lists the
channels that are no nodes too, which count toward its limit; and a `pad_right` or `pad_bottom` that the
hierarchy leaves out for its attributes' budget is still the padding.
