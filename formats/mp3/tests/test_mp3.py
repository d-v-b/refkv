"""The MP3 IR: the Rust parser and its schema, the projection (formats/mp3/spec.md) and the
`refkv.stream` codec against two decodings on every synthetic file, the references to the file, the
inputs the profile rejects, and the lead-in of each chunk. MP3 has no frozen Python reference:
the codec's own decoder (ffmpeg's float MP3 decoder, through PyAV) run over the whole stream,
and the ffmpeg command line's 16-bit output (run by the fixture generator and stored) are the
readings it is compared with."""

import json

import av
import numpy as np
import paths
import pytest
from ir_helpers import zarrified as shared_zarrified

from refkv import _core
from refkv._narrow import at, integer, mapping, ndarray, string
from refkv.codecs.stream import stream_units

MP3S = sorted(paths.of("mp3").fixtures.glob("*.mp3"))
ACCEPTED = [p for p in MP3S if not p.name.startswith("mp3_reject")]
EXPECTED = paths.of("mp3").fixtures / "expected"
# the array's float samples, scaled to 16 bits and rounded, against the command line's 16-bit
# output, whose rounding differs (about half the samples by one unit): the most a sample may
# differ, and the most the mean may
FFMPEG_MAX, FFMPEG_MEAN = 1, 0.6


def zarrified(path, tmp_path, chunk_frames=None):
    """(the output, the hierarchy's root group, the IR), with at most `chunk_frames` frames a chunk (None: the
    profile's 256); the IR covers the file, which the output references whole (ir_helpers.zarrified)."""
    out, root, ir = shared_zarrified(path, tmp_path, "mp3", chunking=_core.Chunking(chunk_frames=chunk_frames))
    return out, root, ir

def chunk_parts(out, q, data):
    """(the samples its frames keep, [(offset, length), ...]) of chunk q's reference: its
    refkv.stream header (conventions §10
    <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#10-coded-streams>), whose lead-in
    frames have the position -1 and whose own frames are placed one after the other from 0, and
    its ranges of source 0 (formats/mp3/spec.md §8.2
    <https://github.com/d-v-b/refkv/blob/main/formats/mp3/spec.md#82-chunks>), which hold the
    frames the header sizes."""
    lit, *ranges = out.refs[f"samples/c/{q}/0"]
    assert isinstance(lit, bytes)
    assert all(len(r) == 2 for r in ranges)
    frames = b"".join(data[o:o + n] for o, n in ranges)
    units, positions = stream_units(lit + frames)
    assert sum(len(u) for u in units) == sum(length for _, length in ranges)
    own = [p for p in positions if p >= 0]
    lead = len(positions) - len(own)
    assert all(p == -1 for p in positions[:lead])
    assert own[0] == 0
    per = own[1] - own[0] if len(own) > 1 else None
    assert per is None or own == [k * per for k in range(len(own))]
    return (len(own) * per if per else None), ranges


def frames_of(ir):
    """(offset, length) of each audio frame, in file order: the IR's data elements
    (formats/mp3/source-model.md
    <https://github.com/d-v-b/refkv/blob/main/formats/mp3/source-model.md#elements>)."""
    cols = ir.columns()
    kind = np.frombuffer(cols["kind"], np.uint8)
    start, length = np.frombuffer(cols["start"], "<u8"), np.frombuffer(cols["len"], "<u8")
    data = np.flatnonzero(kind == 2)
    return sorted(zip(start[data].tolist(), length[data].tolist(), strict=True))


def audio_frames(path, ir):
    """The audio frames' bytes, in order (the bytes between them left out)."""
    data = path.read_bytes()
    return [data[o:o + n] for o, n in frames_of(ir)]


