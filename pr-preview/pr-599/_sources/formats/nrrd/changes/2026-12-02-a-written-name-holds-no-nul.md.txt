Changed 2026-12-02: a `data file` descriptor that holds a NUL byte is rejected as `the data file
"<descriptor>" is not a path below the header's directory` ([§8.3](../spec.md#83-the-data-file)), by
the steps of a written name ([zarrify §1.9](../../../spec/zarrify.md#19-sources-beside-the-input)).
It was probed before: `the data file "<key>" does not exist`, an error in the Python host, or, over
HTTP, accepted where the server found a file under that name. No other accepted input's output
changes.
