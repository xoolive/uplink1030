# Installation

There are no pre-built binaries yet: uplink1030 is built with [Rust](https://rustup.rs).

```sh
cargo install --git https://github.com/xoolive/uplink1030 --features airspy,hackrf uplink1030
```

Or from a copy of the repository:

```sh
git clone https://github.com/xoolive/uplink1030
cd uplink1030
cargo build --release -p uplink1030 --features airspy,hackrf
./target/release/uplink1030 --help
```

## Features

Without any feature, uplink1030 reads recordings, the standard input and TCP. Receivers are chosen when building:

| Feature | Receivers |
| --- | --- |
| `airspy` | Airspy R2 and Mini |
| `hackrf` | HackRF |
| `soapy` | devices supported by SoapySDR, which must be installed |
| `simulate` | none: a recording served like a receiver, [for development](sources.md#simulated-receiver) |

A source whose feature is missing gives an error which names it.
