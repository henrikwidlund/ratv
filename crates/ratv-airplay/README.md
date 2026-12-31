# ratv-airplay

AirPlay 2 control transport for remote control of an Apple TV.

- Control channel: HTTP/RTSP. Pairing and pair-verify, then encrypted RTSP
  requests. `rtsp::Challenge` reads the password challenge of a device with
  "Require Password" on, and `rtsp::Session::set_password` answers it
  (Digest with MD5).
- Event channel: requests from the device.
- Data stream: frames that carry MRP messages.

The crate does no I/O.

Most users want the [`ratv`](https://crates.io/crates/ratv) crate, which runs
this crate with tokio.

Minimum supported Rust version: 1.100.

## License

MIT or Apache-2.0. You can choose one.
