"""Shared parts of the zarrifiers (spec/zarrify.md §1
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#1-introduction>, §2
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#2-the-zarr-layout>)."""

from __future__ import annotations

from refkv.entries import MAX_PAYLOAD
from refkv.errors import Rejected
from refkv.host.http import REDIRECTS, follow
from refkv.host.planner import STRONG_ETAG, UA, EtagLog
from refkv.ir.output import PAGE_SIZE, Output, Part, reading_own_files, reference_store
from refkv.profiles import CONVENTION_KEY, PROFILES, SOURCE_NODE, UUIDS, convention

# Re-exported where they were defined before they moved below `refkv.zarrify` (d-v-b/refkv#459),
# so that `refkv.ir`, `refkv.host` and `refkv.build` can import them without importing this package;
# the convention's facts are the profile registry's (`refkv.profiles`).
__all__ = ["CONVENTION_KEY", "MAX_PAYLOAD", "PAGE_SIZE", "PROFILES", "REDIRECTS", "SOURCE_NODE", "STRONG_ETAG",
           "UA", "UUIDS", "EtagLog", "Output", "Part", "Rejected", "convention", "follow", "reading_own_files",
           "reference_store"]
