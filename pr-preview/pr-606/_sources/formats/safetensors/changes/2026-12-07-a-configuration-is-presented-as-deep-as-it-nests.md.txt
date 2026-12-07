Changed 2026-12-07: a configuration nested past 128 levels, within `json_depth`, is presented as
written in `configs` ([§9.2](../spec.md#92-source-metadata)), not as null. No input of the
manifest nests that deep, so no output of it changes.
