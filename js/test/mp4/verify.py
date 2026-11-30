"""Checks the browser MP4 zarrifier's output against ffmpeg's decoding of each file.

Each fixtures/mp4/*.mp4 and *.mov is served over local HTTP and zarrified by
js/conformance/zarrify.ts (the browser code, run under Node). Every zarrified track is read
through the reference reader, zarr-python and the `refkv.stream` codec, and must equal ffmpeg's
decoding of the track (through PyAV, whose demuxer reads the file's tables itself), value for
value: a video track's Y, U and V planes and its presentation times on the media timeline, an
audio track's samples (spec/zarrify/mp4.md §4
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mp4.md#4-the-layout>; AAC with noise
substitution only in its level, since a chunk decodes its noise from a generator of its own).
The archive must reference the whole file under refkv_source, byte for byte (spec/zarrify.md
§1.1 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence>). `mp4_reject_*`
files must be rejected.

Usage: uv run python js/test/mp4/verify.py [<dir of .mp4 and .mov files>]
"""

from __future__ import annotations

import sys
from pathlib import Path

import av
import numpy as np
import zarr
from imagecodecs import jpeg_decode

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "tools"))
import paths

HERE = Path(__file__).parent
sys.path.insert(0, str(paths.VZIP_CONFORMANCE))

import refkv.zarr  # noqa: E402  (a vzip archive as a zarr store)
from refkv._narrow import at, integer, mapping, ndarray, sequence, string  # noqa: E402

sys.path.insert(0, str(HERE.parent))

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))  # js/test, for verify_common
from verify_common import LOOPBACK_SOURCES, run, serve, source_problems  # noqa: E402

NOISE = {"mp4_aac_pns.mp4", "mp4_he_aac.mp4", "mp4_he_aac_v2.mp4", "mp4_he_aac_hierarchical.mp4",
         "mp4_he_aac_v2_hierarchical.mp4", "mp4_he_aac_h264.mp4", "mp4_he_aac_v2_long.mp4"}
# A trun box of negative composition offsets: ffmpeg's demuxer adds the largest of them to every
# time (its dts_shift), where a sample's presentation time is its decode time plus its offset
SHIFTED = {"mp4_frag_dash.mp4"}


def decoded(path: Path, index: int):
    """ffmpeg's demuxer's packets of stream `index`, decoded in one pass by a decoder given them
    alone: (kind, frames, the packets' presentation times, sorted)."""
    c = av.open(str(path))
    s = c.streams[index]
    ctx = av.CodecContext.create(s.codec_context.name, "r")
    assert isinstance(ctx, (av.AudioCodecContext, av.VideoCodecContext)), s.type
    ctx.extradata = s.codec_context.extradata
    packets = [p for p in c.demux(s) if p.size]
    frames = []
    for k, p in enumerate(packets):
        q = av.Packet(bytes(p))
        q.pts = k
        frames += ctx.decode(q)
    frames += ctx.decode(None)
    return s.type, frames, sorted(integer(p.pts, "pts") for p in packets)


