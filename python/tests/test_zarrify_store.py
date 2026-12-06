"""Store inputs (spec/zarrify.md §1.4
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>–§1.6
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#16-json-documents>): the listing
endpoint, the listing body parser, the strict JSON reader, listing over HTTP, and the writer's
bulk url-source path. The browser implementation has the same tests in
js/test/store.test.ts.
"""

import io
import sys
import urllib.error
import zipfile
from collections.abc import Callable
from email.message import Message
from typing import Any, override

import paths
import pytest

import refkv.pipeline.parse
from refkv import _core
from refkv.errors import BudgetExceeded
from refkv.host import (
    HttpStore,
    ListingFailed,
    StoreLimit,
    listing_endpoint,
    object_url,
    open_store,
    parse_json,
    parse_listing,
)
from refkv.pb import Range, decode_source_table
from refkv.vzip.archive import VZipWriter
from refkv.zarrify import Rejected, zarrify

# the frozen reference twins (conformance/zarrify/reference/refkv_reference), and the store
# hierarchy and output they share
sys.path.insert(0, str(paths.REFERENCE))
from refkv_reference._legacy_store import StoreOutput, classify, find_chunks
from refkv_reference.legacy import declare  # the frozen profiles' names: vzip_source
from refkv_reference.n5.virtualize import virtualize_n5  # the frozen N5 profile (revision 25)
from refkv_reference.zarr2.virtualize import virtualize_zarr2  # the frozen profile: revision 25's rules

XML = '<?xml version="1.0" encoding="UTF-8"?>\n<ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/">{}</ListBucketResult>'


def listing(contents: str, truncated: str = "false", extra: str = "") -> bytes:
    return XML.format(f"<IsTruncated>{truncated}</IsTruncated>{extra}{contents}").encode()


def obj(key: str, size: str = "1") -> str:
    return f"<Contents><Key>{key}</Key><LastModified>x</LastModified><Size>{size}</Size></Contents>"


def test_listing_endpoints_and_object_urls():
    cases = {
        "https://janelia-cosem-datasets.s3.amazonaws.com/jrc_hela-2/jrc_hela-2.n5/em/":
            ("https://janelia-cosem-datasets.s3.amazonaws.com/", "jrc_hela-2/jrc_hela-2.n5/em/"),
        "https://janelia-cosem-datasets.s3.amazonaws.com/":
            ("https://janelia-cosem-datasets.s3.amazonaws.com/", ""),
        "https://bucket.s3.us-east-1.amazonaws.com/a/b/": ("https://bucket.s3.us-east-1.amazonaws.com/", "a/b/"),
        "https://bucket.s3-us-west-2.amazonaws.com/a/": ("https://bucket.s3-us-west-2.amazonaws.com/", "a/"),
        "HTTPS://Bucket.S3.AmazonAWS.com:443/a/": ("HTTPS://Bucket.S3.AmazonAWS.com:443/", "a/"),
        "https://s3.amazonaws.com/janelia-cosem-datasets/jrc_hela-2/jrc_hela-2.n5/em/":
            ("https://s3.amazonaws.com/janelia-cosem-datasets/", "jrc_hela-2/jrc_hela-2.n5/em/"),
        "https://s3.us-east-1.amazonaws.com/bucket/": ("https://s3.us-east-1.amazonaws.com/bucket/", ""),
        "http://127.0.0.1:8765/f/n5/x/": ("http://127.0.0.1:8765/f/", "n5/x/"),
        "https://storage.googleapis.com/b/p%20q/%C3%A9/": ("https://storage.googleapis.com/b/", "p q/é/"),
        "http://[::1]:9000/b/k/": ("http://[::1]:9000/b/", "k/"),
    }
    for url, want in cases.items():
        assert listing_endpoint(url) == want, url
    assert object_url("https://h/x/", "a b/0.0") == "https://h/x/a%20b/0.0"
    assert object_url("https://h/x/", "é/%/:@!$&'()*+,;=~") == "https://h/x/%C3%A9/%25/:@!$&'()*+,;=~"


