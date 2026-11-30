Changed 2026-11-22: a frame's form gives no data type in its geometry, only its samples and
channels ([MP3's source model](../../../../design/source-models/mp3.md#elements)): the frame holds coded audio, and what the decoded
samples are stored as (`float32`) is the projection's decision, as it was. The IR mirror of every
file changes; no other output does.
