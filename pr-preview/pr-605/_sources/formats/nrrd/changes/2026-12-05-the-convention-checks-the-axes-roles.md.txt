Changed 2026-12-05, with no change to which inputs refkv's output rejects: the axes' roles
([§4.1](../spec.md#41-the-array), [§8.2](../spec.md#82-the-fields)) are checked by refkv's
convention, not the parser, so a header without 2 or 3 axes of the role space, at most one of time
and at most one of channel, has an IR and a description. An input that one of these and also
another rule reject may be rejected with the other's reason.
