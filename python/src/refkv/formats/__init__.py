"""The Python code of one format each: `refkv.formats.<m>`, `<m>` the format's name with `-` as `_`
(tools/paths.py, "python"). A format's package imports no other format's, nor `refkv.zarrify` or
`refkv.build`, and its `__init__` is empty, so that finding its modules imports nothing optional.
Shared code finds a format's modules by discovery, never by naming the format: every format's
`hooks` module's functions (`refkv._modules.format_hooks`), or the `store_form` module of the
profile at hand (`format_module`)."""
