Changed 2026-12-07: a video track whose sync samples are more than 1024 samples apart refuses the
input, naming the budget `mp4.max_group` ([§8.2](../spec.md#82-tracks)), and a Motion JPEG track whose
first sample's frame header takes more than 1 MiB of it to read refuses the input, naming the budget
`mp4.jpeg_head` ([§8.1](../spec.md#81-boxes)); each a caller raises
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)), and with it raised the track is read
and zarrified. Either track had been left unzarrified, with the reason `a group of pictures of <n>
samples, more than 1024` or as a sample with no frame header, whatever the caller's limits. No input
within the defaults changes; a profile that reads MP4 files it holds (H5J's channels) refuses its
file past either budget too.
