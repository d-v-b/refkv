# Records of past states

The earlier revisions of the specifications (the archive spec SPEC.md and its harness, VIRTUALIZE.md
and its IMS profile), their revision logs as they were when the records left the tree (the archive
spec's continues in [spec/REVISIONS.md](../spec/REVISIONS.md); VIRTUALIZE.md's stopped at revision
29, each format's document recording its own changes since), and the notes of each round of
independent implementations, are no longer files of the tree: each is a git tag, `history/<name>`, at the
commit of main at which the state it records was current. A link to one names its tag:
`https://github.com/d-v-b/refkv/blob/<tag>/<path at the tag>#anchor`.

The tags were made when the records left the tree (spec/history/ and design/conformance/), and
pushed when that change merged:

    git push origin 'refs/tags/history/*'

A clone has them after `git fetch --tags`. Each row is a record: its tag, the tag's commit and that
commit's subject, the record's path before it left, its path at the tag, and how its commit was
found ("blob": the newest commit of main at which a live document had the record's exact bytes;
"revision": the newest at which that document's revision line read the record's revision; "last
change": the newest that changed the record itself). A lost tag is made again with
`git tag <tag> <commit>`.

| Tag | Commit | Subject | Record | Path at the tag | Found by |
|---|---|---|---|---|---|
| `history/vzip-round-r1` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r1/python.md | design/conformance/archive/r1/python.md | last change |
| `history/vzip-round-r1` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r1/rust.md | design/conformance/archive/r1/rust.md | last change |
| `history/vzip-round-r1` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r1/typescript.md | design/conformance/archive/r1/typescript.md | last change |
| `history/vzip-round-r2` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r2/python.md | design/conformance/archive/r2/python.md | last change |
| `history/vzip-round-r2` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r2/rust.md | design/conformance/archive/r2/rust.md | last change |
| `history/vzip-round-r2` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r2/typescript.md | design/conformance/archive/r2/typescript.md | last change |
| `history/vzip-round-r3` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r3/python.md | design/conformance/archive/r3/python.md | last change |
| `history/vzip-round-r3` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r3/rust.md | design/conformance/archive/r3/rust.md | last change |
| `history/vzip-round-r3` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r3/typescript.md | design/conformance/archive/r3/typescript.md | last change |
| `history/vzip-round-r4` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r4/python.md | design/conformance/archive/r4/python.md | last change |
| `history/vzip-round-r4` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r4/rust.md | design/conformance/archive/r4/rust.md | last change |
| `history/vzip-round-r4` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r4/typescript.md | design/conformance/archive/r4/typescript.md | last change |
| `history/vzip-round-r5` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r5/python.md | design/conformance/archive/r5/python.md | last change |
| `history/vzip-round-r5` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r5/rust.md | design/conformance/archive/r5/rust.md | last change |
| `history/vzip-round-r5` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r5/typescript.md | design/conformance/archive/r5/typescript.md | last change |
| `history/vzip-round-r6` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r6/python.md | design/conformance/archive/r6/python.md | last change |
| `history/vzip-round-r6` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r6/rust.md | design/conformance/archive/r6/rust.md | last change |
| `history/vzip-round-r6` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r6/typescript.md | design/conformance/archive/r6/typescript.md | last change |
| `history/vzip-round-r7` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r7/python.md | design/conformance/archive/r7/python.md | last change |
| `history/vzip-round-r7` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r7/rust.md | design/conformance/archive/r7/rust.md | last change |
| `history/vzip-round-r7` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/archive/r7/typescript.md | design/conformance/archive/r7/typescript.md | last change |
| `history/zarrify-round-r1` | adb44e9223b8 | refactor!: say zarrify for virtualize, in the code, the CLI, the spec and the docs (#112) | design/conformance/virtualize/r1/python.md | design/conformance/virtualize/r1/python.md | last change |
| `history/zarrify-round-r1` | adb44e9223b8 | refactor!: say zarrify for virtualize, in the code, the CLI, the spec and the docs (#112) | design/conformance/virtualize/r1/rust.md | design/conformance/virtualize/r1/rust.md | last change |
| `history/zarrify-round-r1` | adb44e9223b8 | refactor!: say zarrify for virtualize, in the code, the CLI, the spec and the docs (#112) | design/conformance/virtualize/r1/typescript.md | design/conformance/virtualize/r1/typescript.md | last change |
| `history/zarrify-round-r2` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/virtualize/r2/python.md | design/conformance/virtualize/r2/python.md | last change |
| `history/zarrify-round-r2` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/virtualize/r2/rust.md | design/conformance/virtualize/r2/rust.md | last change |
| `history/zarrify-round-r2` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/virtualize/r2/typescript.md | design/conformance/virtualize/r2/typescript.md | last change |
| `history/zarrify-round-r3` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/virtualize/r3/python.md | design/conformance/virtualize/r3/python.md | last change |
| `history/zarrify-round-r3` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/virtualize/r3/rust.md | design/conformance/virtualize/r3/rust.md | last change |
| `history/zarrify-round-r3` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/virtualize/r3/typescript.md | design/conformance/virtualize/r3/typescript.md | last change |
| `history/zarrify-round-r4` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/virtualize/r4/python.md | design/conformance/virtualize/r4/python.md | last change |
| `history/zarrify-round-r4` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/virtualize/r4/rust.md | design/conformance/virtualize/r4/rust.md | last change |
| `history/zarrify-round-r4` | 91755cf990e5 | docs: link every section reference to its heading (#50) | design/conformance/virtualize/r4/typescript.md | design/conformance/virtualize/r4/typescript.md | last change |
| `history/vzip-harness-r10.1` | 8b568d827713 | docs(spec): split the archive spec into the reference value type and its ZIP binding (#51) | spec/history/archive/HARNESS.r10.1.md | conformance/archive/HARNESS.md | blob |
| `history/vzip-harness-r2` | 1dd37702956d | initial commit | spec/history/archive/HARNESS.r2.md | conformance/HARNESS.md | blob |
| `history/vzip-harness-r3` | 799e4831a8cb | refactor!: reorganize the repository by component and language, and merge each format's profile and convention (#43) | spec/history/archive/HARNESS.r3.md | spec/history/archive/HARNESS.r3.md | last change |
| `history/vzip-harness-r4` | 3156e00f96dd | feat(spec): converge the vzip spec through four rounds of independent implementations | spec/history/archive/HARNESS.r4.md | conformance/HARNESS.md | blob |
| `history/vzip-harness-r5` | 799e4831a8cb | refactor!: reorganize the repository by component and language, and merge each format's profile and convention (#43) | spec/history/archive/HARNESS.r5.md | spec/history/archive/HARNESS.r5.md | last change |
| `history/vzip-harness-r6` | 83a935fbe546 | feat(spec): add format versioning (vzip/0) and HTTP reading with conformance tests | spec/history/archive/HARNESS.r6.md | conformance/HARNESS.md | revision |
| `history/vzip-harness-r7` | b952aaee9850 | feat(spec): resolve the round-5 and round-6 open issues in revision 7 | spec/history/archive/HARNESS.r7.md | conformance/HARNESS.md | blob |
| `history/vzip-harness-r8` | 9524ce2066b9 | feat(spec): declare format version 0 provisional with specification revision 8 | spec/history/archive/HARNESS.r8.md | conformance/HARNESS.md | blob |
| `history/vzip-harness-r9` | 799e4831a8cb | refactor!: reorganize the repository by component and language, and merge each format's profile and convention (#43) | spec/history/archive/HARNESS.r9.md | spec/history/archive/HARNESS.r9.md | last change |
| `history/vzip-revisions` | ec774c6c2e92 | feat(uri)!: resolve references as the strict RFC 3986 libraries do (spec revision 12) (#487) | spec/history/archive/REVISIONS.md | spec/history/archive/REVISIONS.md | last change |
| `history/vzip-spec-r1` | 799e4831a8cb | refactor!: reorganize the repository by component and language, and merge each format's profile and convention (#43) | spec/history/archive/SPEC.r1.md | spec/history/archive/SPEC.r1.md | last change |
| `history/vzip-spec-r10.1` | 07bdb411f859 | docs(spec): explain where a reference's bytes that no source holds go (#54) | spec/history/archive/SPEC.r10.1.md | spec/archive.md | blob |
| `history/vzip-spec-r10` | 91755cf990e5 | docs: link every section reference to its heading (#50) | spec/history/archive/SPEC.r10.md | spec/archive.md | revision |
| `history/vzip-spec-r2` | 1dd37702956d | initial commit | spec/history/archive/SPEC.r2.md | SPEC.md | blob |
| `history/vzip-spec-r3` | 799e4831a8cb | refactor!: reorganize the repository by component and language, and merge each format's profile and convention (#43) | spec/history/archive/SPEC.r3.md | spec/history/archive/SPEC.r3.md | last change |
| `history/vzip-spec-r4.1` | 3156e00f96dd | feat(spec): converge the vzip spec through four rounds of independent implementations | spec/history/archive/SPEC.r4.1.md | SPEC.md | blob |
| `history/vzip-spec-r4` | 799e4831a8cb | refactor!: reorganize the repository by component and language, and merge each format's profile and convention (#43) | spec/history/archive/SPEC.r4.md | spec/history/archive/SPEC.r4.md | last change |
| `history/vzip-spec-r5` | 799e4831a8cb | refactor!: reorganize the repository by component and language, and merge each format's profile and convention (#43) | spec/history/archive/SPEC.r5.md | spec/history/archive/SPEC.r5.md | last change |
| `history/vzip-spec-r6` | 83a935fbe546 | feat(spec): add format versioning (vzip/0) and HTTP reading with conformance tests | spec/history/archive/SPEC.r6.md | SPEC.md | blob |
| `history/vzip-spec-r7` | b952aaee9850 | feat(spec): resolve the round-5 and round-6 open issues in revision 7 | spec/history/archive/SPEC.r7.md | SPEC.md | blob |
| `history/vzip-spec-r8.1` | e7ab0e833d2f | docs: credit kerchunk and VirtualiZarr as the basis of vzip (#7) | spec/history/archive/SPEC.r8.1.md | SPEC.md | blob |
| `history/vzip-spec-r8.2` | e359320f42a5 | feat: virtualize Nikon ND2 files and coalesce nearby range reads (#10) | spec/history/archive/SPEC.r8.2.md | SPEC.md | blob |
| `history/vzip-spec-r8` | 9524ce2066b9 | feat(spec): declare format version 0 provisional with specification revision 8 | spec/history/archive/SPEC.r8.md | SPEC.md | blob |
| `history/vzip-spec-r9` | 799e4831a8cb | refactor!: reorganize the repository by component and language, and merge each format's profile and convention (#43) | spec/history/archive/SPEC.r9.md | spec/history/archive/SPEC.r9.md | last change |
| `history/zarrify-revisions` | 0193a0c567f0 | feat(zarrify): reference the source's bytes in every output, in place of the IR mirror (#480) | spec/history/virtualize/REVISIONS.md | spec/history/virtualize/REVISIONS.md | last change |
| `history/zarrify-r1` | 799e4831a8cb | refactor!: reorganize the repository by component and language, and merge each format's profile and convention (#43) | spec/history/virtualize/VIRTUALIZE.r1.md | spec/history/virtualize/VIRTUALIZE.r1.md | last change |
| `history/zarrify-r2` | 799e4831a8cb | refactor!: reorganize the repository by component and language, and merge each format's profile and convention (#43) | spec/history/virtualize/VIRTUALIZE.r2.md | spec/history/virtualize/VIRTUALIZE.r2.md | last change |
| `history/zarrify-r25` | 8b568d827713 | docs(spec): split the archive spec into the reference value type and its ZIP binding (#51) | spec/history/virtualize/VIRTUALIZE.r25.md | spec/virtualize.md | blob |
| `history/zarrify-r26` | 778cd1854c78 | feat(ir)!: move the OME-Zarr store profile onto the Rust IR as a layer on Zarr v2 (VIRTUALIZE revision 26) (#66) | spec/history/virtualize/VIRTUALIZE.r26.md | spec/virtualize.md | blob |
| `history/zarrify-r27` | 07ab50c30248 | refactor!: rename vzip to refkv, move the ZIP binding under refkv.vzip, and split its spec (revision 27) (#69) | spec/history/virtualize/VIRTUALIZE.r27.md | spec/virtualize.md | blob |
| `history/zarrify-r28` | 5b4307322d1f | feat(ir): virtualize MRC2014 files through the Rust IR, as the MRC profile (revision 28) (#83) | spec/history/virtualize/VIRTUALIZE.r28.md | spec/virtualize.md | blob |
| `history/zarrify-r3` | 799e4831a8cb | refactor!: reorganize the repository by component and language, and merge each format's profile and convention (#43) | spec/history/virtualize/VIRTUALIZE.r3.md | spec/history/virtualize/VIRTUALIZE.r3.md | last change |
| `history/zarrify-r4` | 799e4831a8cb | refactor!: reorganize the repository by component and language, and merge each format's profile and convention (#43) | spec/history/virtualize/VIRTUALIZE.r4.md | spec/history/virtualize/VIRTUALIZE.r4.md | last change |
| `history/zarrify-r5` | 799e4831a8cb | refactor!: reorganize the repository by component and language, and merge each format's profile and convention (#43) | spec/history/virtualize/VIRTUALIZE.r5.md | spec/history/virtualize/VIRTUALIZE.r5.md | last change |
| `history/zarrify-r6` | 799e4831a8cb | refactor!: reorganize the repository by component and language, and merge each format's profile and convention (#43) | spec/history/virtualize/VIRTUALIZE.r6.md | spec/history/virtualize/VIRTUALIZE.r6.md | last change |
| `history/zarrify-r7` | 799e4831a8cb | refactor!: reorganize the repository by component and language, and merge each format's profile and convention (#43) | spec/history/virtualize/VIRTUALIZE.r7.md | spec/history/virtualize/VIRTUALIZE.r7.md | last change |
| `history/zarrify-r8` | 799e4831a8cb | refactor!: reorganize the repository by component and language, and merge each format's profile and convention (#43) | spec/history/virtualize/VIRTUALIZE.r8.md | spec/history/virtualize/VIRTUALIZE.r8.md | last change |
| `history/zarrify-r9` | fdfde33d3ddd | feat(virtualize): specify virtualization of TIFF, SVS, NDPI and ND2 in VIRTUALIZE.md (#17) | spec/history/virtualize/VIRTUALIZE.r9.md | VIRTUALIZE.md | blob |
| `history/zarrify-ims-r25` | 91755cf990e5 | docs: link every section reference to its heading (#50) | spec/history/virtualize/ims.r25.md | spec/virtualize/ims.md | blob |
