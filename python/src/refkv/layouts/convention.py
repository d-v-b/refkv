"""The layout `refkv.convention`: refkv's own convention (spec/zarrify.md
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md>, spec/conventions.md
<https://github.com/d-v-b/refkv/blob/main/spec/conventions.md>), the output `zarrify` writes unless
a call names another layout. It is a projection of the input's IR, as a plugin's is, registered
under the entry-point group `refkv.layouts` beside them, named as they are, and every input's profile
is one it reads: `zarrify(location, layout=Layout("refkv.convention"))` writes what `zarrify(location)`
writes, and its option `layouts` is `zarrify`'s `layouts=`.

Unlike a plugin, it is given each input as the parse stage left it (`refkv.pipeline.parse.Parse`),
not as a `refkv.build.Parsed`, and writes the output the Rust core projected and sealed as it ran
(or, for a store form's profile, the output the store form joined): `refkv.pipeline.seal.seal`
makes that the store as it is. The output is made to be written (`written`), so that one that
would pass the payload limit only without its checksums fails (`refkv.errors.Failed`), as the
output it writes would.

    zarrify = parse_async -> Convention().write_async([parse], options) -> seal
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from typing import cast

from refkv import _sync
from refkv.ir.output import Output
from refkv.ir.store import StoreIrOutput
from refkv.pipeline.options import Dataset, Image
from refkv.pipeline.parse import Formed, Parse

__all__ = ["LAYOUTS", "Convention"]

LAYOUTS = ("image", "dataset")  # the names of the layouts its hierarchy may hold, the image's first


class Convention:
    """refkv's convention, as a layout (the module's docstring)."""

    name = "refkv.convention"
    formats = "*"

    def options(self, given: Mapping[str, object]) -> dict[str, object]:
        """`{"layouts": null}` by default, every layout the input's format has; or the layouts the
        hierarchy holds, by name, `["image"]` or `["image", "dataset"]` (`zarrify`'s `layouts`,
        `Image()` and `Dataset()`). The parse stage reads them, not `write`: it checks them against
        the input's profile before its run, whose projection takes them."""
        unknown = sorted(set(given) - {"layouts"})
        if unknown:
            raise ValueError(f"unknown options {unknown}: {self.name} takes layouts")
        layouts = given.get("layouts")
        if layouts is None:
            return {"layouts": None}
        if (not isinstance(layouts, list) or not all(isinstance(n, str) for n in layouts)
                or "image" not in layouts or not set(layouts) <= set(LAYOUTS)):
            raise ValueError(f"layouts is null or a list of {', '.join(LAYOUTS)} that holds image, not {layouts!r}")
        return {"layouts": [n for n in LAYOUTS if n in layouts]}

    def layouts(self, options: Mapping[str, object]) -> list[Image | Dataset] | None:
        """The layouts canonical `options` name, as the parse stage takes them (`zarrify`'s
        `layouts=`): None for every layout the input's format has."""
        names = options.get("layouts")
        if names is None:
            return None
        return [Image() if n == "image" else Dataset() for n in cast("list[str]", names)]

    def write(self, inputs: Sequence[Parse], options: Mapping[str, object]) -> Output | StoreIrOutput | Formed:
        """`write_async`, the caller's thread waiting for it (`refkv._sync.run`)."""
        return _sync.run(self.write_async(inputs, options))

    async def write_async(self, inputs: Sequence[Parse],
                          options: Mapping[str, object]) -> Output | StoreIrOutput | Formed:  # noqa: ARG002
        """The output of the one input `inputs` holds: the core's projection of its IR, sealed, or
        the output its store form joined. The layouts it holds are those its parse was given
        (`options`' are read by the parse stage)."""
        [parse] = inputs
        if parse.formed is not None:
            return parse.formed
        return await parse.output_async(written=True)
