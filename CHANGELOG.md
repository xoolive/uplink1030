# Changelog

## [Unreleased]

## [0.1.0] - 2027-01-01

First release.

- Receive Mode S interrogations on 1030 MHz with an Airspy or a HackRF, or from I/Q recordings, TCP and the standard input. A receiver which is unplugged is opened again.
- Decode UF0, 4, 5, 11, 16, 20, 21 and 24: radar codes, registers asked (BDS), TCAS messages.
- Terminal interface in the style of jet1090: radars with the time of a turn, aircraft they interrogate, TCAS exchanges, reception.
- Output as JSON lines and on Redis, and replay of these files.
- Callsigns and aircraft heard on 1090 MHz by jet1090, from a file or Redis.
- `rs1030`, the decoder as a Rust library, and Swift bindings.

[Unreleased]: https://github.com/xoolive/uplink1030/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/xoolive/uplink1030/releases/tag/v0.1.0
