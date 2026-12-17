Changed 2026-12-07: in the directory form, a plain run reads only the product and tile metadata of
the XML documents, which the description needs, and a run that describes the stored arrays in
full reads every other XML document whole; where every run read those of at most 65536 bytes
(`safe.max_held_xml`, removed) and no larger one. The IR holds each document read, whatever its
size ([§8.2](../spec.md#82-objects-and-reading)). The summary's `heldXml` of a plain
run counts the product and tile metadata alone, its `otherObjects` the other XML documents, and
its `reads` and `elements` drop by the documents it no longer reads; the output still references
every document whole.
