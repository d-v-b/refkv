"""The stages of zarrifying an input, below `refkv.zarrify` and `refkv.build`, which both run them:
`parse` (an input read and its profile decided, with no output made of it), `options` (the source
and store classes' bases and the layouts an output holds; `profile_classes`, a class per profile),
`read` (an input parsed and kept open, with its IR, as a `Parsed`), `values` (the values an output
is made of), `project` (refkv's own output of a parsed input, as values), `seal` (an output checked
and made a store), `stored` and `convention` (what refkv's own projections build with). A stage
imports neither `refkv.zarrify` nor `refkv.build`."""
