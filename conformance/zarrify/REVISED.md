# Fixtures a profile changed after the freeze

A format's `formats/<format>/conformance/revised.txt` (tools/paths.py's `revised`) names, by file
or store name, the fixtures of `formats/<format>/fixtures/` whose layout or verdict their profile
changed after the frozen reference ([`conformance/zarrify/reference`](reference)) froze, which it
does not give.

- [`compare.py`](../../tools/compare.py) compares their outputs, and those of their mutants
  ([`mutate.py`](../../tools/mutate.py)), `py` with `web` alone.
- The tests that compare the frozen profiles with the Rust core
  (`python/tests/ir/ir_helpers.py`, `js/test/ir/ir.test.ts`) leave them out.

Each list is in its format's home, so that PRs on different formats do not touch the same file:

- `#` comment lines at its top, saying why: what the profile changed, and what the frozen reference
  does instead, with a link to the section.
- One name per line, sorted by `LC_ALL=C sort`. `tools/test_revised.py` checks the order, and
  that each name is in `formats/<format>/fixtures/`.

Python reads the list with `tools/revised_fixtures.py`, and the Node tests with
`js/test/revised.ts`. A name is unique across the formats, so both give one set.