def plane(frame, k: int) -> np.ndarray:
    """Plane `k` of a decoded picture: uint8 for 8 bits a sample, uint16 for more."""
    p = frame.planes[k]
    dtype = np.dtype("<u2") if frame.format.name.endswith(("10le", "12le")) else np.dtype(np.uint8)
    return np.frombuffer(p, dtype).reshape(p.height, p.line_size // dtype.itemsize)[:, :p.width]


def problems_of(path: Path, out: Path) -> list[str]:
    root = zarr.open_group(refkv.zarr.open(str(out), policy=LOOPBACK_SOURCES), mode="r", zarr_format=3)
    problems = []
    for entry in sequence(at(root.attrs, "refkv_zarrified", "mp4", "tracks")):
        track = mapping(entry, "tracks[]")
        if track["path"] is None:
            continue
        g = root.get_group(string(track["path"]))
        tm = mapping(at(g.attrs, "refkv_zarrified", "mp4"))
        if tm["format"] == "mjpeg":
            c = av.open(str(path))
            stream = next(v for v in c.streams.video if v.index == integer(track["id"]) - 1)
            packets = sorted((p for p in c.demux(stream) if p.size), key=lambda p: p.pts or 0)
            want = np.stack([jpeg_decode(bytes(p)) for p in packets])
            if not np.array_equal(ndarray(g.get_array("pictures")[...]), want):
                problems.append(f"track {track['id']}'s pictures differ from the samples' JPEG decoding")
            if ndarray(g.get_array("time")[...]).tolist() != [p.pts for p in packets]:
                problems.append(f"track {track['id']}'s times differ from ffmpeg's")
            continue
        if tm["format"] == "pcm":
            c = av.open(str(path))
            s = next(a for a in c.streams.audio if a.index == integer(track["id"]) - 1)
            want = np.concatenate([f.to_ndarray().T if f.format.is_planar else f.to_ndarray().reshape(f.samples, -1)
                                   for f in c.decode(s)])
            if s.codec_context.name == "pcm_s8":  # ffmpeg's decoder gives these as unsigned, 128 more
                want = (want.astype(np.int16) - 128).astype(np.int8)
            if not np.array_equal(ndarray(g.get_array("samples")[...]), want):
                problems.append(f"track {track['id']}'s PCM samples differ from ffmpeg's")
            continue
        kind, frames, pts = decoded(path, integer(track["id"]) - 1)
        if kind == "video":
            # a 4:0:0 picture has its Y plane alone, and its track the array y alone
            gray = frames[0].format.name.startswith("gray")
            if gray and set(g.array_keys()) != {"y", "time"}:
                problems.append(f"track {track['id']}'s arrays are {sorted(g.array_keys())}, not y and time")
            for k, name in enumerate("y" if gray else "yuv"):
                want = np.stack([plane(f, k) for f in frames])
                got = ndarray(g.get_array(name)[...])
                if got.dtype != want.dtype or got.shape != want.shape or not np.array_equal(got, want):
                    problems.append(f"track {track['id']}'s {name} plane differs from ffmpeg's "
                                    f"({got.shape} vs {want.shape})")
            media_times = (integer(at(e, "media_time")) for e in sequence(tm["edits"]))
            shift = next((m for m in media_times if m >= 0), 0)
            times = ndarray(g.get_array("time")[...]).tolist()
            if times != [t + (times[0] - pts[0] if path.name in SHIFTED else shift) for t in pts]:
                problems.append(f"track {track['id']}'s times differ from ffmpeg's")
        else:
            want = np.concatenate([f.to_ndarray().T if f.format.is_planar else f.to_ndarray().reshape(f.samples, -1)
                                   for f in frames]).astype(np.float32)
            got = ndarray(g.get_array("samples")[...])
            if got.shape != want.shape:
                problems.append(f"track {track['id']}'s samples are {got.shape}, ffmpeg's {want.shape}")
            elif path.name in NOISE:
                level = lambda a: float(np.sqrt(np.mean(a.astype(np.float64) ** 2)))  # noqa: E731
                if abs(level(got) - level(want)) > 0.1 * level(want):
                    problems.append(f"track {track['id']}'s level differs from ffmpeg's")
            elif not np.array_equal(got, want):
                problems.append(f"track {track['id']}'s samples differ from ffmpeg's")
    return problems + source_problems(out, path)


def main(fixtures: Path) -> int:
    paths = sorted(p for p in fixtures.iterdir() if p.suffix in (".mp4", ".mov"))
    return run(paths, lambda path, out, _: problems_of(path, out), url=serve(paths), width=36)


if __name__ == "__main__":
    sys.exit(main(Path(sys.argv[1]) if len(sys.argv) > 1 else paths.of("mp4").fixtures))