@pytest.mark.parametrize("url", [
    "https://h/b/x",  # does not end in /
    "https://h/b/x/?q=1",
    "https://h/b/x/?",
    "https://h/b/x/#f",
    "https://user@h/b/x/",
    "ftp://h/b/x/",
    "https://h/",  # path-style without a bucket
    "https://h//x/",  # empty bucket
    "https://h/b/%FF/",  # prefix not UTF-8
    "https://h/b/a b/",  # not a URI
])
def test_rejects_store_urls(url):
    with pytest.raises(Rejected):
        listing_endpoint(url)


def test_parses_listings():
    cases = [
        (listing(obj("p/a", "5") + obj("p/b", "0")), [("p/a", 5), ("p/b", 0)], None),
        (listing(obj("p/a"), "true", "<NextContinuationToken>tok/+=</NextContinuationToken>"), [("p/a", 1)], "tok/+="),
        (listing(obj("p/a&amp;b&#x41;&#66;&lt;&gt;&quot;&apos;")), [("p/a&bAB<>\"'", 1)], None),
        (listing(obj("p/x", "007")), [("p/x", 7)], None),
        (listing("", extra="<!-- a comment --><Name>bucket</Name><CommonPrefixes><Prefix>p/</Prefix></CommonPrefixes>"),
         [], None),
        (b"  <!--c--><ListBucketResult a='1' b=\"&amp;\"><IsTruncated>false</IsTruncated><Empty/></ListBucketResult>\n",
         [], None),
        (listing(obj("p/é \t")), [("p/é \t", 1)], None),
        (listing(obj("p/a"), "false", "<NextContinuationToken>ignored</NextContinuationToken>"), [("p/a", 1)], None),
        (listing("", extra="<x>" * 255 + "</x>" * 255), [], None),  # 256 deep, the most allowed
    ]
    for body, objects, token in cases:
        assert parse_listing(body, "p/") == (objects, token), body


@pytest.mark.parametrize("body", [
    b"<html><body>Index of /</body></html>",
    listing(obj("p/a"))[:-5],  # truncated
    listing(obj("p/a")) + b"<x/>",  # content after the root
    listing(obj("q/a")),  # outside the prefix
    listing(obj("p/a", "-1")),
    listing(obj("p/a", "1.5")),
    listing(obj("p/a", "9007199254740992")),
    listing(obj("p/a", "")),
    listing("<Contents><Key>p/a</Key></Contents>"),  # no Size
    listing("<Contents><Key>p/a</Key><Key>p/b</Key><Size>1</Size></Contents>"),
    listing("<Contents><Key>p/<b/></Key><Size>1</Size></Contents>"),  # Key with a child element
    listing(obj("p/a"), "true"),  # truncated without a token
    listing("", "true", "<NextContinuationToken>t</NextContinuationToken>"),  # truncated without a Contents
    listing(obj("p/a"), "TRUE"),
    XML.format(obj("p/a")).encode(),  # no IsTruncated
    listing(obj("p/a"), "false", "<IsTruncated>false</IsTruncated>"),
    listing(obj("p/a"), "true", "<NextContinuationToken>a</NextContinuationToken>" * 2),
    listing(obj("p/&nbsp;")),  # unknown entity
    listing(obj("p/&#0;")),  # not a character
    listing(obj("p/\x01")),
    listing(obj("p/a]]>b")),
    listing("<![CDATA[x]]>"),
    b"<!DOCTYPE x><ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>",
    b"<?pi x?><ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>",
    b"<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResul>",
    b"<ListBucketResult><!-- a -- b --><IsTruncated>false</IsTruncated></ListBucketResult>",
    b"\xef\xbb\xbf<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>",
    b"<ListBucketResult><IsTruncated>false</IsTruncated><Key>\xff</Key></ListBucketResult>",
    b"<ListAllMyBucketsResult><IsTruncated>false</IsTruncated></ListAllMyBucketsResult>",
    b"<Error><Code>NoSuchBucket</Code></Error>",
    listing("", extra="<x>" * 256 + "</x>" * 256),  # 257 deep
    listing("", extra="<x>" * 50000 + "</x>" * 50000),  # far deeper than the call stack
# short ids: a whole body would overflow Windows' 32767-character limit on PYTEST_CURRENT_TEST
], ids=lambda b: (b if isinstance(b, str) else b.decode("latin-1"))[:60])
def test_rejects_listings(body):
    with pytest.raises(Rejected):
        parse_listing(body, "p/")


