# Schemas

JSON Schemas for data that third-party tools can consume. 

`make schema-generate` generates Rust and other SDK language-specific models from them. `make schema-check` fails if one is out of date, so don't edit them by hand.

| File | Describes | Defined in |
|---|---|---|
| [`results.schema.json`](results.schema.json) | `results/<dataset>.json` in a run's directory: one dataset's results from one run | [`core/src/eac/run/results.rs`](../core/src/eac/run/results.rs) |

External tools that use eval results should read only the `results.schema.json` file. Any nested schemas within [/core](/core) belong to eac and changes freely.

