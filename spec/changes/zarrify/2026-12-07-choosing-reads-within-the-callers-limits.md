Changed 2026-12-07: choosing a file's profile reads within the caller's limits
([§1.2](../../zarrify.md#12-input), [§1.10](../../zarrify.md#110-limits)): its rounds of reads are
the new limit `choose_rounds`, 16 unless the caller sets it, and a choice past it is refused naming
the limit, where it had been rejected whatever the caller's limits; and each range it reads is
charged to `requests` and `bytes_read` as it is made, where those reads had been charged only once
the profile's run began. A refusal while choosing carries what was read (`Rejected.reads`). No input
of the manifests is past a default, so no output of them changes.