def nested(depth: int) -> list:
    v: list = []
    for _ in range(depth - 1):
        v = [v]
    return v


JSON_READS = [
    (b'{"a": 1, "a": 2}', {"a": 2}),  # the last member wins
    (b" [1, 1.0, 6.4e1, -0, 1e-400] ", [1, 1.0, 64.0, 0, 0.0]),
    # beyond 2^53: an integer literal is kept exact, a float is its binary64 value
    (b'{"x": 9007199254740993, "y": 9007199254740993.0}', {"x": 9007199254740993, "y": 9007199254740992.0}),
    (b'"\\ud800"', "\ud800"),
    (b"[" * 256 + b"]" * 256, nested(256)),
    ('{"é": "é"}'.encode(), {"é": "é"}),
]


def test_reads_json():
    for data, want in JSON_READS:
        assert parse_json(data) == want, data


def test_the_cores_json_reader_reads_as_the_hosts():
    """The core's reader, which reads a document nested past the default depth, gives the values the
    host's reader gives, of the same types and in the same order."""
    more = [b'{"a": 1, "b": [true, false, null], "a": {"\\udc00": -2.5e-3, "\\ud83d\\ude00": 1E2}}',
            b'[123456789012345678901234567890, -0.0, "\\u00e9\\n"]',
            b"{}", b"[{}, 1]", b'{"a": [], "b": {}, "c": [[], {}]}']
    for data in [d for d, _ in JSON_READS] + more:
        assert repr(_core.parse_json(data)) == repr(parse_json(data)), data


def test_reads_json_nested_past_the_default_with_its_depth_limit_raised():
    n = 100_000
    data = b'{"a": ' * n + b'[1, "\\ud800", 9007199254740993, 1.5, true]' + b"}" * n
    v: Any = parse_json(data, {"json_depth": n + 1})
    for _ in range(n):
        assert list(v) == ["a"]
        v = v["a"]
    assert v == [1, "\ud800", 9007199254740993, 1.5, True]
    with pytest.raises(BudgetExceeded) as e:
        parse_json(data, {"json_depth": n})
    assert e.value.limit == "json_depth"


def test_rejects_json_nested_past_the_default_with_its_depth_limit_raised():
    with pytest.raises(Rejected, match="JSON literal NaN is not allowed") as e:
        parse_json(b"[" * 1000 + b"NaN" + b"]" * 1000, {"json_depth": 1000})
    assert not isinstance(e.value, BudgetExceeded)


@pytest.mark.parametrize("data", [
    b'{"a": NaN}', b"[Infinity]", b"[-Infinity]", b"[1e400]", b"[-1e999]", b"1" + b"0" * 5000,
    b"[1,]", b"{,}", b"// x\n1", b"\xef\xbb\xbf{}", b'{"a": "\xff"}', b"", b"[" * 257 + b"]" * 257,
    b"'a'", b"[01]", b'"\x01"',
])
def test_rejects_json(data):
    with pytest.raises(Rejected):
        parse_json(data)


class Response(io.BytesIO):
    def __init__(self, body: bytes, status: int = 200):
        super().__init__(body)
        self.status = status

    @override
    def __enter__(self):
        return self

    @override
    def __exit__(self, exc_type, exc_val, exc_tb):
        pass


