"""Inputs of the cases of formats/safe/tests/budgets.json that no fixture is: each public function
writes a SAFE product into the directory it is given and returns its path
(python/tests/ir/test_format_budgets.py, the inputs past a limit's default, `past`); the private
ones are their helpers."""

import hashlib
import re
import shutil
import struct
import zipfile
from collections.abc import Callable
from pathlib import Path

import paths

# the defaults of the SAFE profile's limits these inputs pass
# (rust/refkv-core/src/formats/safe/schema.json, `limits`)
MAX_XML = 1 << 24
MAX_REST = 1 << 16
MAX_BOXES = 1024
MAX_DEFLATED = 1 << 26
MAX_INFLATED = 1 << 27

# the band file B01 of the fixtures' one granule, and their product metadata
B01 = "GRANULE/L1C_T32TNS_A035655_20240103T101328/IMG_DATA/T32TNS_20240103T101329_B01.jp2"
MTD = "MTD_MSIL1C.xml"
# a COM marker segment's most bytes after its marker (Lcom), and the JPEG 2000 markers SOC and SIZ
COM_MOST = 0xFFFF
SOC_SIZ = 4


def _product(directory: Path, fixture: str, key: str, change: Callable[[bytes], bytes]) -> Path:
    """The product `fixture` with its file `key` changed by `change`, and the size and MD5 checksum
    its manifest lists for it the changed file's."""
    product = directory / fixture
    shutil.copytree(paths.fixture(f"safe/{fixture}"), product)
    data = change((product / key).read_bytes())
    (product / key).write_bytes(data)
    manifest = _manifested((product / "manifest.safe").read_text(), key, data)
    (product / "manifest.safe").write_text(manifest)
    return product


def _manifested(manifest: str, key: str, data: bytes) -> str:
    """The manifest `manifest` with the size and MD5 checksum it lists for its file `key` those of
    `data`."""
    entry = re.compile(r'size="\d+">(\s*<fileLocation href="\./' + re.escape(key) + r'"[^>]*/>\s*<checksum[^>]*>)'
                       r"[0-9a-f]+")
    md5 = hashlib.md5(data, usedforsecurity=False).hexdigest()
    return entry.sub(lambda m: f'size="{len(data)}">{m.group(1)}{md5}', manifest)


def _jp2c(band: bytes) -> int:
    """Where the jp2c box of a band file starts."""
    at = 0
    while True:
        lbox, tbox = struct.unpack_from(">I4s", band, at)
        if tbox == b"jp2c":
            return at
        at += struct.unpack_from(">Q", band, at + 8)[0] if lbox == 1 else lbox


def _boxes_before_codestream(boxes: bytes) -> Callable[[bytes], bytes]:
    """A band file's change: `boxes` before its jp2c box."""
    return lambda band: band[: _jp2c(band)] + boxes + band[_jp2c(band) :]


def many_boxes(directory: Path) -> Path:
    """safe_big_header, its band file B01 with free boxes before its jp2c box, more than
    `safe.max_boxes`' default of 1024 boxes."""
    free = struct.pack(">I4s", 8, b"free")
    return _product(directory, "safe_big_header", B01, _boxes_before_codestream(free * MAX_BOXES))


def long_main_header(directory: Path) -> Path:
    """safe_big_header, its band file B01 with one COM segment of 65537 bytes of text after its SIZ
    segment, its main header after the SIZ segment more than `safe.max_rest`' default of 2^16 bytes."""

    def change(band: bytes) -> bytes:
        siz = _jp2c(band) + 8 + SOC_SIZ
        rest = siz + struct.unpack_from(">H", band, siz)[0]
        com = struct.pack(">HHH", 0xFF64, COM_MOST, 1) + b"x" * (COM_MOST - 4)
        return band[:rest] + com * (MAX_REST // len(com) + 1) + band[rest:]

    return _product(directory, "safe_big_header", B01, change)


def long_tails(directory: Path) -> Path:
    """safe_reject_tail_too_long (a band file whose 200 layers make its chunks' empty tiles more than
    `safe.max_tail`'s default of 4096 bytes), its band file B01 with a free box of 2^15 bytes before
    its jp2c box, more than those empty tiles take in all."""
    free = struct.pack(">I4s", 1 << 15, b"free") + bytes((1 << 15) - 8)
    return _product(directory, "safe_reject_tail_too_long", B01, _boxes_before_codestream(free))


def long_metadata(directory: Path) -> Path:
    """safe_big_header, its product metadata ending in spaces, more than `safe.max_xml`'s default of
    2^24 bytes."""
    return _product(directory, "safe_big_header", MTD, lambda xml: xml + b" " * MAX_XML + b"\n")


# the datastrip's quality reports of safe_l2a_deflated_xml.SAFE.zip, deflated XML documents the
# product metadata does not name
REPORTS = [f"DATASTRIP/DS_2BPS_20240103T113848_S20240103T101328/QI_DATA/{name}.xml"
           for name in ("FORMAT_CORRECTNESS", "GENERAL_QUALITY", "GEOMETRIC_QUALITY")]


def _padded_reports(directory: Path, reports: list[str], each: int) -> Path:
    """safe_l2a_deflated_xml.SAFE.zip, each of its `reports` ending in spaces, to `each` bytes, and
    the size and MD5 checksum its manifest lists for each the padded report's: a file of a few
    hundred KiB, as spaces deflate to little."""
    name = "safe_l2a_deflated_xml.SAFE.zip"
    path = directory / name
    with zipfile.ZipFile(paths.fixture(f"safe/{name}")) as source, zipfile.ZipFile(path, "w") as z:
        product = next(n for n in source.namelist() if n.endswith(".SAFE/")).removesuffix("/")
        padded, manifest = {}, source.read(f"{product}/manifest.safe").decode()
        for key in reports:
            xml = source.read(f"{product}/{key}")
            padded[f"{product}/{key}"] = xml + b" " * (each - len(xml))
            manifest = _manifested(manifest, key, padded[f"{product}/{key}"])
        padded[f"{product}/manifest.safe"] = manifest.encode()
        for info in source.infolist():
            z.writestr(info, padded.get(info.filename) or source.read(info))
    return path


def deflated_report_past_2_26_bytes(directory: Path) -> Path:
    """safe_l2a_deflated_xml.SAFE.zip, one of its datastrip's quality reports 2^26 + 1 bytes: a
    deflated XML document more than `safe.max_deflated`'s default of 2^26 bytes, the documents
    together within `safe.max_inflated`'s default of 2^27."""
    return _padded_reports(directory, REPORTS[:1], MAX_DEFLATED + 1)


def deflated_reports_past_2_27_bytes(directory: Path) -> Path:
    """safe_l2a_deflated_xml.SAFE.zip, three of its datastrip's quality reports about 43 MiB each
    (2^27 / 3 bytes and one), within `safe.max_deflated`'s default of 2^26 bytes: its deflated XML
    documents together more than `safe.max_inflated`'s default of 2^27 bytes."""
    each = MAX_INFLATED // len(REPORTS) + 1
    assert each <= MAX_DEFLATED
    return _padded_reports(directory, REPORTS, each)
