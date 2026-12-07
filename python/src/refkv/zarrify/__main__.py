import contextlib
import json
import sys
import traceback

from refkv._core import LIMITS, check_limits
from refkv.errors import BudgetExceeded, ResolutionError
from refkv.host import WORKERS
from refkv.host.beside import scope_keys
from refkv.host.inputs import is_store
from refkv.host.planner import url_scheme
from refkv.layouts import Layout, LayoutFailed, LayoutUsageError
from refkv.policy import Policy
from refkv.zarrify import Failed, Rejected, zarrify

# the store kinds, in the words of `vzip convert`'s usage (rust/refkv-cli/src/main.rs)
STORES = ("a Zarr v3, Zarr v2, OME-Zarr 0.4 or N5 store, a Neuroglancer precomputed volume, a Sentinel-2 .SAFE "
          "directory, or a store of safetensors files")
USAGE = ("usage: refkv zarrify <url or path> <out.vzip> [--url <source url>] [--checksums]"
         " [--allow-private-hosts] [--scope PATH ...] [--connections N] [--byte-cost SECONDS_PER_MB] [--workers N]"
         " [--limit NAME=N ...] [--layout NAME [--layout-options JSON]] [--format vzip|phkv]\n"
         "(--format chooses the container: a vzip archive, the default, or a phkv store, the draft binding;\n"
         f"a URL ending in / or a directory is {STORES}; a directory needs --url;\n"
         "a Hugging Face Hub URL https://huggingface.co/<owner>/<repo>/tree/<rev>/ is listed at its commit,\n"
         "at HF_ENDPOINT's Hub if set;\n"
         f"a store's documents are read by up to N requests at a time, default {WORKERS};\n"
         "--limit sets a limit of the budget an input that passes it is rejected by: one of refkv's own, "
         f"{', '.join(n for n in LIMITS if '.' not in n)}, or a profile's, named after it, <profile>.<name>;\n"
         "--layout names a plugin, which writes the whole output (spec/layout.md))")


def _take(args: list[str], flag: str) -> str | None:
    """The value of `flag VALUE` in `args`, removed from it; None without one."""
    if flag not in args:
        return None
    i = args.index(flag)
    if i + 1 >= len(args):
        raise LayoutUsageError(f"{flag} needs a value")
    value = args[i + 1]
    del args[i:i + 2]
    if flag in args:
        raise LayoutUsageError(f"{flag} given twice: a call names one plugin layout")
    return value


def _limits(args: list[str]) -> dict[str, int] | None:
    """The limits each `--limit NAME=N` sets (spec/zarrify.md §1.10
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>), removed from `args`;
    ValueError for a value that is not NAME=N, N a whole number below 2^64 in ASCII digits, a NAME
    that is no limit refkv has (the core's message, `refkv._core.check_limits`), or a limit set
    twice."""
    limits: dict[str, int] = {}
    while "--limit" in args:
        i = args.index("--limit")
        if i + 1 >= len(args):
            raise ValueError("--limit needs NAME=N")
        name, eq, value = args[i + 1].partition("=")
        if not eq or not (value.isascii() and value.isdecimal()) or int(value) >= 1 << 64:
            raise ValueError(f"--limit {args[i + 1]!r}: not NAME=N, N a whole number below 2^64")
        try:
            check_limits([name])
        except ValueError as e:
            raise ValueError(f"--limit {args[i + 1]!r}: {e}") from None
        if name in limits:
            raise ValueError(f"--limit {name} given twice")
        limits[name] = int(value)
        del args[i:i + 2]
    return limits or None


def _no_duplicates(pairs: list[tuple[str, object]]) -> dict[str, object]:
    """An object of JSON's members, refusing one named twice (json.loads's object_pairs_hook)."""
    keys = [k for k, _ in pairs]
    if len(keys) != len(set(keys)):
        raise ValueError(f"an object holds a member twice: {min(k for k in keys if keys.count(k) > 1)!r}")
    return dict(pairs)


def _layout(args: list[str]) -> Layout | None:
    """The plugin layout `--layout` and `--layout-options` ask for, removed from `args`."""
    name = _take(args, "--layout")
    text = _take(args, "--layout-options")
    if text is None:
        return None if name is None else Layout(name)
    if name is None:
        raise LayoutUsageError("--layout-options without --layout")
    try:
        value = json.loads(text, object_pairs_hook=_no_duplicates)
    except (ValueError, RecursionError) as e:
        raise LayoutUsageError(f"--layout-options: not JSON: {e}") from e
    if not isinstance(value, dict):
        raise LayoutUsageError("--layout-options: not a JSON object")
    return Layout(name, value)


