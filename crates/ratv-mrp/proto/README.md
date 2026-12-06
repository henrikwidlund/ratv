# MRP protobuf files

Apple's Media Remote Protocol messages. From
[bunatv](https://github.com/JarekToro/bunatv) by JarekToro (MIT, from its
`package.json`).

`cargo run -p proto-gen` in the repository root creates
`crates/ratv-mrp/src/generated.rs` and `crates/ratv-mrp/src/payloads.rs` from
these files.
