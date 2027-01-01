# rs1030

Decodes Mode S **interrogations**, the messages that radars and aircraft send to transponders on 1030 MHz. It is the library of [uplink1030](https://github.com/xoolive/uplink1030), and needs no device.

```rust
// A radar with code II3 asks 39bda4 for its altitude and BDS 5,0
let frame = [0x20, 0xa9, 0x30, 0x40, 0xbf, 0xa0, 0xad];
let message = rs1030::decode_frame(&frame).unwrap();
assert_eq!(message.icao24(), Some(0x39bda4));
```

`rs1030::stream` finds and decodes interrogations in I/Q samples, at 8 MS/s or more.

The [documentation of uplink1030](https://mode-s.org/uplink1030/) explains the messages.
