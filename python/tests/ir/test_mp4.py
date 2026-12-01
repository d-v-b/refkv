"""The MP4 IR: the Rust parser and its schema, the projection (spec/zarrify/mp4.md) and the
`refkv.stream` codec against ffmpeg's decoding of every synthetic file, the references to the file, the
tracks the profile does not zarrify, and the inputs it rejects. MP4 has no frozen Python
reference: ffmpeg's demuxer and decoders (through PyAV), which read the file's tables
themselves, are the reader it is compared with."""

import json

import av
import numpy as np
import paths
import pytest
from imagecodecs import jpeg_decode
from ir_helpers import zarrified as shared_zarrified
from zarr.core.metadata import ArrayV3Metadata

from refkv import _core
from refkv._narrow import at, integer, mapping, ndarray, sequence, string
from refkv.codecs import stream
from refkv.codecs.stream import Planes, Shared, StreamCodec, stream_units

FILES = sorted(p for p in paths.of("mp4").fixtures.iterdir() if p.suffix in (".mp4", ".mov"))
ACCEPTED = [p for p in FILES if "reject" not in p.name]
# AAC with noise substitution: a chunk decodes its noise from a generator of its own
# (spec/zarrify/mp4.md §4.2
# <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mp4.md#42-audio-tracks>)
NOISE = {"mp4_aac_pns.mp4", "mp4_he_aac.mp4", "mp4_he_aac_v2.mp4", "mp4_he_aac_hierarchical.mp4",
         "mp4_he_aac_v2_hierarchical.mp4", "mp4_he_aac_h264.mp4", "mp4_he_aac_v2_long.mp4"}
# A trun box of negative composition offsets: ffmpeg's demuxer adds the largest of them to every
# time (its dts_shift), where a sample's presentation time is its decode time plus its offset
SHIFTED = {"mp4_frag_dash.mp4"}


def zarrified(path, tmp_path, chunk_frames=None):
    """(the output, the hierarchy's root group), with at most `chunk_frames` frames a chunk (None: the
    profile's 256); the IR covers the file, which the output references whole (ir_helpers.zarrified)."""
    out, root, _ir = shared_zarrified(path, tmp_path, "mp4", chunking=_core.Chunking(chunk_frames=chunk_frames))
    return out, root

def decoded(path, index):
    """ffmpeg's demuxer's packets of stream `index`, decoded in one pass by a decoder that is
    given them alone (no edit list, no priming trimmed): (kind, frames, packets' presentation
    times)."""
    c = av.open(str(path))
    s = c.streams[index]
    ctx = av.CodecContext.create(s.codec_context.name, "r")
    ctx.extradata = s.codec_context.extradata
    packets = [p for p in c.demux(s) if p.size]
    frames = []
    for k, p in enumerate(packets):
        q = av.Packet(bytes(p))
        q.pts = k
        frames += ctx.decode(q)
    frames += ctx.decode(None)
    return s.type, frames, sorted(p.pts for p in packets)


def jpeg_samples(path, index):
    """The samples of Motion JPEG stream `index`, by ffmpeg's demuxer, in presentation order: (their
    bytes, their times)."""
    c = av.open(str(path))
    packets = sorted((p for p in c.demux(c.streams[index]) if p.size), key=lambda p: p.pts)
    return [bytes(p) for p in packets], [p.pts for p in packets]


def pcm(path, index):
    """ffmpeg's decoding of the PCM stream `index`, [frames, channels] of the stream's samples:
    ffmpeg's decoder gives 8-bit signed ones as unsigned, 128 more."""
    c = av.open(str(path))
    s = c.streams[index]
    a = np.concatenate([f.to_ndarray().T if f.format.is_planar else f.to_ndarray().reshape(f.samples, -1)
                        for f in c.decode(s)])
    return (a.astype(np.int16) - 128).astype(np.int8) if s.codec_context.name == "pcm_s8" else a


