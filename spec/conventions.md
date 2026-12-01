# refkv's Zarr conventions

This document held the rules every format's convention shared. Each format's document,
`formats/<p>/spec.md`, now states the ones its output follows, for that format alone, in its last part,
**The convention's general rules** ([docs/contributing/format-documents.md](../docs/contributing/format-documents.md) is the
grammar of a document), so that each document reads alone, a tagged one included (d-v-b/refkv#459,
step 2d). What remains here points to where each rule went, so that links to it still lead
somewhere; it states no rule. Its changes are in [changes/conventions/](changes/conventions/).

<!-- profiles:conventions-table -->
The table is rendered from the registry, [formats/](../formats/), when the documentation site is built: see it on [the site](https://d-v-b.github.io/refkv/spec/conventions.html).
<!-- /profiles -->

## 1. Conventions

Each format's convention and its CMO are its document's section 1, **Declaration**, and its version
is stated in the document's header; the rule of versions every convention follows is
[spec/zarrify.md, Profiles](zarrify.md#profiles), **Conventions and versions**.

## 2. Attributes

<!-- profiles:rule-attributes -->
The site lists here each format document that states this section's rules, in its part **The convention's general rules**: see it on [the site](https://d-v-b.github.io/refkv/spec/conventions.html).
<!-- /profiles -->

## 3. Arrays

<!-- profiles:rule-arrays -->
The site lists here each format document that states this section's rules, in its part **The convention's general rules**: see it on [the site](https://d-v-b.github.io/refkv/spec/conventions.html).
<!-- /profiles -->

## 4. Images

<!-- profiles:rule-images -->
The site lists here each format document that states this section's rules, in its part **The convention's general rules**: see it on [the site](https://d-v-b.github.io/refkv/spec/conventions.html).
<!-- /profiles -->

## 5. Units

<!-- profiles:rule-units -->
The site lists here each format document that states this section's rules, in its part **The convention's general rules**: see it on [the site](https://d-v-b.github.io/refkv/spec/conventions.html).
<!-- /profiles -->

## 6. Source metadata as JSON

<!-- profiles:rule-source-metadata-as-json -->
The site lists here each format document that states this section's rules, in its part **The convention's general rules**: see it on [the site](https://d-v-b.github.io/refkv/spec/conventions.html).
<!-- /profiles -->

## 7. Source values as arrays

<!-- profiles:rule-source-values-as-arrays -->
The site lists here each format document that states this section's rules, in its part **The convention's general rules**: see it on [the site](https://d-v-b.github.io/refkv/spec/conventions.html).
<!-- /profiles -->

## 8. The source's bytes

<!-- profiles:rule-the-sources-bytes -->
The site lists here each format document that states this section's rules, in its part **The convention's general rules**: see it on [the site](https://d-v-b.github.io/refkv/spec/conventions.html).
<!-- /profiles -->

## 9. Dataset layouts

<!-- profiles:rule-dataset-layouts -->
The site lists here each format document that states this section's rules, in its part **The convention's general rules**: see it on [the site](https://d-v-b.github.io/refkv/spec/conventions.html).
<!-- /profiles -->

## 10. Coded streams

<!-- profiles:rule-coded-streams -->
The site lists here each format document that states this section's rules, in its part **The convention's general rules**: see it on [the site](https://d-v-b.github.io/refkv/spec/conventions.html).
<!-- /profiles -->

## 11. Format documents

The grammar of a format's document is [docs/contributing/format-documents.md](../docs/contributing/format-documents.md).

### 11.1 Parts

[docs/contributing/format-documents.md §1](../docs/contributing/format-documents.md#1-parts).

### 11.2 Declaration

[docs/contributing/format-documents.md §2](../docs/contributing/format-documents.md#2-declaration).

### 11.3 The source's bytes

[docs/contributing/format-documents.md §3](../docs/contributing/format-documents.md#3-the-sources-bytes).

### 11.4 Equivalence

[docs/contributing/format-documents.md §4](../docs/contributing/format-documents.md#4-equivalence).

### 11.5 Layout tables

[docs/contributing/format-documents.md §5](../docs/contributing/format-documents.md#5-layout-tables).

## 12. GRIB messages

The codec `refkv.grib` is GRIB's own: [grib §3.4](../formats/grib/spec.md#34-the-codec-refkvgrib).

## The shared types

Each type every convention may use is stated, under its name, in each document that uses it, in
the section listed (a document's own links to it name it by its anchor, `#type-<name>`):

<!-- profiles:shared-types -->
The site lists here each shared type under its old anchor, with the documents that state it: see it on [the site](https://d-v-b.github.io/refkv/spec/conventions.html#the-shared-types).
<!-- /profiles -->

<a id="type-stream"></a>**a stream**: no format's output uses this form now.

<a id="type-family"></a>**a family of byte values**: no format's output uses this form now.