def sequential(frames: list[bytes], channels: int, sample_rate: int) -> np.ndarray:
    """ffmpeg's float MP3 decoder (through PyAV) decoding the audio frames in one pass, one
    packet a frame, each decoded frame of `channels` channels at `sample_rate`: float32 [samples,
    channels]."""
    ctx = av.CodecContext.create("mp3float", "r")
    assert isinstance(ctx, av.AudioCodecContext)  # the stubs type an unlisted codec's context as the base
    out = []
    for f in [d for p in frames for d in ctx.decode(av.Packet(p))] + ctx.decode(None):
        assert f.layout.nb_channels == channels
        assert f.sample_rate == sample_rate
        a = f.to_ndarray()
        out.append(a.T if f.format.is_planar else a.reshape(f.samples, -1))
    return np.concatenate(out).astype(np.float32)


@pytest.mark.parametrize("path", ACCEPTED, ids=lambda p: p.name)
def test_chunks_decode_as_the_stream_does(path, tmp_path):
    """With 4 frames a chunk (so that every file has several chunks, each with its lead-in),
    the array read through the refkv.stream codec is its decoder's decoding of the audio
    frames in one pass, sample for sample (formats/mp3/spec.md §4.1
    <https://github.com/d-v-b/refkv/blob/main/formats/mp3/spec.md#41-the-array>, §17.2
    <https://github.com/d-v-b/refkv/blob/main/formats/mp3/spec.md#82-chunks>); the root's
    metadata and the summary agree with the array; the output references the file whole."""
    out, root, ir = zarrified(path, tmp_path, chunk_frames=4)
    meta = mapping(at(root.attrs, "refkv_zarrified", "mp3"))
    arr = root.get_array("samples")
    got = ndarray(arr[...])
    frames = frames_of(ir)
    assert len(frames) == meta["frames"]
    assert got.dtype == np.float32
    assert got.shape == (meta["samples"], meta["channels"])
    assert meta["samples"] == integer(meta["frames"]) * integer(meta["samples_per_frame"])
    assert arr.chunks == (4 * integer(meta["samples_per_frame"]), meta["channels"])
    chunks = -(-integer(meta["frames"]) // 4)
    assert out.summary["chunks"] == chunks
    assert out.summary["chunkFrames"] == 4
    assert set(root.attrs) == {"zarr_conventions", "refkv_zarrified"}
    want = sequential(audio_frames(path, ir), integer(meta["channels"]), integer(meta["sample_rate"]))
    assert want.shape == got.shape
    assert np.array_equal(got, want)
    # each chunk keeps its own frames' samples; its ranges are the frames from its lead-in's
    # first to its own last, runs of consecutive frames merged, and the first has no lead-in
    for q in range(chunks):
        a, b = 4 * q, min(4 * q + 4, len(frames))
        keep, ranges = chunk_parts(out, q, path.read_bytes())
        assert keep in (None, (b - a) * integer(meta["samples_per_frame"]))
        assert (keep is not None or b - a == 1)
        first = next(j for j, (o, _) in enumerate(frames) if o == ranges[0][0])
        assert (first == 0) if q == 0 else (first < a)
        assert ranges[-1][0] + ranges[-1][1] == frames[b - 1][0] + frames[b - 1][1]
        assert sum(n for _, n in ranges) == sum(n for _, n in frames[first:b])
        assert all(ranges[k][0] > ranges[k - 1][0] + ranges[k - 1][1] for k in range(1, len(ranges)))
    assert out.data == {}  # no data sources
    doc = json.loads(out.bytes_entries["samples/zarr.json"])
    assert doc["codecs"] == [{"name": "refkv.stream", "configuration": {"format": "mp3"}}]
    assert doc["dimension_names"] == ["time", "channel"]
    assert doc["fill_value"] == 0
    assert doc["data_type"] == "float32"


@pytest.mark.parametrize("path", [p for p in ACCEPTED if (EXPECTED / f"{p.stem}.npy").exists()], ids=lambda p: p.name)
@pytest.mark.parametrize("chunk_frames", [None, 4])
def test_matches_ffmpeg(path, chunk_frames, tmp_path):
    """The array is ffmpeg's decoding of the audio frames (formats/mp3/fixtures/expected, written by
    the generator) within a few units per sample, whole (256 frames a chunk) and in chunks of
    4 frames with their lead-ins."""
    _, root, _ = zarrified(path, tmp_path, chunk_frames)
    got = np.clip(np.rint(ndarray(root.get_array("samples")[...]) * 32768.0), -32768, 32767).astype(np.int32)
    want = np.load(EXPECTED / f"{path.stem}.npy").astype(np.int32)
    assert got.shape == want.shape
    diff = np.abs(got - want)
    assert diff.max() <= FFMPEG_MAX, (diff.max(), diff.mean())
    assert diff.mean() <= FFMPEG_MEAN, (diff.max(), diff.mean())


def test_a_long_stream_has_chunks_of_256_frames(tmp_path):
    """mp3_mpeg25_long.mp3 (333 frames of 576 samples) has two chunks by default; the second's
    lead-in starts before frame 256, and both decode as the stream does."""
    path = paths.of("mp3").fixtures / "mp3_mpeg25_long.mp3"
    out, root, ir = zarrified(path, tmp_path)
    meta = mapping(at(root.attrs, "refkv_zarrified", "mp3"))
    assert integer(meta["frames"]) > 256
    assert out.summary["chunks"] == 2
    arr = root.get_array("samples")
    assert arr.chunks == (256 * 576, 1)
    keep1, ranges1 = chunk_parts(out, 1, path.read_bytes())
    assert keep1 == (integer(meta["frames"]) - 256) * 576
    # frames of 72 bytes hold 59 bytes of main data (72 - 4 - 9): the lead-in is frames 254
    # and 255, and before them the 5 frames (295 bytes) that hold the 255-byte reservoir
    frames = frames_of(ir)
    assert ranges1 == [(frames[249][0], frames[-1][0] + frames[-1][1] - frames[249][0])]
    got = ndarray(arr[...])
    assert np.array_equal(got, sequential(audio_frames(path, ir), 1, integer(meta["sample_rate"])))


# (summary members, root metadata members) each file must have
CASES = {
    "mp3_mpeg1_stereo_cbr": ({"version": "MPEG-1", "sampleRate": 44100, "channels": 2, "bitrate": 128, "info": None,
                              "tags": [], "strayBytes": 0},
                             {"samples_per_frame": 1152, "channel_mode": "joint_stereo", "crc_frames": 0,
                              "bitrate_mode": "constant"}),
    "mp3_mpeg1_mono_vbr": ({"version": "MPEG-1", "channels": 1, "bitrate": "variable", "info": "Xing"},
                           {"bitrate_mode": "variable", "bitrate_kbps": None}),
    "mp3_mpeg2_stereo_crc": ({"version": "MPEG-2", "sampleRate": 22050, "channels": 2}, {"samples_per_frame": 576}),
    "mp3_mpeg2_mono_nores": ({"version": "MPEG-2", "sampleRate": 16000, "bitrate": 32}, {}),
    "mp3_mpeg25_mono_8k": ({"version": "MPEG-2.5", "sampleRate": 8000, "channels": 1, "bitrate": 16},
                           {"samples_per_frame": 576}),
    "mp3_mpeg25_long": ({"version": "MPEG-2.5", "sampleRate": 8000, "bitrate": 8, "chunks": 2}, {}),
    "mp3_mpeg2_mono_16k": ({"frames": 22, "samples": 12672, "duration": 0.792, "tags": []}, {"stray_bytes": 0}),
    "mp3_tags_id3v2_id3v1": ({"tags": ["id3v2", "id3v1"]},
                             {"id3v1": {"title": "A title", "artist": "An artist", "album": "An album", "year": "2021",
                                        "comment": "Some comment", "track": 7, "genre": 0}}),
    "mp3_tags_id3v1_only": ({"tags": ["id3v1"]}, {}),
    "mp3_tags_ape": ({"tags": ["ape"]},
                     {"ape": {"version": 2000, "items": 2, "size": 32 + 32 + 2 * 8 + 6 + 9 + 7 + 10}}),
    "mp3_tags_ape_id3v1": ({"tags": ["id3v1", "ape"]}, {"ape": {"version": 2000, "items": 1, "size": 32 + 8 + 6 + 9}}),
    "mp3_info_lavc": ({"tags": ["id3v2"], "info": "Info"}, {}),
    "mp3_abr_xing": ({"info": "Xing", "bitrate": "variable"}, {}),
    "mp3_id3v2_footer": ({"tags": ["id3v2"]},
                         {"id3v2": [{"version": [4, 0], "flags": 16, "size": 40, "footer": True}]}),
    "mp3_id3v2_twice": ({}, {"id3v2": [{"version": [3, 0], "flags": 0, "size": 16, "footer": False},
                                       {"version": [4, 0], "flags": 0, "size": 24, "footer": False}]}),
    "mp3_id3v2_padding": ({"strayBytes": 64}, {}),
    "mp3_single_frame": ({"frames": 1, "chunks": 1, "samples": 576}, {}),
    "mp3_crc_mixed": ({}, {"crc_frames": 5}),
    "mp3_junk_between_frames": ({"strayBytes": 35 + 100}, {}),
    "mp3_junk_false_sync": ({"strayBytes": 26}, {}),
    "mp3_truncated_last_frame": ({"strayBytes": 72}, {}),
    "mp3_id3v1_after_truncated": ({"strayBytes": 72, "tags": ["id3v1"]}, {}),
}


def test_every_accepted_fixture_has_a_case():
    assert {p.stem for p in ACCEPTED} == set(CASES)


def test_zarrifies_the_synthetic_files(tmp_path):
    """Each file, in chunks of the profile's 256 frames: the summary and the root's metadata; the
    array, float32 of the root's samples and channels, is the decoder's decoding of the audio
    frames in one pass, at the root's sample rate (formats/mp3/spec.md §4.1
    <https://github.com/d-v-b/refkv/blob/main/formats/mp3/spec.md#41-the-array>)."""
    for name, (summary, members) in CASES.items():
        path = paths.of("mp3").fixtures / f"{name}.mp3"
        out, root, ir = zarrified(path, tmp_path)
        assert {**out.summary, **summary} == out.summary, name
        meta = mapping(at(root.attrs, "refkv_zarrified", "mp3"))
        for k, v in members.items():
            assert meta.get(k) == v, (name, k)
        keys = ["version", "layer", "sample_rate", "channels", "channel_mode", "samples_per_frame", "frames", "samples",
                "duration", "bitrate_mode", "bitrate_kbps", "crc_frames"]
        keys += [k for k in ("info", "id3v2", "id3v1", "ape") if k in meta] + ["stray_bytes"]
        assert list(meta) == keys, name
        assert set(root.attrs) == {"zarr_conventions", "refkv_zarrified"}, name
        got = ndarray(root.get_array("samples")[...])
        assert got.dtype == np.float32, name
        assert got.shape == (meta["samples"], meta["channels"]), name
        want = sequential(audio_frames(path, ir), integer(meta["channels"]), integer(meta["sample_rate"]))
        assert np.array_equal(got, want), name


def test_the_info_frame_is_read_and_not_audio(tmp_path):
    """A LAME Xing frame and an ffmpeg Info frame: their fields are the root's `info`, and
    the first audio frame is the frame after them (the first chunk's range starts there)."""
    out, root, _ = zarrified(paths.of("mp3").fixtures / "mp3_abr_xing.mp3", tmp_path)
    info = mapping(at(root.attrs, "refkv_zarrified", "mp3", "info"))
    assert info["tag"] == "Xing"
    assert string(info["encoder"]).startswith("LAME")
    assert info["frames"] == out.summary["frames"]
    assert isinstance(info["delay"], int)
    assert isinstance(info["padding"], int)
    _, ranges = chunk_parts(out, 0, (paths.of("mp3").fixtures / "mp3_abr_xing.mp3").read_bytes())
    assert ranges[0][0] > 0
    assert out.summary["strayBytes"] == 0
    out, root, _ = zarrified(paths.of("mp3").fixtures / "mp3_info_lavc.mp3", tmp_path)
    info = mapping(at(root.attrs, "refkv_zarrified", "mp3", "info"))
    assert info["tag"] == "Info"
    assert string(info["encoder"]).startswith("Lavc")
    assert info["frames"] == out.summary["frames"]
