"""The reader policy of spec §6.7
<https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>, and the range checksum
of spec §4.2 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#42-range>."""

from __future__ import annotations

import ipaddress
import math
import numbers
import os
import re
import sys
from collections.abc import Callable
from dataclasses import dataclass, field
from pathlib import Path
from urllib.parse import urlsplit

from refkv import _core
from refkv._extras import OBSTORE_HINT
from refkv.errors import ResolutionError
from refkv.uri import file_path, file_uri

__all__ = ["Policy", "public_s3_url"]

if sys.platform != "win32":
    import fcntl

# The defaults of spec §6.7
# <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>'s table.
MAX_SOURCES = 1 << 22
MAX_READS = 1024
MAX_GET_BYTES = 1 << 31
MAX_READ_AMPLIFICATION = 4
MAX_COALESCE_GAP = 1 << 16
MAX_FORMAT_ENTRY = 256 << 20

_ENCODED = re.compile(r"%(2[eEfF]|5[cC])")
# Whether the system gives an open file's real path: /proc/self/fd's links on Linux, F_GETPATH on macOS
_PROC_FD = Path("/proc/self/fd").is_dir()
_FD_PATH = sys.platform == "darwin" or _PROC_FD


def _fd_path(fd: int) -> str:
    """The real path of the file open as `fd`, as the system gives it (`_FD_PATH`)."""
    if sys.platform == "darwin":
        return os.fsdecode(fcntl.fcntl(fd, fcntl.F_GETPATH, bytes(1024)).split(b"\0", 1)[0])
    return str(Path(f"/proc/self/fd/{fd}").readlink())


def _real_path(path: str, fd: int | None = None) -> str:
    """The real path of the file open as `fd`, or else of the file or directory at `path`. Where
    the system gives an open file's (`_FD_PATH`), it is that, which also spells each name as its
    directory does where names ignore case; elsewhere `os.path.realpath(path)`, which must then
    be the file open as `fd`."""
    if not _FD_PATH:
        real = os.path.realpath(path)
        if fd is not None and not os.path.samestat(os.fstat(fd), Path(real).stat()):
            raise ResolutionError(f"{path} changed while it was checked")
        return real
    if fd is not None:
        return _fd_path(fd)
    try:
        fd = os.open(path, os.O_RDONLY)
    except OSError:  # nothing there to read, so the reading fails, not this
        return os.path.realpath(path)
    try:
        return _fd_path(fd)
    finally:
        os.close(fd)


def crc32c(data: bytes) -> int:
    """CRC-32C (Castagnoli, RFC 3720 §B.4) of `data`."""
    return _core.crc32c(bytes(data))


# The most bytes `range_crc32c` reads at once: a longer range (the reference to a whole file,
# `refkv_source/file`) is read and checked in pieces of this size, never held whole.
CHECKSUM_BLOCK = 1 << 24


def range_crc32c(read: Callable[[int, int], bytes], offset: int, length: int, block: int = CHECKSUM_BLOCK) -> int:
    """CRC-32C of `length` bytes from `offset`, which `read(offset, length)` gives, read in pieces
    of at most `block` bytes."""
    crc, at = 0, 0
    while at < length:
        n = min(block, length - at)
        crc = _core.crc32c(bytes(read(offset + at, n)), crc)
        at += n
    return crc


def _scheme(url: str) -> str:
    """The scheme of an absolute URL, lowercase, with https counted as http (§6.7
    <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy> rule 1)."""
    s = url.split(":", 1)[0].lower() if ":" in url else ""
    return "http" if s == "https" else s


def matches_prefix(url: str, prefix: str) -> bool:
    """Does `url` match `prefix` (spec §6.7
    <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy> rule 2)?"""
    if not url.startswith(prefix):
        return False
    rest = url[len(prefix):]
    if not (prefix.endswith("/") or rest == "" or rest[0] in "/?#"):
        return False
    path = re.split(r"[?#]", url, maxsplit=1)[0]
    return not _ENCODED.search(path)


