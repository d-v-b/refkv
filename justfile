# refkv. Run `just` to list recipes; `just python::build`, `just js::test`,
# `just impls::rust::build` and so on reach the packages' own justfiles.

set shell := ["bash", "-euo", "pipefail", "-c"]

mod python
mod js
mod impls "conformance/impls"

# Where the repository keeps each kind of file (tools/paths.py): `<kind> <format>` prints a format's
# path, relative to the root, `<kind> '*'` the glob of every format's, and `<name>` a shared
# location. It needs only the standard library, so it syncs no environment
paths := "uv run --no-project python tools/paths.py"

idr_tiff := "https://ftp.ebi.ac.uk/pub/databases/IDR/idr0096-tratwal-marrowquant/20210609-ftp-ome-tiffs/4000_d11_m5_LT_2%20(20x_01).ome.tiff"

[private]
default:
    @just --list --list-submodules

# Test the Python package (python/src/refkv; it zarrifies every format of docs/zarrify/README.md with the Rust core, built first):
# pyproject.toml's testpaths, the package's tests and each format's
test *args: ir-build
    uv run pytest -q {{args}}

# DuckDB and polars, which refkv's environments do not install, come unpinned, as in the example's
# own script metadata. `uv run --with` layers them on .venv for `python`, not for .venv's `pytest`
# script, under which the tests would skip and pass: keep `python -m pytest`.
# Test the example of docs/manifest-audit.md with DuckDB and polars (`just test` skips its tests)
manifest-audit-test: ir-build
    uv run --no-sync --with duckdb --with polars python -m pytest -q python/tests/test_docs.py -k manifest_audit

# Fetch the Bio-Formats jar the VSI tests compare with (formats/vsi/tests/bioformats_fetch.py; network,
# unless the user's cache holds it): the tests fetch it themselves where this was not run
bioformats-fetch:
    uv run python formats/vsi/tests/bioformats_fetch.py

# Build refkv (python/: the package, with its bindings to the IR core rust/refkv-core, the
# parsers, the read planner and the projections, as the module refkv._core) into
# the workspace's environment: `uv sync` (and `uv run`) build it with maturin, in release, and
# again whenever the bindings, the core's Rust sources or its source models change
# (python/pyproject.toml's cache-keys)
ir-build:
    uv sync -q --locked

# Build the IR core for the browser (wasm32, without the Python bindings) and run its file
# parsers, on one fixture of each file profile of the registry (tools/profiles.py sample),
# and its Zarr v2 and N5 store formats, from Node
ir-wasm:
    rust/refkv-core/wasm/build.sh
    node rust/refkv-core/wasm/run.mjs $(uv run python tools/profiles.py sample)
    node rust/refkv-core/wasm/store.mjs "$({{paths}} fixtures zarr2)/zarr2_hierarchy" > /dev/null
    node rust/refkv-core/wasm/store.mjs --format n5 "$({{paths}} fixtures n5)/n5_cosem" > /dev/null

# Test the IR core (Rust) and its Python host (after ir-build): python/tests/ir and each format's tests
ir-test *args: ir-rust-test ir-build
    uv run pytest -q python/tests/ir "$({{paths}} formats)" {{args}}

# Test the IR core's Rust crate (with its features zarrs and arrow, which only tests and the
# Python bindings enable), and build its Python bindings' crate (rust/refkv-python) alone
ir-rust-test:
    cargo test --release --features zarrs,arrow --manifest-path rust/refkv-core/Cargo.toml
    cargo test --release --manifest-path rust/refkv-uri/Cargo.toml
    cargo test --release --manifest-path rust/refkv-uri-wasm/Cargo.toml
    just python::cargo-test

# Test the vzip archive writer (rust/refkv-vzip), the phkv store's reader and writers
# (rust/refkv-phkv), and the `vzip convert` CLI (rust/refkv-cli), and build the CLI
# (rust/target/release/vzip)
cli-test:
    cargo test --release --manifest-path rust/refkv-vzip/Cargo.toml
    cargo test --release --manifest-path rust/refkv-phkv/Cargo.toml
    cargo test --release --manifest-path rust/refkv-cli/Cargo.toml
    cargo build --release --manifest-path rust/refkv-cli/Cargo.toml

