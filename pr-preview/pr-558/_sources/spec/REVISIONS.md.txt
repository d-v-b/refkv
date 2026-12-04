# Spec revision log

Each entry records a revision of the reference value type's specification
([refkv.md](refkv.md)) or of its bindings ([bindings/vzip.md](bindings/vzip.md),
[bindings/phkv.md](bindings/phkv.md)): what changed, and what exposed the problem. An
incompatible change is announced here as incompatible
([refkv.md §1.3](refkv.md#13-versioning)).

The entries up to revision 12, with the snapshots of the specification and the
implementation rounds' notes they cite, are [the log as it was at revision 12](https://github.com/d-v-b/refkv/blob/history/vzip-revisions/spec/history/archive/REVISIONS.md),
at the tag `history/vzip-revisions` ([design/HISTORY.md](../design/HISTORY.md)).
No revision has been made since.

## Open feedback: browser readers (from the Neuroglancer driver)

The first reader to run in a web browser, the Neuroglancer driver, found rules of reading
over HTTP ([refkv.md §5.2](refkv.md#52-reading-over-http)) that a browser cannot follow: it cannot set
`Accept-Encoding` or bound redirects, and a cross-origin response hides `ETag`,
`Last-Modified` and `Content-Range` unless the server exposes them, so pins cannot be
checked and a 206 response cannot be verified as written (the driver accepts a cross-origin 206
whose body has exactly the requested length, and then a `size` pin fails). A future revision
could define a browser profile that permits these relaxations explicitly, and say what a writer
can do to keep pins checkable in browsers, such as recommending servers that expose the
headers. The details are in
[the log at revision 12](https://github.com/d-v-b/refkv/blob/history/vzip-revisions/spec/history/archive/REVISIONS.md#open-feedback-browser-readers-from-the-neuroglancer-driver).