# ------------------------------------------------------------ address classes (§6.7
# <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy> rule 3)

LOOPBACK, PRIVATE, LINK_LOCAL, SPECIAL, PUBLIC = "loopback", "private", "link-local", "special", "public"

_NETS = [(c, ipaddress.ip_network(n)) for c, ns in [
    (LOOPBACK, ["127.0.0.0/8", "::1/128"]),
    (PRIVATE, ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "fc00::/7"]),
    (LINK_LOCAL, ["169.254.0.0/16", "fe80::/10"]),
    (SPECIAL, ["0.0.0.0/8", "100.64.0.0/10", "192.0.0.0/24", "192.0.2.0/24", "198.18.0.0/15",
               "198.51.100.0/24", "203.0.113.0/24", "224.0.0.0/3", "::/8", "64:ff9b:1::/48",
               "100::/63", "2001::/23", "2001:db8::/32", "3fff::/20", "5f00::/16", "fec0::/10",
               "ff00::/8"]),
] for n in ns]
_MAPPED = ipaddress.ip_network("::ffff:0:0/96")
_NAT64 = ipaddress.ip_network("64:ff9b::/96")
_6TO4 = ipaddress.ip_network("2002::/16")


def address_class(address: str | ipaddress.IPv4Address | ipaddress.IPv6Address) -> str:
    """The class of an IP address (spec §6.7
    <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy> rule 3): loopback,
    private, link-local, special or public. An IPv6 address that embeds an IPv4 one
    (IPv4-mapped, NAT64, 6to4) has the IPv4 address's class."""
    if isinstance(address, str):
        address = ipaddress.ip_address(address.split("%", 1)[0])  # drop an IPv6 zone
    if isinstance(address, ipaddress.IPv6Address):
        n = int(address)
        if address in _MAPPED or address in _NAT64:
            return address_class(ipaddress.IPv4Address(n & 0xFFFFFFFF))
        if address in _6TO4:
            return address_class(ipaddress.IPv4Address((n >> 80) & 0xFFFFFFFF))
    for c, net in _NETS:
        if address.version == net.version and address in net:
            return c
    return PUBLIC


def host_class(host: str) -> str | None:
    """The class of a URL host as it is written: an IP literal's class, loopback
    for `localhost` and names under `.localhost` (RFC 6761), and None for any
    other name, whose class depends on what it resolves to."""
    h = host.lower().rstrip(".")
    if h.startswith("[") and h.endswith("]"):
        h = h[1:-1]
    if h == "localhost" or h.endswith(".localhost"):
        return LOOPBACK
    try:
        return address_class(h)
    except ValueError:
        return None


def public_s3_url(url: str) -> str | None:
    """The HTTPS URL of the object `s3://bucket/key`: `https://bucket.s3.amazonaws.com/key`,
    which S3 answers for a bucket in any region (at worst by redirecting to the
    region's endpoint, which the reader follows), and without credentials for a
    public bucket. None for any other URL, and for a bucket name with a dot,
    which that host name cannot carry under TLS.

    Pass it as `rewrite_urls` to `ReferenceStore.from_virtualizarr` to write a
    public bucket's references as URLs that the default reader policy allows."""
    m = re.fullmatch(r"(?i:s3)://([a-z0-9][a-z0-9-]*[a-z0-9])(/.*)?", url)
    return None if m is None else f"https://{m[1]}.s3.amazonaws.com{m[2] or '/'}"


