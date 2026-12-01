Changed 2026-11-21: the profile's parser returns its description of the file
([§8.5](../../../../formats/mp4/spec.md#85-the-description)) in place of facts that held which tracks it zarrifies;
the projection decides that, and each track's format, geometry and chunks, from the description, as
refkv's plan of the file, and rejects a file with no track to zarrify there. A sample's form is its
sample entry's type and recipe alone, with no geometry or format, whether or not its track is
zarrified ([MP4's source model](../../../../design/source-models/mp4.md#elements)), so every file's mirror changes.