def opener(pages: dict):
    """A fake urlopen: request URL → body, or HTTP status."""
    def open_(req):
        v = pages[req.full_url]
        if isinstance(v, int):
            raise urllib.error.HTTPError(req.full_url, v, "x", Message(), None)
        if isinstance(v, tuple):
            return Response(v[1], v[0])
        return Response(v)
    return open_


def test_lists_over_http():
    base = "http://h/b/?list-type=2&prefix=s%2F"
    pages = {
        base: listing(obj("s/attributes.json", "10") + obj("s/x/0") + obj("s/") + obj("s/a//b") + obj("s/./c")
                      + obj("s/d/"), "true", "<NextContinuationToken>t 1/é</NextContinuationToken>"),
        base + "&continuation-token=t%201%2F%C3%A9": listing(obj("s/x/1", "0") + obj("s/e/", "0")
                                                              + obj("s/f/../g", "0")),
    }
    store = HttpStore("http://h/b/s/", opener=opener(pages))
    assert store.objects == {"attributes.json": 10, "x/0": 1, "x/1": 0}
    # Ignored objects are recorded, but for empty folder markers (spec/zarrify.md §1.4
    # <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>).
    assert store.ignored == ["", "a//b", "./c", "d/", "f/../g"]
    assert (store.requests, store.listed) == (2, 9)


def test_reads_from_the_listed_location_when_renamed():
    # --url names the store in the output; objects are still read where it was listed.
    pages = {"http://h/b/?list-type=2&prefix=s%2F": listing(obj("s/attributes.json", "2")),
             "http://h/b/s/attributes.json": b"{}"}
    store = open_store("http://h/b/s/", "https://data.example/s/", opener=opener(pages))
    assert store.url == "https://data.example/s/"
    assert store.read("attributes.json") == b"{}"


@pytest.mark.parametrize(("pages", "error"), [
    ({"http://h/b/?list-type=2&prefix=s%2F": 404}, Rejected),
    ({"http://h/b/?list-type=2&prefix=s%2F": 403}, Rejected),
    ({"http://h/b/?list-type=2&prefix=s%2F": b"<html>a directory index</html>"}, Rejected),
    ({"http://h/b/?list-type=2&prefix=s%2F": (204, b"")}, Rejected),
    ({"http://h/b/?list-type=2&prefix=s%2F": 400}, Rejected),
    ({"http://h/b/?list-type=2&prefix=s%2F": listing(obj("s/a") + obj("s/a"))}, Rejected),
    ({"http://h/b/?list-type=2&prefix=s%2F":
          listing(obj("s/a"), "true", "<NextContinuationToken>t</NextContinuationToken>"),
      "http://h/b/?list-type=2&prefix=s%2F&continuation-token=t": listing(obj("s/a"))}, Rejected),
    # A truncated page that gives a continuation token again (§1.5
    # <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#15-listing-a-store>).
    ({"http://h/b/?list-type=2&prefix=s%2F":
          listing(obj("s/a"), "true", "<NextContinuationToken>t</NextContinuationToken>"),
      "http://h/b/?list-type=2&prefix=s%2F&continuation-token=t":
          listing(obj("s/b"), "true", "<NextContinuationToken>t</NextContinuationToken>")}, Rejected),
    ({"http://h/b/?list-type=2&prefix=s%2F": 408}, ListingFailed),
])
def test_listing_errors(pages, error, monkeypatch):
    monkeypatch.setattr("time.sleep", lambda _s: None)
    with pytest.raises(error):
        HttpStore("http://h/b/s/", opener=opener(pages))


def test_listing_fails_on_server_errors(monkeypatch):
    monkeypatch.setattr("time.sleep", lambda _s: None)
    with pytest.raises(ListingFailed):
        HttpStore("http://h/b/s/", opener=opener({"http://h/b/?list-type=2&prefix=s%2F": 503}))