def plane(f, k):
    """Plane `k` of a decoded picture: uint8 for 8 bits a sample, uint16 for more."""
    p = f.planes[k]
    dtype = np.dtype("<u2") if f.format.name.endswith(("10le", "12le")) else np.dtype(np.uint8)
    return np.frombuffer(p, dtype).reshape(p.height, p.line_size // dtype.itemsize)[:, :p.width]


def samples(frames):
    return np.concatenate([f.to_ndarray().T if f.format.is_planar else f.to_ndarray().reshape(f.samples, -1)
                           for f in frames]).astype(np.float32)


@pytest.mark.parametrize("chunk_frames", [None, 7])
@pytest.mark.parametrize("path", ACCEPTED, ids=lambda p: p.name)
def test_tracks_are_ffmpegs_decoding(path, chunk_frames, tmp_path):
    """Every zarrified track is ffmpeg's decoding of its samples, value for value: a video
    track's Y, U and V planes and its presentation times, an audio track's samples (spec/zarrify/mp4.md
    §4 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mp4.md#4-the-layout>), with chunks of
    the profile's size and of 7 frames (so that every track has several chunks, each with its
    lead-in); the output references the file whole."""
    out, root = zarrified(path, tmp_path, chunk_frames)
    tracks = [mapping(t) for t in sequence(at(root.attrs, "refkv_zarrified", "mp4", "tracks"))]
    assert set(root.attrs) == {"zarr_conventions", "refkv_zarrified"}
    paths = [t["path"] for t in tracks if t["path"]]
    assert paths == [at(t, "path") for t in sequence(out.summary["tracks"])]
    assert paths
    for track in tracks:
        if track["path"] is None:
            continue
        g = root.get_group(string(track["path"]))
        tm = mapping(at(g.attrs, "refkv_zarrified", "mp4"))
        assert tm["id"] == track["id"]
        assert tm["format"] in ("h264", "hevc", "av1", "vp9", "mjpeg", "aac", "mp3", "pcm")
        if tm["format"] == "pcm":
            want = pcm(path, integer(track["id"]) - 1)
            got = ndarray(g.get_array("samples")[...])
            assert got.shape == want.shape
            assert got.dtype == want.dtype.newbyteorder("=")
            assert np.array_equal(got, want)
            assert tm["samples"] == tm["frames"] == len(got)
            assert tm["samples_per_frame"] == 1
            continue
        kind, frames, pts = decoded(path, integer(track["id"]) - 1)
        if tm["format"] == "mjpeg":
            streams, times = jpeg_samples(path, integer(track["id"]) - 1)
            got = ndarray(g.get_array("pictures")[...])
            assert got.dtype == np.uint8
            assert tm["frames"] == len(streams) == len(frames)
            assert np.array_equal(got, np.stack([jpeg_decode(b) for b in streams]))
            # the decoder's RGB is that of ffmpeg's conversion, near enough to be the same picture
            gray = tm["channels"] == 1
            rgb = np.stack([f.to_ndarray(format="gray" if gray else "rgb24") for f in frames])
            assert np.mean(np.abs(got.astype(np.int16) - rgb)) < 8
            assert ndarray(g.get_array("time")[...]).tolist() == times
            meta = g.get_array("pictures").metadata
            assert isinstance(meta, ArrayV3Metadata)
            assert meta.dimension_names == (("time", "y", "x") if gray else ("time", "y", "x", "c"))
            doc = json.loads(out.bytes_entries[f"{track['path']}/pictures/zarr.json"])
            assert doc["chunk_grid"]["configuration"]["chunk_shape"][0] == 1
        elif kind == "video":
            assert tm["frames"] == len(frames)
            assert tm["width"] == frames[0].width
            fmt = frames[0].format.name
            gray = fmt.startswith("gray")
            assert tm["chroma"] == ("4:0:0" if gray else "4:2:2" if "422" in fmt else "4:2:0")
            assert tm["bit_depth"] == {"10le": 10, "12le": 12}.get(fmt[-4:], 8)
            # a 4:0:0 picture has its Y plane alone
            assert set(g.array_keys()) == ({"y", "time"} if gray else {"y", "u", "v", "time"})
            for k, p in enumerate("y" if gray else "yuv"):
                want = np.stack([plane(f, k) for f in frames])
                got = ndarray(g.get_array(p)[...])
                assert got.dtype == (np.uint8 if tm["bit_depth"] == 8 else np.uint16), p
                assert got.shape == want.shape, p
                assert np.array_equal(got, want), p
            # the media timeline's times: ffmpeg's demuxer applies the edit list, which the
            # layout records and does not apply
            times = (integer(at(e, "media_time")) for e in sequence(tm["edits"]))
            shift = next((t for t in times if t >= 0), 0)
            got = ndarray(g.get_array("time")[...]).tolist()
            assert got == [t + (got[0] - pts[0] if path.name in SHIFTED else shift) for t in pts]
            meta = g.get_array("y").metadata
            assert isinstance(meta, ArrayV3Metadata)
            assert meta.dimension_names == ("time", "y", "x")
        else:
            want = samples(frames)
            got = ndarray(g.get_array("samples")[...])
            assert got.dtype == np.float32
            assert got.shape == want.shape
            assert tm["samples"] == len(got) == integer(tm["frames"]) * integer(tm["samples_per_frame"])
            if path.name in NOISE and chunk_frames is not None:
                # the noise bands differ; the signal's level does not
                assert abs(np.sqrt(np.mean(got ** 2)) - np.sqrt(np.mean(want ** 2))) < 0.1 * np.sqrt(np.mean(want ** 2))
            else:
                assert np.array_equal(got, want)
    assert out.data == {}  # no data sources


def chunk_units(out, key, data):
    """The frames of the chunk `key` and their positions (conventions §10
    <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#10-coded-streams>)."""
    lit, *ranges = out.refs[key]
    return stream_units(lit + b"".join(data[o:o + n] for o, n in ranges))


def test_video_chunks_start_at_keyframes(tmp_path):
    """Video chunks are runs of whole groups of pictures, a group longer than a chunk split
    (spec/zarrify/mp4.md §4.1
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mp4.md#41-video-tracks>):
    mp4_h264_long.mp4 (400 pictures of 32 x 32 in groups of 50) has chunks of 250 and 150
    pictures, a regular grid, each starting at a keyframe with no lead-in.
    mp4_h264_irregular_groups.mp4 (60 pictures, groups starting at 0, 7, 9, 23 and 40) in
    chunks of at most 7 has a rectilinear grid; a chunk that starts at a keyframe has no
    lead-in, and one inside a group decodes from its keyframe (§8.3
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mp4.md#83-chunks>)."""
    path = paths.of("mp4").fixtures / "mp4_h264_long.mp4"
    out, root = zarrified(path, tmp_path)
    assert root.get_array("tracks/1/y").chunks == (250, 32, 32)
    _units, positions = chunk_units(out, "tracks/1/y/c/1/0/0", path.read_bytes())
    assert sorted(positions) == list(range(150))
    assert out.refs["tracks/1/u/c/1/0/0"] == out.refs["tracks/1/y/c/1/0/0"] == out.refs["tracks/1/v/c/1/0/0"]
    codecs = json.loads(out.bytes_entries["tracks/1/u/zarr.json"])["codecs"]
    assert codecs[0]["name"] == "refkv.stream"
    assert codecs[0]["configuration"]["plane"] == "u"
    assert codecs[0]["configuration"]["format"] == "h264"
    assert codecs[0]["configuration"]["setup"]

    path = paths.of("mp4").fixtures / "mp4_h264_irregular_groups.mp4"
    out, root = zarrified(path, tmp_path, chunk_frames=7)
    grid = json.loads(out.bytes_entries["tracks/1/y/zarr.json"])["chunk_grid"]
    assert grid == {"name": "rectilinear", "configuration": {"kind": "inline",
                                                             "chunk_shapes": [[7, 2, [7, 4], 3, [7, 2], 6], 48, 64]}}
    u_grid = json.loads(out.bytes_entries["tracks/1/u/zarr.json"])["chunk_grid"]
    assert u_grid["configuration"]["chunk_shapes"][1:] == [24, 32]
    data = path.read_bytes()
    starts = [0, 7, 9, 16, 23, 30, 37, 40, 47, 54]
    for q, (a, b) in enumerate(zip(starts, [*starts[1:], 60], strict=True)):
        _units, positions = chunk_units(out, f"tracks/1/y/c/{q}/0/0", data)
        assert sorted(p for p in positions if p >= 0) == list(range(b - a)), q
        if a in (0, 7, 9, 23, 40):
            # the keyframe first (a P-frame its last B-frames need is decoded and dropped after them)
            assert positions[0] == 0, q
        else:
            # every picture back to the keyframe decoded and dropped: 9 to 15 for 16, 23 to 29 for 30
            assert positions[0] == -1, q
            assert sum(p < 0 for p in positions) >= a - max(k for k in (0, 7, 9, 23, 40) if k <= a), q
    assert at(out.summary, "tracks", 0, "chunks") == 10


def test_an_open_group_s_leading_pictures_decode_from_the_group_before(tmp_path):
    """mp4_h264_open_gop.mp4 (40 pictures, x264's open groups of 12: each keyframe after the
    first a non-IDR I picture, followed in decode order by two B-frames presented before it that
    reference the group before) in chunks of at most 11: chunk 1 is picture 11 alone, a leading
    picture of the keyframe presented at 12, so it decodes from the keyframe before, at 0
    (spec/zarrify/mp4.md §8.3
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mp4.md#83-chunks>); every picture is
    ffmpeg's."""
    path = paths.of("mp4").fixtures / "mp4_h264_open_gop.mp4"
    out, root = zarrified(path, tmp_path, 11)
    grid = json.loads(out.bytes_entries["tracks/1/y/zarr.json"])["chunk_grid"]
    assert grid["configuration"]["chunk_shapes"][0][:2] == [11, 1]
    units, positions = chunk_units(out, "tracks/1/y/c/1/0/0", path.read_bytes())
    assert positions[0] == -1
    assert sorted(p for p in positions if p >= 0) == [0]
    assert len(units) > 12  # the group before, the keyframe, and the leading picture
    _kind, frames, _ = decoded(path, 0)
    track = root.get_group("tracks/1")
    for k, p in enumerate("yuv"):
        assert np.array_equal(ndarray(track.get_array(p)[...]), np.stack([plane(f, k) for f in frames])), p


def test_hevc_leading_pictures_decode_from_the_irap_picture_before(tmp_path):
    """mp4_hevc_open_gop.mp4 (40 pictures, x265's open groups of 12: each sync sample after the
    first a CRA picture, followed in decode order by RASL pictures presented before it, which
    reference the group before) in chunks of at most 11: chunk 3 is picture 23 alone, a RASL
    picture of the CRA picture presented at 24, so it decodes from the CRA picture before, at
    decode index 12 (spec/zarrify/mp4.md §8.3
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mp4.md#83-chunks>), and chunk 4 decodes
    from the CRA picture at 24, whose RASL pictures the decoder skips; mp4_hevc_radl.mp4's RADL
    pictures, which the profile cannot tell from RASL pictures without reading the samples, lead
    in the same way. Every picture is ffmpeg's."""
    path = paths.of("mp4").fixtures / "mp4_hevc_open_gop.mp4"
    out, root = zarrified(path, tmp_path, 11)
    grid = json.loads(out.bytes_entries["tracks/1/y/zarr.json"])["chunk_grid"]
    assert grid["configuration"]["chunk_shapes"][0] == [11, 1, 11, 1, 11, 5]
    data = path.read_bytes()
    units, positions = chunk_units(out, "tracks/1/y/c/3/0/0", data)
    assert len(units) == 12  # decode indexes 12 to 23
    assert positions == [-1] * 11 + [0]
    _units, positions = chunk_units(out, "tracks/1/y/c/4/0/0", data)
    assert positions[:3] == [0, -1, -1]  # the CRA picture, then its RASL pictures, dropped
    path = paths.of("mp4").fixtures / "mp4_hevc_radl.mp4"
    out, root = zarrified(path, tmp_path, 9)
    # picture 9, a RADL picture of the IDR picture presented at 10 (decode index 8), is in chunk 1
    _units, positions = chunk_units(out, "tracks/1/y/c/1/0/0", path.read_bytes())
    assert positions[0] == -1
    assert len(positions) == 10  # from the IDR picture at decode index 0
    for name in ("mp4_hevc_open_gop.mp4", "mp4_hevc_radl.mp4"):
        path = paths.of("mp4").fixtures / name
        _out, root = zarrified(path, tmp_path, 11)
        _kind, frames, _ = decoded(path, 0)
        track = root.get_group("tracks/1")
        for k, p in enumerate("yuv"):
            assert np.array_equal(ndarray(track.get_array(p)[...]), np.stack([plane(f, k) for f in frames])), (name, p)


def test_a_video_chunk_s_planes_decode_once(tmp_path, monkeypatch):
    """Reading a chunk's Y, U and V decodes it once: the codec keeps the planes not asked for
    (refkv.codecs.stream); and the lead-in's pictures are dropped as the decoder gives
    them, never converted."""
    calls = []
    decode = stream.decode_chunk
    monkeypatch.setattr(stream, "decode_chunk", lambda *a: calls.append(1) or decode(*a))
    monkeypatch.setattr(stream, "SHARED", Shared(1 << 26))
    path = paths.of("mp4").fixtures / "mp4_h264_irregular_groups.mp4"
    out, root = zarrified(path, tmp_path, chunk_frames=7)
    _kind, frames, _ = decoded(path, 0)
    track = root.get_group("tracks/1")
    for k, p in enumerate("yuv"):
        assert np.array_equal(ndarray(track.get_array(p)[16:23]), np.stack([plane(f, k) for f in frames[16:23]])), p
    assert len(calls) == 1
    # the chunk of pictures 16 to 22 leads in from the keyframe at 9
    units, positions = chunk_units(out, "tracks/1/y/c/3/0/0", path.read_bytes())
    meta = root.get_array("tracks/1/y").metadata
    assert isinstance(meta, ArrayV3Metadata)
    first = meta.codecs[0]
    assert isinstance(first, StreamCodec)
    codec = StreamCodec(format="h264", setup=first.setup, plane="y")
    given = list(stream._h264_frames(codec, units, positions))
    assert sorted(integer(k) for k, v in given if not v) == [k for k, p in enumerate(positions) if p < 0] != []


def test_the_codec_keeps_each_plane_once_within_its_limit():
    """The planes a decoding gave and no one asked for are kept until asked for, once each,
    the oldest dropped past the limit, and a chunk's planes larger than the limit not kept."""
    shared = Shared(300)
    runs = []
    # chunk keys, as the codec's: (setup, data, frames)
    a, b, c = ((name, b"", 1) for name in "abc")

    def decode(n):
        def run() -> Planes:
            runs.append(n)
            return {p: np.zeros(n, np.uint8) for p in "yuv"}
        return run

    assert shared.take(a, "y", decode(100)).nbytes == 100
    assert set(shared.kept[a]) == {"u", "v"}
    shared.take(a, "u", decode(100))
    shared.take(a, "v", decode(100))
    assert runs == [100]
    assert a not in shared.kept
    shared.take(a, "v", decode(100))  # given once: decoded again
    assert runs == [100, 100]
    shared.take(b, "y", decode(100))  # past 300 bytes: a's planes dropped
    assert list(shared.kept) == [b]
    shared.take(c, "y", decode(200))  # 400 bytes: not kept
    assert list(shared.kept) == [b]


# (file, the tracks it zarrifies, each other track's ID and the start of its reason)
TRACKS = [
    ("mp4_hevc_aac.mp4", ["tracks/1", "tracks/2"], {}),
    ("mov_hevc_main10_aac.mov", ["tracks/1", "tracks/2"], {}),
    ("mp4_hevc_422_aac.mp4", ["tracks/1", "tracks/2"], {}),
    ("mp4_h264_10bit_aac.mp4", ["tracks/1", "tracks/2"], {}),
    ("mp4_av1_aac.mp4", ["tracks/1", "tracks/2"], {}),
    ("mp4_vp9_aac.mp4", ["tracks/1", "tracks/2"], {}),
    ("mp4_hevc_444_aac.mp4", ["tracks/2"], {1: "HEVC with chroma format 3 and bit depth 8 is not supported"}),
    ("mp4_h264_422_aac.mp4", ["tracks/2"], {1: "H.264 with chroma format 2 and bit depth 8 is not supported"}),
    ("mp4_vp9_444_aac.mp4", ["tracks/2"], {1: "VP9 with chroma format 3 and bit depth 8 is not supported"}),
    ("mp4_h264_aac.mp4", ["tracks/1", "tracks/2"], {}),
    ("mov_h264_aac.mov", ["tracks/1", "tracks/2"], {}),
    ("mov_h264_negative_ctts_aac.mov", ["tracks/1", "tracks/2"], {}),
    ("mp4_h264_two_tracks.mp4", ["tracks/1", "tracks/2"], {}),
    ("edge_mp4_duplicate_track_id.mp4", ["tracks/1"], {1: "its track ID 1 is an earlier zarrified track's"}),
    ("mov_pcm_s16le_h264.mov", ["tracks/1", "tracks/2"], {}),
    ("mov_h264_pcm_s24.mov", ["tracks/1"], {2: "24-bit PCM is not supported"}),
    ("mov_h264_pcm_odd_size.mov", ["tracks/1"], {2: "PCM samples of 3 bytes, not a whole number of 2-byte frames"}),
    ("mov_h264_lpcm_not_interleaved.mov", ["tracks/1"], {2: "PCM whose channels are not interleaved is not supported"}),
    ("mp4_frag_h264_aac.mp4", ["tracks/1", "tracks/2"], {}),
    ("mp4_frag_hevc_moof_base.mp4", ["tracks/1", "tracks/2"], {}),
    ("mp4_frag_aac.mp4", ["tracks/1"], {}),
    ("mp4_he_aac_h264.mp4", ["tracks/1", "tracks/2"], {}),
    ("mp4_he_aac_low_sbr_h264.mp4", ["tracks/1"], {2: "HE-AAC of SBR at 48000 Hz over a core at 22050 Hz"}),
    ("mp4_aac_ssr_h264.mp4", ["tracks/1"], {2: "AAC object type 3 is not supported"}),
    ("mov_mjpeg.mov", ["tracks/1"], {}),
    ("mp4_mjpeg_aac.mp4", ["tracks/1", "tracks/2"], {}),
    ("mov_mjpb_aac.mov", ["tracks/2"], {1: "mjpb video is not supported"}),
    ("mov_mjpeg_fields_aac.mov", ["tracks/2"], {1: "JPEG pictures of 64x48 in a sample entry of 64x96"}),
    ("mov_mjpeg_12bit_aac.mov", ["tracks/2"], {1: "JPEG of marker 0xC0 and 12 bits is not supported"}),
    ("mov_mjpeg_no_header_aac.mov", ["tracks/2"], {1: "a first sample without a JPEG frame header"}),
    ("mp4_frag_pcm_h264.mp4", ["tracks/1", "tracks/2"], {}),
    ("mov_frag_pcm_s32be.mov", ["tracks/1"], {}),
]


def test_records_the_tracks_it_does_not_zarrify(tmp_path):
    for name, projected, reasons in TRACKS:
        out, root = zarrified(paths.of("mp4").fixtures / name, tmp_path)
        tracks = [mapping(t) for t in sequence(at(root.attrs, "refkv_zarrified", "mp4", "tracks"))]
        assert [t["path"] for t in tracks if t["path"]] == projected, name
        assert {t["id"]: string(t["reason"])[:len(reasons[integer(t["id"])])]
                for t in tracks if t["reason"]} == reasons, name
        assert {at(s, "id") for s in sequence(out.summary["skipped"])} == set(reasons), name


def test_reads_the_movie_and_track_metadata(tmp_path):
    """The brands, the timescales, the edit list (recorded, not applied) and a VFR track's
    presentation times (spec/zarrify/mp4.md §5
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mp4.md#5-source-metadata>)."""
    _out, root = zarrified(paths.of("mp4").fixtures / "mp4_h264_bframes.mp4", tmp_path)
    meta = mapping(at(root.attrs, "refkv_zarrified", "mp4"))
    assert at(meta, "brand", "major") == "isom"
    assert "mp41" in sequence(at(meta, "brand", "compatible"))
    track = mapping(at(root["tracks/1"].attrs, "refkv_zarrified", "mp4"))
    assert track["edits"]
    assert integer(at(track, "edits", 0, "media_time")) > 0  # B-frames: the composition delay
    assert track["sync_samples"] == 3
    assert track["chunk_frames"] == 256
    assert track["format"] == "h264"
    assert (track["profile"], track["bit_depth"]) == (100, 8)
    # an iPhone's HDR video, as x265 codes it: QuickTime's brand, hvc1, Main 10
    out, root = zarrified(paths.of("mp4").fixtures / "mov_hevc_main10_aac.mov", tmp_path)
    assert at(root.attrs, "refkv_zarrified", "mp4", "brand", "major") == "qt  "
    track = mapping(at(root["tracks/1"].attrs, "refkv_zarrified", "mp4"))
    assert (track["codec"], track["format"], track["profile"], track["bit_depth"]) == ("hvc1", "hevc", 2, 10)
    config = json.loads(out.bytes_entries["tracks/1/y/zarr.json"])
    assert config["data_type"] == "uint16"
    assert config["codecs"][0]["configuration"]["format"] == "hevc"
    _, root = zarrified(paths.of("mp4").fixtures / "mp4_h264_vfr.mp4", tmp_path)
    times = ndarray(root.get_array("tracks/1/time")[...])
    assert at(root["tracks/1"].attrs, "refkv_zarrified", "mp4", "timescale") == 1000
    assert len(set(np.diff(times).tolist())) > 1  # the steps differ


def test_a_pcm_track_is_the_file_s_bytes(tmp_path):
    """A PCM track's chunks are its samples' own bytes through the `bytes` codec, a range per run of
    them in the file (spec/zarrify/mp4.md §4.2
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mp4.md#42-audio-tracks>), beside video
    the chunks' ranges split where the video is; with 7168 frames a chunk (7 x 1024), the short
    last chunk of the 8000 frames is the `rectilinear` grid's. Each sample entry's data type and
    byte order is its own; QuickTime's sample size of 1 reads as one frame."""
    # (file, data type, the bytes codec's byte order, channels)
    cases = [
        ("mov_pcm_s16le_h264.mov", "int16", "little", 1),
        ("mov_pcm_s16be_stereo.mov", "int16", "big", 2),
        ("mov_pcm_u8.mov", "uint8", None, 1),
        ("mov_pcm_s8.mov", "int8", None, 1),
        ("mov_pcm_s32le.mov", "int32", "little", 2),
        ("mov_pcm_s32be.mov", "int32", "big", 1),
        ("mov_pcm_f32le.mov", "float32", "little", 1),
        ("mov_pcm_f64be.mov", "float64", "big", 1),
        ("mov_pcm_96k_lpcm.mov", "int16", "little", 2),
        ("mp4_pcm_s16le.mp4", "int16", "little", 1),
        ("mp4_pcm_f32be.mp4", "float32", "big", 2),
        ("mov_pcm_sample_size_1.mov", "int16", "little", 1),
        ("mp4_frag_pcm_h264.mp4", "int16", "little", 1),
        ("mov_frag_pcm_s32be.mov", "int32", "big", 1),
    ]
    for name, data_type, endian, channels in cases:
        out, root = zarrified(paths.of("mp4").fixtures / name, tmp_path, 7)
        tracks = sequence(at(root.attrs, "refkv_zarrified", "mp4", "tracks"))
        track = next(t for t in tracks if at(t, "handler") == "soun")
        path = string(at(track, "path"))
        doc = json.loads(out.bytes_entries[f"{path}/samples/zarr.json"])
        assert doc["data_type"] == data_type, name
        assert doc["shape"][1] == channels, name
        want = {"name": "bytes", "configuration": {"endian": endian}} if endian else {"name": "bytes"}
        assert doc["codecs"] == [want], name
        assert doc["dimension_names"] == ["time", "channel"], name
        frames = doc["shape"][0]
        if frames % 7168:
            shapes = doc["chunk_grid"]["configuration"]["chunk_shapes"]
            assert shapes == [[[7168, frames // 7168], frames % 7168], channels], name
        tm = mapping(at(root[path].attrs, "refkv_zarrified", "mp4"))
        assert tm["chunk_frames"] == 7168, name
    out, _root = zarrified(paths.of("mp4").fixtures / "mov_pcm_s16le_h264.mov", tmp_path)
    parts = out.refs["tracks/2/samples/c/0/0"]
    assert len(parts) > 1, "the video between the audio's chunks"
    assert sum(p[1] for p in parts if isinstance(p, tuple) and len(p) == 2) == 8000 * 2
    meta = json.loads(out.bytes_entries["tracks/2/samples/zarr.json"])
    assert meta["chunk_grid"]["configuration"]["chunk_shape"] == [8000, 1]
    # a version 2 sound description's rate and channels are its own fields
    _, root = zarrified(paths.of("mp4").fixtures / "mov_pcm_96k_lpcm.mov", tmp_path)
    tm = mapping(at(root["tracks/1"].attrs, "refkv_zarrified", "mp4"))
    assert (tm["sample_rate"], tm["channels"], tm["codec"], tm["format"]) == (96000, 2, "lpcm", "pcm")


def test_an_he_aac_track_is_twice_its_core(tmp_path):
    """An HE-AAC track's rate and frames are SBR's, by either signaling in its AudioSpecificConfig,
    and HE-AAC v2's channels are parametric stereo's, of a mono core (spec/zarrify/mp4.md §8.2
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mp4.md#82-tracks>)."""
    for name in ("mp4_he_aac.mp4", "mp4_he_aac_v2.mp4", "mp4_he_aac_hierarchical.mp4",
                 "mp4_he_aac_v2_hierarchical.mp4"):
        _out, root = zarrified(paths.of("mp4").fixtures / name, tmp_path)
        track = mapping(at(root["tracks/1"].attrs, "refkv_zarrified", "mp4"))
        assert (track["format"], track["sample_rate"], track["channels"], track["samples_per_frame"]) == (
            "aac", 44100, 2, 2048), name


def test_an_he_aac_chunk_s_lead_in_reaches_its_headers(tmp_path):
    """A chunk of 7 frames of HE-AAC v2 decodes from 64 frames before it, past parametric stereo's
    headers (spec/zarrify/mp4.md §8.3
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mp4.md#83-chunks>): a tone's chunks are
    the whole stream's, but for the error SBR's filter banks leave, some 70 dB below it."""
    path = paths.of("mp4").fixtures / "mp4_he_aac_v2_long.mp4"
    _kind, frames, _pts = decoded(path, 0)
    want = samples(frames)
    _, root = zarrified(path, tmp_path, 7)
    got = ndarray(root.get_array("tracks/1/samples")[...])
    # past the first chunks, whose lead-in the stream's start cuts short and the encoder's priming
    start = 2048 * 70
    error = np.sqrt(np.mean((got[start:] - want[start:]) ** 2))
    assert 20 * np.log10(np.sqrt(np.mean(want[start:] ** 2)) / error) > 60


def test_reads_a_fragmented_file_s_tracks(tmp_path):
    """A fragmented file's samples are its tables' and its track fragments', in the file's order
    (spec/zarrify/mp4.md §3
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mp4.md#3-tracks-and-samples>): ffmpeg's
    muxer leaves the mdhd box's duration 0 in an empty moov box, which the track's duration
    extends to where its last sample ends; a keyframe every 10 of 30 pictures is a sync sample
    wherever it is. With the first fragment's samples in the tables and the others in moof boxes
    (`mp4_frag_hybrid.mp4`) the track is the same one."""
    # (file, sync samples, whether its mdhd box counts the samples)
    for name in ("mp4_frag_h264_aac.mp4", "mp4_frag_hybrid.mp4", "mp4_frag_dash.mp4"):
        _out, root = zarrified(paths.of("mp4").fixtures / name, tmp_path)
        track = mapping(at(root["tracks/1"].attrs, "refkv_zarrified", "mp4"))
        assert (track["frames"], track["sync_samples"]) == (30, 3), name
        assert integer(track["duration"]) == 30 * 1024, name
    _, plain = zarrified(paths.of("mp4").fixtures / "mp4_h264_bframes.mp4", tmp_path)
    _, hybrid = zarrified(paths.of("mp4").fixtures / "mp4_frag_hybrid.mp4", tmp_path)
    for p in ("y", "u", "v", "time"):
        assert np.array_equal(ndarray(hybrid.get_array(f"tracks/1/{p}")[...]),
                              ndarray(plain.get_array(f"tracks/1/{p}")[...])), p


def test_a_chroma_plane_of_a_monochrome_stream_is_an_error(tmp_path):
    """A 4:0:0 picture has a Y plane alone (conventions §10
    <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#10-coded-streams>): a codec that
    asks for its U plane is an error, not a plane of zeros."""
    path = paths.of("mp4").fixtures / "mp4_hevc_gray12.mp4"
    out, root = zarrified(path, tmp_path)
    units, positions = chunk_units(out, "tracks/1/y/c/0/0/0", path.read_bytes())
    meta = root.get_array("tracks/1/y").metadata
    assert isinstance(meta, ArrayV3Metadata)
    first = meta.codecs[0]
    assert isinstance(first, StreamCodec)
    codec = StreamCodec(format="hevc", setup=first.setup, plane="u")
    with pytest.raises(ValueError, match=r"^refkv\.stream: a 4:0:0 HEVC picture has no u plane$"):
        list(stream._hevc_frames(codec, units, positions))
