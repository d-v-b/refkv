class VzError(Exception):
    """A classified vzip error. cls is one of: archive, entry, body, payload, resolution, request."""

    def __init__(self, cls, msg):
        super().__init__(msg)
        self.cls = cls


class InvalidInputError(Exception):
    """Writer input rejected (spec §9.1
    <https://github.com/d-v-b/refkv/blob/history/vzip-spec-r7/SPEC.md#91-requirements> /
    harness rules)."""