# Convert the fixture corpus with `python -m refkv.zarrify` and with the Rust CLI, from local
# paths and over HTTP (a server on 127.0.0.1), with and without --checksums, and check that both
# give the same archives, byte for byte (rust/refkv-cli/tests/identical.py; e.g. `--only nd2`)
cli-identical *args: ir-build
    cargo build --release --manifest-path rust/refkv-cli/Cargo.toml
    uv run python rust/refkv-cli/tests/identical.py {{args}}

# Benchmark phkv against vzip on local files and over HTTP: requests, bytes and latency
# (rust/refkv-phkv/bench/README.md; e.g. `just phkv-bench --sizes 1000 10000 --rtt-ms 20`)
phkv-bench *args: ir-build
    cargo build --release --example bench --manifest-path rust/refkv-phkv/Cargo.toml
    uv run python rust/refkv-phkv/bench/bench.py {{args}}

# Run every offline test: the Python reference, the browser code, the independent implementations,
# and the Rust CLI against the Python one
test-all: test js::test impls::test cli-test cli-identical

# Type-check the browser code
check: js::typecheck

# Check the package without its extras, and with only the zarr extra (`just python::check`):
# pass the Python of an environment where only `pip install python/` (or
# `pip install 'python/[zarr]'`, with mode=zarr) was run (default: a fresh one of each); a
# relative path is the current directory's
base-install-check python="" mode="":
    just python::check {{quote(if python == "" { "" } else { absolute_path(python) })}} {{quote(mode)}}

# Run the example of docs/virtual-datasets.md on NOAA's data (network: 1 to 1.5 minutes,
# 50 MB), in a temporary directory
example-oisst:
    cd "$(mktemp -d)" && uv run --project "{{justfile_directory()}}" python "{{justfile_directory()}}/docs/examples/oisst.py"

# Compare refkv's VirtualiZarr parser (refkv.experimental_virtualizarr) with VirtualiZarr's own
# parsers on generated fixtures (conformance/virtualizarr/test_parity.py); each open gap of issue
# #271 is a strict xfail.
# It runs in .venv-parity, with the tiff-parity group, which the other recipes' .venv leaves out
virtualizarr-parity *args:
    UV_PROJECT_ENVIRONMENT=.venv-parity uv run --locked --group tiff-parity pytest -q conformance/virtualizarr {{args}}

# Check that zarrify makes of every input of the fixture corpus the output the committed manifest
# records (tools/digest.py: a digest of each output's entries, source table,
# placement and summary, with and without checksums, or the error that refuses the input); with
# `--format <format>`, only that format's
outputs-check *args: ir-build
    uv run python tools/digest.py {{args}}

# Rewrite the manifest of outputs, after a change that is meant to alter them: commit it with the
# change, so that its diff names the inputs whose outputs changed; with `--format <format>`, only
# that format's manifests
outputs-update *args: ir-build
    uv run python tools/digest.py --update {{args}}

# Check that every section reference ("§n") is a link to a heading that exists, whose number is
# the "§n"'s, and test the check; that what derives from the profile registry
# (formats/*/profile.json), and the documents' generated tables, are current; and that each
# format document's changelog is in spec/zarrify.md's form, and, with a base (`just sections
# origin/main`), records every change to the document since it (tools/changelog.py); and that
# every proposal in design/proposals/ has a dated status line (tools/proposals.py); and test
# the repository's paths (tools/paths.py)
sections base="":
    uv run pytest -q tools
    uv run python tools/sections.py check
    uv run python tools/profiles.py check
    uv run python tools/blocks.py check
    uv run python tools/tables.py check
    uv run python tools/proposals.py check
    uv run python tools/stored_formats.py check
    uv run python tools/versions.py check
    uv run python tools/changelog.py check {{ if base != "" { "--base " + base } else { "" } }}

# Lint every Python file of the repository with ruff (pyproject.toml's [tool.ruff]: every rule, less
# the ones it names with their reasons)
lint:
    uv run ruff check .

# Type-check every Python file of the repository with pyrefly (pyproject.toml's [tool.pyrefly]: the strict
# preset for the package; the tests and scripts checked with what they leave unannotated as Any)
typecheck:
    uv run pyrefly check

