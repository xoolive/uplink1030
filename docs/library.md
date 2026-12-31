# Library

`crates/rs1030` is the decoder, without any device. `crates/uplink1030-ffi` has Swift bindings (UniFFI) for a receiver which owns an Airspy and decodes on its own thread:

- `UplinkReceiver.start(settings:listener:)` opens the device; `setGain`, `setBiasTee` and `startSpectrum` / `stopSpectrum` apply while receiving; `stop` returns once the device is closed.
- The listener gets `onMessage` (the [JSON](output.md#json-format) of the command line), `onReception` about every second (noise, levels, saturation, load, losses), `onSpectrum`, `onError` and `onStopped`.
- A device which is unplugged or silent for 5 s ends the receiver, with `onError` then `onStopped`: opening it again is up to the application.
- Without a gain in the URI, the gain is automatic, unlike the CLI.

```bash
# Try it without Swift: events on stdout, reception on stderr.
cargo run --release -p uplink1030-ffi --example live -- airspy:// 60
```

!!! warning

    The library is not published on crates.io yet, and its interface may change.