def scheme_remedy(url: str) -> str:
    """How to read a source whose scheme the default reader policy refuses: the
    second sentence of the error, at write and at read time."""
    s = url.split(":", 1)[0].lower()
    root = f"{s}://{urlsplit(url).netloc}"
    if public_s3_url(url) is not None:
        return ("If the bucket is public, write its HTTPS URLs instead "
                "(ReferenceStore.from_virtualizarr(vds, rewrite_urls=refkv.public_s3_url)); "
                f"or read it with registry={{{root!r}: S3Store(...)}}, a store for the "
                f"bucket ({OBSTORE_HINT}; help(refkv.reader.Resolver)), and save it with "
                "policy=Policy(schemes={'s3'}).")
    return (f"Write http(s) URLs instead, or read it with registry={{{root!r}: store}}, a "
            f"store that serves those URLs (help(refkv.reader.Resolver)), and save it with "
            f"policy=Policy(schemes={{{s!r}}}).")


@dataclass(frozen=True)
class Policy:
    """What a reader may resolve, and its resource limits (spec §6.7
    <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>).

    - `schemes`: schemes allowed besides those rule 1 allows by default
      (`http` and `https`), such as `s3`, or `file`, which lets the archive read
      every local file this process can, `/proc/self/environ` included: for an
      archive you did not write, name its files in `prefixes` instead.
      A reader needs a store for such a URL anyway (`registry=`), and a
      URL under a registered prefix is allowed without it; so `schemes`
      matters most to `ReferenceStore.save_vzip`, which checks the sources it
      writes against the policy of the archive's future readers.
    - `prefixes`: if given, a URL is allowed if and only if it matches one of
      them (rule 2), whatever its scheme. Rule 3 still applies. The real path of
      a file under a `file:` prefix, symbolic links followed, must also be under
      the prefix's, for the file opened at each read. A `file:` prefix's real
      path is resolved once, when the policy is made, so a link put in place of
      the prefix later does not move it. A `file:` prefix also matches in the
      spelling resolution gives its path, so `Path.as_uri()`, which
      percent-encodes `(` and other bytes a source URL writes as they are,
      names the same files.
    - `allow_file_hosts`: UNSAFE. Lets a `file:` URL name a host
      (`file://server/share/x`), which on Windows is the UNC path
      `\\\\server\\share\\x`: reading it connects to that server over the
      network, and may send it the user's credentials (spec §5
      <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#5-source-table>). Off by
      default, for every archive; on other systems such a URL has no local
      path, and is refused anyway. An archive opened from a UNC path reads
      itself without it; the sources it names need it.
    - `allow_private_hosts`: UNSAFE. Lets the archive send requests to
      loopback, private, link-local (cloud metadata) and other special
      addresses (rule 3), which every archive, local or remote, is otherwise
      refused. Rule 3's checks are then skipped, proxies included. The rule
      covers the reads of an archive at an `http(s)` URL too, which refkv
      makes with the client that reads sources: its host, every address
      connected to and every redirect, as spec §6.7
      <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy> allows a
      reader to; so opening `http://localhost:8000/a.vzip` needs this setting.
    - `allow_unchecked_proxy`: UNSAFE. Lets requests go through an HTTP proxy
      while rule 3 applies. The proxy connects, so the reader cannot check
      the address it reaches; it checks what the name resolves to locally,
      which DNS rebinding gets past. Without it, a request that would go
      through a proxy is refused.
    - `max_sources`, `max_reads`, `max_get_bytes`, `max_format_entry`: rules 4 to 6 (rule 5
      bounds the reads one `get` makes, and the bytes it takes: those it fetches, the bytes
      between coalesced ranges included and, once a `get`, each `key` source's value the reader
      holds whole to read a range of it, and those it builds its value from).
    - `max_coalesce_gap`: the most bytes between two ranges of a source that a reader combines
      into one read, which it then fetches but returns to no value (spec §6.3
      <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#63-resolving-a-reference>,
      **Coalescing**). Within one `get` the reader combines the closest ranges first, and only
      while what the `get` fetches stays within `max_get_bytes`; 0 combines only ranges that
      touch, and fetches no byte between them.
    - `max_read_amplification`: how many times the bytes they ask for the reads of different
      values combined into one request may fetch, plus `max_coalesce_gap`: more saves requests,
      and fetches bytes no value returns.

    Rule 7 (unverifiable pins) has no option here: this reader always sees a
    response's headers, so every pin it is given can be checked.

    For example, to read only sources under one prefix, or to save a
    `refkv.ReferenceStore` whose references name an S3 bucket, which the
    archive's readers will read with a store registered for the bucket
    (`help(refkv.reader.Resolver)`):

        policy = refkv.Policy(prefixes=("https://data.example/archive/",))
        store = refkv.open("data.vzip", policy=policy)

        refs = refkv.ReferenceStore.from_virtualizarr(vds, registry=registry)
        refs.save_vzip("data.vzip", policy=refkv.Policy(schemes={"s3"}))

    `ReferenceStore.save_vzip` checks the sources it writes against a policy's
    URL rules too, `Policy()` by default, so an archive whose sources the default
    reader refuses fails when it is written, not when it is read. The limits on one
    `get` (rule 5) are each reader's: a writer does not hold a store to them.
    """

    schemes: frozenset[str] = frozenset()
    prefixes: tuple[str, ...] | None = None
    allow_file_hosts: bool = False
    allow_private_hosts: bool = False
    allow_unchecked_proxy: bool = False
    max_sources: int = MAX_SOURCES
    max_reads: int = MAX_READS
    max_get_bytes: int = MAX_GET_BYTES
    max_read_amplification: float = MAX_READ_AMPLIFICATION
    max_coalesce_gap: int = MAX_COALESCE_GAP
    max_format_entry: int = MAX_FORMAT_ENTRY
    # the prefixes as given, and each `file:` prefix as resolution spells its path, where that differs
    _spellings: tuple[str, ...] = field(init=False, repr=False, compare=False)
    # each `file:` prefix's real path, or None for one that has no local path
    _real_prefixes: tuple[str | None, ...] = field(init=False, repr=False, compare=False)

    def __post_init__(self) -> None:
        for name in ("max_sources", "max_reads", "max_get_bytes", "max_coalesce_gap", "max_format_entry"):
            limit = getattr(self, name)
            if isinstance(limit, bool) or not isinstance(limit, numbers.Integral) or not 0 <= int(limit) < 1 << 63:
                raise ValueError(f"Policy.{name} is a natural number below 2^63, not {limit!r}")
        amplification = self.max_read_amplification
        try:
            finite = (not isinstance(amplification, bool) and isinstance(amplification, numbers.Real)
                      and math.isfinite(float(amplification)) and amplification >= 0)
        except OverflowError:  # an int past a float's range
            finite = False
        if not finite:
            raise ValueError(f"Policy.max_read_amplification is a finite number of at least 0, not {amplification!r}")
        prefixes = tuple(self.prefixes or ())
        files = [p for p in prefixes if _scheme(p) == "file"]
        spelled = (self._file_prefix(p, real=False) for p in files)
        object.__setattr__(self, "_spellings", tuple(dict.fromkeys(
            [*prefixes, *(p for p in spelled if p is not None)])))
        object.__setattr__(self, "_real_prefixes", tuple(self._file_prefix(p, real=True) for p in files))

    def _file_prefix(self, prefix: str, *, real: bool) -> str | None:
        """A `file:` `prefix` as resolution spells a local path's URI (spec §5
        <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#5-source-table>), with its
        trailing `/` kept, and with links followed if `real`. None if it has no local path, as
        when it names a host that `allow_file_hosts` does not allow, so nothing matches it."""
        try:
            path = file_path(prefix, allow_host=self.allow_file_hosts)
            target = file_uri(_real_path(path) if real else path)
        except ValueError:
            return None
        return target + "/" if prefix.endswith("/") and not target.endswith("/") else target

    def check(self, url: str, *, registered: bool = False) -> None:
        """Raise ResolutionError unless rules 1 and 2 allow `url`, and rule 3 allows its host as
        written (an IP literal, or `localhost`).

        `registered`: the application registered a store for a prefix of `url`
        (`registry=`), which allows it under rule 1 whatever its scheme, except
        a `file:` URL, which needs `file` in `schemes`. A prefix list (rule 2) still
        decides alone, and rule 3, and the refusal of a `file:` URL's host without
        `allow_file_hosts`, still apply."""
        self.check_file_host(url)
        if self.prefixes is not None:
            if not any(matches_prefix(url, p) for p in self._spellings):
                raise ResolutionError(f"{url}: not under an allowed URL prefix (spec §6.7 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>)")
        else:
            s = _scheme(url)
            allowed = {_scheme(x + ":") for x in self.schemes}
            if s == "file":
                if s not in allowed:
                    directory = url.rpartition("/")[0] + "/"
                    raise ResolutionError(
                        f"{url}: an archive reads a local file only when it is allowed: pass "
                        f"policy=refkv.Policy(prefixes=({directory!r}, 'https://')) for these files, or "
                        f"schemes={{'file'}} for every local file "
                        f"(spec §6.7 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>)")
            elif s != "http" and not registered and s not in allowed:
                raise ResolutionError(
                    f"{url}: the scheme {s!r} is not allowed "
                    f"(spec §6.7 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>). "
                    + scheme_remedy(url))
        self.check_host(url)

    def check_file_host(self, url: str) -> None:
        """Raise ResolutionError if `url` is a `file:` URL whose host `allow_file_hosts` does not
        allow (spec §5 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#5-source-table>)."""
        if _scheme(url) == "file" and not self.allow_file_hosts:
            try:
                host = urlsplit(url).netloc
            except ValueError:
                host = ""
            if host.lower() not in ("", "localhost"):
                raise ResolutionError(
                    f"{url}: a file: URL with the host {host!r} (a UNC path) reads over the "
                    f"network, which the reader does not do without allow_file_hosts=True "
                    f"(spec §5 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#5-source-table>)")

    def check_file(self, url: str, fd: int | None = None) -> None:
        """Raise ResolutionError unless the file a `file:` `url` that `check` allowed reads is under
        an allowed prefix once symbolic links are followed (spec §6.7
        <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy> rule 2). Without a
        prefix list, there is nothing to stay under.

        `fd`: the file the reader opened at `url`, which is the file checked, so that a link
        swapped in after a check is not followed. Its real path is the system's for it, where the
        system says (macOS, Linux); elsewhere it must be the file at the real path of `url`."""
        if self.prefixes is None:
            return
        real = file_uri(_real_path(file_path(url, allow_host=self.allow_file_hosts), fd))
        if any(t is not None and matches_prefix(real, t) for t in self._real_prefixes):
            return
        raise ResolutionError(
            f"{url}: its real path {real} is not under an allowed prefix "
            f"(spec §6.7 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>)")

    def check_host(self, url: str) -> None:
        """Raise ResolutionError unless rule 3 allows the host of an http(s) `url` as
        it is written: an IP literal by its class, `localhost` as loopback. A name
        passes here; the reader checks each address it resolves to
        (`check_address`). Rules 1 and 2 are not applied, so this is the check
        for the archive's own URL, which the application chose, and its
        redirects."""
        if _scheme(url) == "http":
            try:
                host = urlsplit(url).hostname
            except ValueError:
                host = None
            c = host_class(host) if host else None
            if c is not None:
                self._check_class(url, c)

    def check_address(self, url: str, address: str) -> None:
        """Raise ResolutionError unless rule 3 lets the reader connect to `address` for `url`."""
        self._check_class(url, address_class(address), address)

    def _check_class(self, url: str, c: str, address: str | None = None) -> None:
        if c == PUBLIC or self.allow_private_hosts:
            return
        at = f" (at {address})" if address else ""
        raise ResolutionError(f"{url}: the host{at} is a {c} address, which the reader does not "
                              f"reach without allow_private_hosts=True (spec §6.7 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>)")
