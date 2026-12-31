# ratv-mrp

Apple Media Remote Protocol (MRP) messages and player state.

- Reads and writes length-prefixed protobuf messages.
- Builds the messages a remote control sends.
- Tracks now playing data, volume and output devices, and reads artwork.
- Feature `opus`: encodes PCM for Siri voice input.

The crate does no I/O.

The `.proto` files are from [bunatv](https://github.com/JarekToro/bunatv) by
Jarek Toro (MIT, see [`LICENSE-MIT-bunatv`](LICENSE-MIT-bunatv)); a few fields
come from tvOS MediaRemote. Other protocol details come from
[pyatv](https://github.com/postlund/pyatv) and our own tests on Apple TV
devices.

Most users want the [`ratv`](https://crates.io/crates/ratv) crate, which runs
this crate with tokio.

Minimum supported Rust version: 1.100.

## License

MIT or Apache-2.0. You can choose one. The `.proto` files come from bunatv.
Its MIT license in [`LICENSE-MIT-bunatv`](LICENSE-MIT-bunatv) also applies to
them and to the code made from them, whichever license you choose.
