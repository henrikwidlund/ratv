# MRP protobuf files

Apple's Media Remote Protocol messages. From
[bunatv](https://github.com/JarekToro/bunatv) by Jarek Toro (MIT, see
[`LICENSE-MIT-bunatv`](../LICENSE-MIT-bunatv)). A few fields come from tvOS
MediaRemote; a comment in the `.proto` file marks them.

`cargo run -p proto-gen` in the repository root creates
`crates/ratv-mrp/src/generated.rs` and `crates/ratv-mrp/src/payloads.rs` from
these files.
