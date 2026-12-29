# ATIF v2.0's JSON Schemas

The ATIF document's schemas, from [ATIF](https://github.com/harbor-framework/atif)
v2.0. They're copies of `spec/v2.0/schema/` at the
[`python-v2.0.0`](https://github.com/harbor-framework/atif/tree/python-v2.0.0/spec/v2.0/schema)
tag, the release of the `atif` package the Python SDK depends on, under ATIF's
Apache 2.0 license, with their descriptions and comments trimmed. Leave the
rest as it is.

eac checks every `ATIF-v2.0` document against them, and `protocol.schema.json` refers to
them for the document's parts. They're copied rather than fetched because their
`$id`s, under `https://atif.dev/schema/v2.0/`, aren't served, and they refer to
each other by them.

To follow a newer ATIF release, replace these files with its, trim their
descriptions and comments the same way, update the tag here, `ATIF_VERSION` in
`atif.rs` and the Python SDK's `atif` dependency, then run
`make schema-generate` and `make cli-test`.
