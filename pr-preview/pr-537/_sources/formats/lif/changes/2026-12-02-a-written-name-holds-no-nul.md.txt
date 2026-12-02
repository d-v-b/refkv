Changed 2026-12-02: a `File` of a LAS X project that holds a NUL, as `%00` or as the character, is
rejected as `the name "<name>" of a <element> in "<key>" is not a path below the named file's
directory`, by the steps of a written name ([§8.2](../spec.md#82-the-siblings), [zarrify
§1.9](../../../spec/zarrify.md#19-sources-beside-the-input)). It was probed before: `the document
"<key>" does not exist`, or `the LOF "<key>" does not exist`. An accepted project is now rejected in
two cases: a server found a file under such a name, or a later `..` removed the segment that holds
the NUL. No other accepted input's output changes.