# Run before every push what CI's `sections` job runs (.github/workflows/ci.yml): the section checks
# against a freshly fetched origin/main, lint and typecheck; and the documentation site's build
# (.github/workflows/docs.yml)
preflight:
    git fetch --no-tags origin main
    just sections origin/main
    just lint
    just typecheck
    just docs

# Build the documentation site into docs-site/_build (docs-site/conf.py: the repository's Markdown,
# its cross-format blocks rendered from the profile registry), failing on any warning, such as a
# link to a heading that does not exist; from scratch (-E), as CI builds it, since an incremental
# build does not read again the documents that did not change
docs:
    uv run sphinx-build -q -E -W --keep-going -j auto -c docs-site . docs-site/_build

# Build the documentation site and serve it at http://localhost:8000
docs-serve: docs
    uv run python -m http.server -d docs-site/_build 8000

# Regenerate what derives from the profile registry, formats/<name>/profile.json (the one
# place a profile's identity is written, one file per profile): the Python package's profile
# classes, and its entry points; and the documents' tables written from a machine-readable source
# (tools/tables.py: each format's CMO type, from the registry; spec/stored-array.md's codecs,
# from the Rust core's list). The documents' cross-format blocks are rendered by `just docs`
profiles:
    uv run python tools/profiles.py
    uv run python tools/tables.py

# Create a new format's directories (tools/new_format.py): formats/<format>/ and its Rust module's,
# each directory below them that tools/paths.py's templates name, and no file; then print where the
# files go. It refuses a name longer than 64 characters or that the registry would refuse, one whose
# modules would clash with a crate's, a fixture group's or a module's of the core or the tests, and a
# format that exists
new-format format:
    uv run --no-project python tools/new_format.py "{{format}}"

# Run the spec/bindings/vzip.md conformance suite against the three independent implementations
# (conformance/impls/README.md). It fails on a failure that conformance/vzip/known_gaps.json does not
# list, and on a gap listed there that no longer fails
conformance out="conformance/results/latest": impls::build
    uv run python conformance/vzip/run.py --out {{out}} --known-gaps conformance/vzip/known_gaps.json \
        --impl rust=conformance/impls/rust/vzip --impl typescript=conformance/impls/typescript/vzip --impl python=conformance/impls/python/vzip

# Run the spec/bindings/phkv.md conformance suite (conformance/phkv/HARNESS.md): the reference
# implementation (the Rust core, through Python) and the JavaScript one, which reads only HTTP
# sources, with the reference writing its own sections stored, then DEFLATE-compressed; then both with
# Zstandard sections, which the JavaScript one cannot read (a listed gap), the reference's default.
# Known gaps are in conformance/phkv/known_gaps.json and known_gaps_zstd.json.
# The JavaScript one reads the URI code's wasm, which `js::wasm` builds.
# (On Windows, add --no-files to each run: the oracle's file: URLs are POSIX's.)
# Each run starts even if one before it failed, so that a failing night still reports all three;
# the recipe fails if any did.
conformance-phkv out="conformance/results/phkv": js::wasm
    #!/usr/bin/env bash
    set -uo pipefail
    status=0
    uv run python conformance/phkv/run.py --out {{out}}/stored --known-gaps conformance/phkv/known_gaps.json \
        --ref "uv run python -m refkv.phkv.cli --allow-private-hosts --section-codec none" \
        --impl ref="uv run python -m refkv.phkv.cli --allow-private-hosts --section-codec none" \
        --impl js="node --no-warnings conformance/phkv/impls/js/cli.ts --allow-private-hosts" \
        --no-file-sources js || status=1
    uv run python conformance/phkv/run.py --out {{out}}/deflate --known-gaps conformance/phkv/known_gaps.json \
        --ref "uv run python -m refkv.phkv.cli --allow-private-hosts --section-codec deflate" \
        --impl ref="uv run python -m refkv.phkv.cli --allow-private-hosts --section-codec deflate" \
        --impl js="node --no-warnings conformance/phkv/impls/js/cli.ts --allow-private-hosts" \
        --no-file-sources js || status=1
    uv run python conformance/phkv/run.py --out {{out}}/zstd --known-gaps conformance/phkv/known_gaps_zstd.json \
        --ref "uv run python -m refkv.phkv.cli --allow-private-hosts" \
        --impl ref="uv run python -m refkv.phkv.cli --allow-private-hosts" \
        --impl js="node --no-warnings conformance/phkv/impls/js/cli.ts --allow-private-hosts" \
        --no-file-sources js || status=1
    exit $status

