"""What an input is (spec/zarrify.md §1.2
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>): a store or a file
(`is_store`), and the local path a `file:` URL names (`local_path`), by the Rust core's rules
(`refkv_core::host::input`)."""

from __future__ import annotations

import os
from pathlib import Path

from refkv._rules import rule
from refkv.policy import Policy
from refkv.uri import file_path


def local_path(location: str, policy: Policy | None = None) -> str:
    """The local path a `file:` URL `location` names, which zarrify reads as it reads that path,
    whether or not a store is registered for `file:` URLs (§1.2
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>); any other `location` as
    it is. Raises `refkv.errors.ResolutionError` for a `file:` URL with a host (a UNC path) that
    `policy` (default `Policy()`) does not allow, and ValueError for one that names no local path."""
    if location[:5].lower() != "file:":  # `file:///x`, or RFC 8089's minimal form `file:/x`
        return location
    policy = policy or Policy()
    policy.check_file_host(location)
    try:
        return file_path(location, allow_host=policy.allow_file_hosts)
    except ValueError as e:
        raise ValueError(f"{location}: {e}") from None


def is_store(location: str) -> bool:
    """Whether `location` is a store input (§1.2
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>): a URL (not a `file:` one)
    whose path ends in `/`, or a local directory, by its path or its `file:` URL (the core's
    `refkv_core::host::input`, under the default policy's `file:` rules)."""
    try:
        location.encode("utf-8")
    except UnicodeEncodeError:  # a local path not in UTF-8 (surrogate-escaped), which no URL is
        return Path(location).is_dir()
    try:
        r = rule("input", location=location, windows=os.name == "nt", allow_file_hosts=False)
    except ValueError:  # a `file:` URL that names no local path: read as a file, which fails there
        return False
    if r["kind"] != "local":
        return r["kind"] == "store"
    return Path(r["path"]).is_dir()
