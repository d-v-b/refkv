Changed 2026-12-02: a written name MUST NOT hold a NUL, after its percent-decoding
([§1.9](../../zarrify.md#19-sources-beside-the-input), **Naming**). The profile's message for a name
the steps reject applies. Before, the name was probed, and the outcome was the host's: of a NRRD
header on local disk, an error in Python and an absent file in the CLI, and over HTTP whatever the
server answered. An accepted input is now rejected in two cases: a server found a file under such a
name (by dropping the NUL, say), or, in a profile that allows `..`, a later `..` removed the segment
that holds the NUL. No other accepted input's output changes.