# Regenerate the synthetic files and stores in formats/<format>/fixtures: every generator
# formats/<format>/generators/write_*.py but those with a line `# fixtures: on demand`, which need
# the network or other tools (the line says which): `just fixtures-of <format>` runs those
fixtures:
    #!/usr/bin/env bash
    set -euo pipefail
    for g in $({{paths}} generators '*')/write_*.py; do
        if grep -q '^# fixtures: on demand' "$g"; then continue; fi
        uv run python "$g"
    done

# Regenerate one format's fixtures: formats/<format>/generators/write_*.py
fixtures-of format:
    for g in "$({{paths}} generators {{format}})"/write_*.py; do uv run python "$g"; done

# Regenerate the fixtures twice and check that both runs give the same bytes, and the committed ones
fixtures-check:
    #!/usr/bin/env bash
    set -euo pipefail
    # the files of every fixture directory (a format's, and a group's; no path has a space), which
    # are listed after each run, so that one a generator made is seen
    sums() { find "$@" -type f -print0 | LC_ALL=C sort -z | xargs -0 shasum -a 256; }
    committed="$({{paths}} each fixtures) $({{paths}} each generators)"  # one a generator deletes too
    just fixtures > /dev/null
    fixtures="$({{paths}} each fixtures)"
    first="$(sums $fixtures)"
    sleep 2  # past a one-second timestamp
    just fixtures > /dev/null
    fixtures="$({{paths}} each fixtures)"
    if [ "$first" != "$(sums $fixtures)" ]; then
        diff <(echo "$first") <(sums $fixtures) >&2 || true
        echo "fixtures-check: two runs of the generators differ" >&2
        exit 1
    fi
    # the fixtures, as they were and as they are, and every format's other files (its generators,
    # conformance/, tests/ ...), which a generator must not write in: no change and no file
    # untracked under formats/, one .gitignore ignores included (a *.vzip, a build/), but for the
    # Python caches it names that running a generator writes (__pycache__/, *.py[oc]) (a tree
    # with edits of its own there fails too)
    fixtures="$committed $fixtures $({{paths}} formats)"
    caches=(':(exclude,glob)**/__pycache__/**' ':(exclude,glob)**/*.py[oc]')
    if [ -n "$(git status --porcelain --ignored --untracked-files=all -- $fixtures "${caches[@]}")" ]; then
        git diff --stat -- $fixtures >&2
        git status --short --ignored --untracked-files=all -- $fixtures "${caches[@]}" >&2
        echo "fixtures-check: the generators' output differs from the committed fixtures, or a file is under formats/ that is not committed (a generator's, or one of the tree's own, an ignored one included: delete it)" >&2
        exit 1
    fi

# Regenerate the conventions' JSON schemas (tools/generate_schemas.py, from each formats/<p>/source-metadata.py)
# and check that they are the committed ones
schemas-check:
    #!/usr/bin/env bash
    set -euo pipefail
    schemas="$({{paths}} schema '*')"
    uv run python tools/generate_schemas.py > /dev/null
    if [ -n "$(git status --porcelain -- "$schemas")" ]; then
        git status --short -- "$schemas" >&2
        echo "schemas-check: tools/generate_schemas.py's output differs from the committed schemas" >&2
        exit 1
    fi