def main(argv: list[str]) -> int:
    """Zarrifies the input `argv` names into the archive it names; the exit status: 0, 1 for a
    failure (such as a source the reader policy refuses), 2 for a usage error, 3 for an input
    rejected. `-h` or `--help` prints the usage to stdout."""
    args = list(argv)
    if "-h" in args or "--help" in args:
        print(USAGE)
        return 0
    url = None
    # spec/refkv.md §4.2 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#42-range>: reads every referenced byte
    checksums = "--checksums" in args
    if checksums:
        args.remove("--checksums")
    # spec/refkv.md §6.7
    # <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy> rule 3: an input on
    # a loopback or private host needs this (UNSAFE)
    private = "--allow-private-hosts" in args
    if private:
        args.remove("--allow-private-hosts")
    # spec/zarrify.md §1.9
    # <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>,
    # Scope: what the input may read besides itself, each --scope a path (the input: itself alone)
    scope: list[str] | None = None
    while "--scope" in args:
        i = args.index("--scope")
        scope = [*(scope or []), args[i + 1]]
        del args[i:i + 2]
    connections = byte_cost = None
    if "--connections" in args:  # requests at a time to a remote file (default 8)
        i = args.index("--connections")
        connections = int(args[i + 1])
        del args[i:i + 2]
    if "--byte-cost" in args:  # seconds per MB the read planner charges for bytes fetched (default 0.1)
        i = args.index("--byte-cost")
        byte_cost = float(args[i + 1]) * 1e-6
        del args[i:i + 2]
    if "--url" in args:
        i = args.index("--url")
        url = args[i + 1]
        del args[i : i + 2]
    fmt = "vzip"
    if "--format" in args:
        i = args.index("--format")
        fmt = args[i + 1] if i + 1 < len(args) else ""
        del args[i : i + 2]
        if fmt not in ("vzip", "phkv"):
            print(f"unknown --format {fmt!r}: vzip or phkv\n{USAGE}", file=sys.stderr)
            return 2
    try:
        limits = _limits(args)
    except ValueError as e:
        print(f"usage error: {e}", file=sys.stderr)
        return 2
    workers = WORKERS
    if "--workers" in args:
        i = args.index("--workers")
        workers = int(args[i + 1])
        del args[i : i + 2]
    try:
        layout = _layout(args)
    except LayoutUsageError as e:
        print(f"usage error: {e}", file=sys.stderr)
        return 2
    if len(args) != 2:
        print(USAGE, file=sys.stderr)
        return 2
    # a local directory, by its path or file: URL: an archive naming its file: URLs, as zarrify does
    # by default, is one whose readers refuse its sources unless they allow them
    if url is None and url_scheme(args[0]) in (None, "file") and is_store(args[0]):
        print("a local directory needs --url, the store URL (ending in /) it is served from",
              file=sys.stderr)
        return 2
    if scope is not None:  # before anything is read
        if is_store(args[0]):
            print("a store input reads the objects its listing gives: --scope is for a file input", file=sys.stderr)
            return 2
        try:
            scope_keys(args[0], scope)
        except ValueError as e:
            print(e, file=sys.stderr)
            return 2
    policy = Policy(allow_private_hosts=private)
    try:
        store = zarrify(args[0], url, checksums=checksums, policy=policy,
                        connections=connections, byte_cost=byte_cost, workers=workers,
                        scope=scope, layout=layout, limits=limits)
    except LayoutUsageError as e:
        print(f"usage error: {e}", file=sys.stderr)
        return 2
    except LayoutFailed as e:  # the plugin's error, not the input's
        if e.__cause__ is not None:  # the plugin's own frames, for its author
            with contextlib.suppress(Exception):  # an exception type whose attributes raise: the line below suffices
                traceback.print_exception(e.__cause__, file=sys.stderr)
        print(f"error: {e}", file=sys.stderr)
        return 1
    except BudgetExceeded as e:  # a limit the caller may raise
        print(f"rejected: {e}; --limit {e.limit}=N raises it", file=sys.stderr)
        return 3
    except Rejected as e:
        print(f"rejected: {e}", file=sys.stderr)
        return 3
    except (ResolutionError, Failed) as e:  # the reader policy refused the source; or no output fits
        print(f"error: {e}", file=sys.stderr)
        return 1
    try:  # the archive's sources are checked against the policy the input was read under
        (store.save_phkv if fmt == "phkv" else store.save_vzip)(args[1], policy=policy)
    except ResolutionError as e:  # a source a reader under that policy could not read
        print(f"error: {e}", file=sys.stderr)
        return 1
    print(json.dumps(store.info))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