def test_listing_fails_past_a_resource_limit():
    pages = {"http://h/b/?list-type=2&prefix=s%2F": listing(obj("s/a") + obj("s/b") + obj("s/c"))}
    with pytest.raises(StoreLimit):
        HttpStore("http://h/b/s/", opener=opener(pages), max_objects=2)


def test_writer_bulk_url_sources():
    buf = io.BytesIO()
    w = VZipWriter(buf, page_size=1 << 16)
    w.add_url_refs((f"a/{i}", f"https://h/x/a/{i}", i) for i in range(5))
    w.add_bytes("zarr.json", b"{}", late=True)
    w.close()
    z = zipfile.ZipFile(io.BytesIO(buf.getvalue()))
    assert [s.url for s in decode_source_table(z.read("__vz__/sources"))] == [f"https://h/x/a/{i}" for i in range(5)]
    for i in range(5):
        info = z.getinfo(f"a/{i}")
        assert Range.decode(info.extra[4:]) == Range(source=i, offset=0, length=i)


def test_records_ignored_keys_and_empty_chunks():
    """The recorded ignored keys (spec/zarrify.md §1.4
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>) and the empty
    chunk objects' keys are
    vzip_source's source metadata under a root group, and vzip_source/empty.json under a root
    array (formats/zarr2/spec.md §5
    <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#5-other-objects>); in UTF-8
    byte order, each member only when not empty."""
    zarray = (b'{"zarr_format": 2, "shape": [4], "chunks": [2], "dtype": "|u1", "compressor": null, '
              b'"fill_value": 7, "order": "C", "filters": null}')
    n5 = b'{"dimensions": [4], "blockSize": [2], "dataType": "uint8", "compression": {"type": "raw"}}'

    def store(keys: str, docs: dict[str, bytes]) -> HttpStore:
        pages = {"http://h/b/?list-type=2&prefix=s%2F": listing(keys)}
        pages.update({f"http://h/b/s/{k}": v for k, v in docs.items()})
        return HttpStore("http://h/b/s/", opener=opener(pages))

    weird = obj("s/a//0", "9") + obj("s/\u00e9/./x") + obj("s/b/../c", "0") + obj("s/m/", "0")
    cases = [
        # zarr2, root group: an empty chunk, ignored keys, a folder marker that is not recorded
        (virtualize_zarr2, obj("s/.zgroup", str(len(b'{"zarr_format": 2}'))) + obj("s/a/.zarray", str(len(zarray)))
         + obj("s/a/0") + obj("s/a/1", "0") + weird,
         {".zgroup": b'{"zarr_format": 2}', "a/.zarray": zarray},
         "vzip_source/zarr.json", {"empty": ["a/1"], "ignored": ["a//0", "b/../c", "\u00e9/./x"]}),
        # zarr2, root array: only the empty chunk
        (virtualize_zarr2, obj("s/.zarray", str(len(zarray))) + obj("s/0") + obj("s/1", "0"),
         {".zarray": zarray}, "vzip_source/empty.json", {"empty": ["1"]}),
        # zarr2, root array: only ignored keys
        (virtualize_zarr2, obj("s/.zarray", str(len(zarray))) + obj("s/0") + weird,
         {".zarray": zarray}, "vzip_source/empty.json", {"ignored": ["a//0", "b/../c", "\u00e9/./x"]}),
        # n5, root dataset: an empty block
        (virtualize_n5, obj("s/attributes.json", str(len(n5))) + obj("s/0") + obj("s/1", "0"),
         {"attributes.json": n5}, "vzip_source/empty.json", {"empty": ["1"]}),
        # zarr2, root group: nothing empty or ignored, no vzip_source
        (virtualize_zarr2, obj("s/.zgroup", str(len(b'{"zarr_format": 2}'))) + obj("s/m/", "0"),
         {".zgroup": b'{"zarr_format": 2}'}, None, None),
    ]
    for fn, keys, docs, where, want in cases:
        out = fn(store(keys, docs))
        assert all(n > 0 for _, n in out.chunks), keys
        if where is None:
            assert not any(k.startswith("vzip_source/") for k in [*out.docs, *(k for k, _ in out.chunks)]), keys
        elif where == "vzip_source/empty.json":
            assert out.docs[where] == want, keys
            assert "vzip_source/zarr.json" not in out.docs, keys
        else:
            profile = "n5" if fn is virtualize_n5 else "zarr2"
            assert out.docs[where]["attributes"] == declare({}, profile, None, want), keys


