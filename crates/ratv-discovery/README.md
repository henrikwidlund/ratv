# ratv-discovery

mDNS discovery of Apple TV devices.

- DNS message encoding and parsing.
- Queries for multicast (IPv4 and IPv6) or for one host.
- Groups records from many answers into devices, with their services and TXT
  records.
- `Device` has getters that read TXT values, for example `model`,
  `os_version`, `airplay_password_required` and `pairing_disabled`.

The crate does no I/O.

Most users want the [`ratv`](https://crates.io/crates/ratv) crate, which runs
this crate with tokio.

Minimum supported Rust version: 1.100.

## License

MIT or Apache-2.0. You can choose one.
