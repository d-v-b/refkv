"""The layout `refkv.experimental-virtualizarr` (spec/layout.md
<https://github.com/d-v-b/refkv/blob/main/spec/layout.md>): a file presented as VirtualiZarr's own
parsers present it, so that code written against VirtualiZarr's parser of its format finds the
arrays, dimension names and attributes it expects. Its chunk references, chunk grids and codecs are
those of refkv's own output, and it writes none of refkv's declarations and no `refkv_source`
node. Each input's are made from its parser's description (and, where its module says so, the
IR) with its convention's routines (`refkv.routines`), with no output of refkv's: the layout
is that output's peer for every format it presents.
It writes its documents with `dump`, so it runs without the `layouts` extra. It is experimental:
its name, options and output can change in any release, with no deprecation period.

    python -m refkv.zarrify data.nc out.vzip --layout refkv.experimental-virtualizarr

The reference is VirtualiZarr 2.8.0, read profile by profile. Each profile the layout presents has a
`virtualizarr` module in its format's package (`refkv.formats.<m>.virtualizarr`, `<m>` the
profile's name with `-` as `_`), whose `write(parsed, token, **own)` presents an input of that profile, and
whose docstring says how, after which of VirtualiZarr's parsers, and where that parser's
presentation is a defect rather than a contract, so that the layout keeps refkv's. The layout finds
the modules by discovery (`formats` is the profiles it finds) the first time it is asked for its
writers, not when it is imported, as a profile's module imports what the writers share from
`_common` here, which imports this package first; so a profile is added or changed in its own
module alone.

A profile's module may also name options of its own in `OPTIONS`, each option's name and its
default, a JSON value: VirtualiZarr's options of that profile's parser that change what it
presents. The layout takes each beside `nonfinite`, of its default's type, and gives each profile's
writer its own (`own`) as keyword arguments, so that an option of one profile changes nothing for an
input of another. Profiles that name one option give it one default.

`check` finds no problem on its output but `json` at a document that holds a `NaN` or `Infinity`
token (only where a source attribute is not finite and `nonfinite` is `"token"`: zarr-python
writes those tokens, and VirtualiZarr's metadata is written by zarr-python). It copies nothing of
refkv's own output, so it is checked with no bases; given that output as a base, `check` would
report `copy` where a profile's module says so.
"""

import functools
from collections.abc import Callable, Mapping, Sequence

from refkv._modules import profile_modules
from refkv.pipeline.read import Parsed
from refkv.pipeline.values import Written


@functools.cache
def writers() -> Mapping[str, Callable[..., Written]]:
    """Each profile's writer, by the profile: its format's `virtualizarr` module's `write`."""
    return {profile: module.write for profile, module in profile_modules("virtualizarr").items()}


@functools.cache
def own_options() -> Mapping[str, Mapping[str, object]]:
    """Each profile's own options, by the profile: its format's `virtualizarr` module's `OPTIONS`,
    each option's name and default, empty where it has none."""
    modules = profile_modules("virtualizarr")
    return {profile: dict(getattr(module, "OPTIONS", {})) for profile, module in modules.items()}


@functools.cache
def defaults() -> Mapping[str, object]:
    """Every profile's own options (`own_options`), by name, with the default each gives it; a
    RuntimeError (refkv's bug, not the caller's: `plan` reports it as `LayoutFailed`) where two
    profiles give one option different defaults, or one names `nonfinite`."""
    found: dict[str, object] = {}
    for profile, options in own_options().items():
        for name, default in options.items():
            if name == "nonfinite" or (name in found and found[name] != default):
                raise RuntimeError(f"{VirtualiZarr.name}: the {profile} writer gives the option {name} the "
                                   f"default {default!r}, where the layout has {found.get(name, 'token')!r}")
            found[name] = default
    return found


class VirtualiZarr:
    name = "refkv.experimental-virtualizarr"

    @property
    def formats(self) -> Mapping[str, frozenset[int]]:
        """Version 0 of each profile a writer is found for."""
        return {profile: frozenset({0}) for profile in writers()}

    def options(self, given: Mapping[str, object]) -> dict[str, object]:
        """`{"nonfinite": "token"}` by default: whether a NaN or infinite attribute is a bare JSON
        token, as zarr-python writes it, or the text `"NaN"`, `"Infinity"` or `"-Infinity"`
        (`"text"`), which strict JSON readers parse; and each profile's own options (`defaults`),
        each its default where not given, and of its default's type where given."""
        own = defaults()
        unknown = sorted(set(given) - {"nonfinite", *own})
        if unknown:
            raise ValueError(f"unknown options {unknown}: {self.name} takes nonfinite (token or text)"
                             + "".join(f", {name}" for name in sorted(own)))
        nonfinite = given.get("nonfinite", "token")
        if nonfinite not in ("token", "text"):
            raise ValueError(f"nonfinite is token or text, not {nonfinite!r}")
        for name, default in own.items():
            if name in given and type(given[name]) is not type(default):
                raise ValueError(f"{name} is a {type(default).__name__}, as its default {default!r} is, "
                                 f"not {given[name]!r}")
        return {"nonfinite": nonfinite, **{name: given.get(name, default) for name, default in own.items()}}

    def write(self, inputs: Sequence[Parsed], options: Mapping[str, object]) -> Written:
        """The input as VirtualiZarr's parser of its format presents it, by its profile's module:
        made from the parser's description with the convention's routines, none from refkv's own
        output."""
        [parsed] = inputs
        writer = writers().get(parsed.profile)
        if writer is None:
            raise ValueError(f"{self.name} presents no {parsed.profile} input")
        # the canonical options name every one; a caller's own mapping may leave one out
        own = {name: options.get(name, default) for name, default in own_options()[parsed.profile].items()}
        return writer(parsed, options["nonfinite"] == "token", **own)