# Run every format's example, formats/<format>/docs/example.py, against this checkout's code and
# environment (network), each figure saved as <dir>/<format>.png; the scripts' PEP 723 headers
# are not used (examples-standalone runs the scripts as a user does)
examples dir="examples-out": ir-build
    #!/usr/bin/env bash
    set -euo pipefail
    root="$PWD"
    docs="$({{paths}} docs '*')"
    mkdir -p "{{dir}}" && cd "{{dir}}"
    failed=()  # every example runs; the recipe fails after, naming the ones that failed
    for f in "$root"/$docs/example.py; do
        echo "== $f"
        MPLBACKEND=Agg uv run --project "$root" --with matplotlib python "$f" || failed+=("$f")
    done
    if [ ${#failed[@]} -gt 0 ]; then printf "failed: %s\n" "${failed[@]}"; exit 1; fi

# Run every format's example as a user does, `uv run --script <script>`, each in the environment its PEP 723
# header gives but with this checkout's refkv (network; a Rust toolchain), each figure saved as
# <dir>/<format>.png; one that fails twice, or runs past its limit, fails the recipe, an outage of its server too (tools/examples.py)
examples-standalone dir="examples-out":
    uv run --no-project python tools/examples.py "{{dir}}"

# Store one virtual dataset as kerchunk JSON, kerchunk Parquet, Icechunk and vzip, and read each over HTTP (see design/comparison/README.md)
compare-formats *args:
    uv run python design/comparison/compare.py {{args}}

# spec/zarrify.md: compare implementations on the corpus (network; e.g. `just compare --quick`)
compare *args:
    uv run python tools/compare.py conformance/results/zarrify {{args}}

# spec/zarrify.md: compare implementations on corrupted copies of the synthetic files
# `count` mutants of each fixture: 4, as the nightly job makes. Every profile's fixtures get mutants,
# about 2,550 inputs a copy, compared at about 170 a minute, so 10 would outlast the job's 2-hour timeout
compare-mutants count="4" seed="0" *args:
    rm -rf conformance/results/mutants
    python3 tools/mutate.py conformance/results/mutants {{count}} {{seed}}
    uv run python tools/compare.py conformance/results/mutants-out \
        --fixtures conformance/results/mutants {{args}}

# Compare this checkout's build of refkv with a commit's, input by input: the IR, the stored arrays, the
# description and the outputs (tools/compare_builds.py; e.g. `just compare-builds origin/main --mutants 4`)
compare-builds base *args: ir-build
    uv run python tools/compare_builds.py {{base}} {{args}}

# Tag each convention's version, as the post-merge workflow does (.github/workflows/tag-conventions.yml):
# `zarrify-<profile>-v<N>` for each profile of the registry at a version of 1 or more that has no
# tag, at the commit on main that set the version (tools/versions.py tag); version 0 has none.
# It pushes nothing: push a tag with `git push origin refs/tags/<tag>`
tag-conventions:
    #!/usr/bin/env bash
    set -euo pipefail
    branch="$(git rev-parse --abbrev-ref HEAD)"
    if [ "$branch" != "main" ]; then
        echo "tag-conventions: HEAD is on '$branch'; the convention tags are made on main" >&2
        exit 1
    fi
    python3 tools/versions.py tag

# Zarrify an image file (a URL or a path) or a store (a URL ending in "/") of any format of
# docs/zarrify/README.md into a vzip archive
zarrify src out:
    uv run python -m refkv.zarrify {{quote(src)}} {{quote(out)}}

# Regenerate the (untracked) example archives in design/experiments/out (network)
archives: archives-nd2 archives-idr

# Zarrify the public ND2 files of the corpus into design/experiments/out/nd2
archives-nd2:
    grep -v '^#' "$({{paths}} corpus nd2)" | grep . | while IFS='|' read -r url name _; do \
        uv run python -m refkv.zarrify "$url" "design/experiments/out/nd2/$name.vzip"; \
    done

# Zarrify the IDR idr0096 OME-TIFF (pinned, and unpinned for browsers) into design/experiments/out
archives-idr:
    mkdir -p design/experiments/out/ng_idr
    uv run python design/experiments/tiff_to_vzip.py {{quote(idr_tiff)}} design/experiments/out/idr0096_4000_d11_m5_LT_2.vzip
    uv run python design/experiments/tiff_to_vzip.py --no-pins {{quote(idr_tiff)}} \
        design/experiments/out/ng_idr/idr0096_4000_d11_m5_LT_2_unpinned.vzip

# Build and publish a demo to https://d-v-b.github.io/refkv-demo/ (see demo/pages.sh)
deploy-demo *args: js::build
    demo/pages.sh {{args}}
