# Library

## Rust

[`rs1030`](https://docs.rs/rs1030) is the decoder, without any device:

```sh
cargo add rs1030
```

```rust
// A radar with code II3 asks 39bda4 for its altitude and BDS 5,0
let frame = [0x20, 0xa9, 0x30, 0x40, 0xbf, 0xa0, 0xad];
let message = rs1030::decode_frame(&frame).unwrap();
assert_eq!(message.icao24(), Some(0x39bda4));
```

`rs1030::stream` finds and decodes interrogations in I/Q samples.

## Swift

`crates/uplink1030-ffi`, in the repository, has Swift bindings (UniFFI) for a receiver which owns an Airspy and decodes on its own thread:

- `UplinkReceiver.start(settings:listener:)` opens the device; `setGain`, `setBiasTee` and `startSpectrum` / `stopSpectrum` apply while receiving; `stop` returns once the device is closed.
- The listener gets `onMessage` (the [JSON](output.md#json-format) of the command line), `onReception` about every second (noise, levels, saturation, load, losses), `onSpectrum`, `onError` and `onStopped`.
- A device which is unplugged or silent for 5 s ends the receiver, with `onError` then `onStopped`: opening it again is up to the application.
- Without a gain in the URI, the gain is automatic, unlike the CLI.

```bash
# Try it without Swift: events on stdout, reception on stderr.
cargo run --release -p uplink1030-ffi --example live -- airspy:// 60
```

!!! warning

    The interface of these libraries may still change from one version to the next.