def test_finds_nearest_arrays_and_nodes():
    """find_chunks and classify by nearest ancestor (§1.4
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>;
    formats/zarr2/spec.md §2
    <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#2-nodes>),
    at any depth, the root array included."""
    def is_chunk(rest: str) -> bool:
        return rest in ("0", "0/0")

    objects = {"a/0": 1, "a/x": 1, "a/b/0": 0, "a/0/0": 2, "c/d/e/0": 3, "c/0": 1, "z": 1,
               "/".join(["p"] * 500) + "/0": 1}
    cases: list[tuple[dict[str, Callable[[str], bool]], list[tuple[str, int]]]] = [
        ({"a": is_chunk}, [("a/0", 1), ("a/0/0", 2)]),
        ({"a": is_chunk, "a/b": is_chunk}, [("a/0", 1), ("a/0/0", 2), ("a/b/0", 0)]),
        ({"c/d/e": is_chunk, "c": is_chunk}, [("c/0", 1), ("c/d/e/0", 3)]),
        ({"": lambda rest: rest == "z"}, [("z", 1)]),
        ({"/".join(["p"] * 500): is_chunk}, [("/".join(["p"] * 500) + "/0", 1)]),
        ({}, []),
    ]
    for arrays, want in cases:
        assert find_chunks(objects, arrays) == want, arrays
    nodes, implicit = classify({"": "group", "a": "array", "a/b": "group", "c/d": "array", "c/d/e/f": "array",
                                "x/y/z": "group"})
    assert nodes == {"": "group", "a": "array", "c/d": "array", "x/y/z": "group"}
    assert implicit == {"c", "x", "x/y"}
    nodes, implicit = classify({"": "array", "a": "group"})
    assert (nodes, implicit) == ({"": "array"}, set())
    deep = "/".join(["q"] * 500)
    nodes, implicit = classify({deep: "group"})
    assert len(implicit) == 500
    assert "" in implicit
    assert deep not in implicit


def test_a_failed_write_keeps_the_previous_file(tmp_path):
    def unreadable(_url, _offset, _length):
        raise OSError("unreadable")

    path = tmp_path / "o.vzip"
    path.write_bytes(b"previous")
    out = StoreOutput("http://h/b/s/", chunks=[("c/0", 4)], checksum=unreadable)
    with pytest.raises(OSError, match="unreadable"):
        out.write(str(path))
    assert path.read_bytes() == b"previous"
    assert [p.name for p in tmp_path.iterdir()] == ["o.vzip"]


def test_a_failed_store_form_lookup_closes_the_listed_store(monkeypatch):
    """When importing the profile's store form fails, the store already listed is closed."""
    closed: list[bool] = []

    def opened(*args, **kwargs):
        store = open_store(*args, **kwargs)
        close = store.close
        monkeypatch.setattr(store, "close", lambda: closed.append(True) or close())
        return store

    def unimportable(fmt, name):
        raise ImportError(f"no {name} for {fmt}")

    monkeypatch.setattr(refkv.pipeline.parse, "open_store", opened)
    monkeypatch.setattr(refkv.pipeline.parse, "format_module", unimportable)
    root = paths.of("zarr2").fixtures / "zarr2_codecs"
    with pytest.raises(ImportError, match="no store_form for zarr2"):
        zarrify(f"{root}/", "https://example.invalid/zarr2_codecs/")
    assert closed
