Changed 2026-11-21, with no change to any output: the profile's parser returns a description of the
store, each node's `attributes.json` as parsed, in place of facts that listed the nodes; the
projection reads each node's document from the description rather than from the IR
([§8.3](../../../../formats/n5/spec.md#83-the-description)). The summary is now [§8.4](../../../../formats/n5/spec.md#84-summary).
