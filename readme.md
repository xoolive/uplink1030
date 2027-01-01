<div align="center">
  <img src="docs/images/logo.svg" alt="uplink1030 logo" width="200"/>
</div>

# uplink1030

**uplink1030** receives and decodes Mode S **interrogations** on 1030 MHz: the questions that radars and aircraft send to transponders. It is the other half of the conversation decoded by [jet1090](https://github.com/xoolive/jet1090/) on 1090 MHz.

It shows which radar codes are active around you, which aircraft they interrogate, which registers of the transponders (BDS) they ask for and how often, and the exchanges between aircraft made by TCAS, the system which prevents collisions.

A complete documentation is available at [mode-s.org/uplink1030](https://mode-s.org/uplink1030).

![uplink1030 in a terminal: a radar with code II3, the aircraft it interrogates, and TCAS exchanges](docs/images/uplink1030.png)

## Installation

Install the latest version with:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/xoolive/uplink1030/releases/latest/download/uplink1030-installer.sh | sh
```

Homebrew, Arch Linux, Windows and Cargo are [also possible](docs/install.md).

## Usage

Run `uplink1030 --help` for the full list of options. The most common invocations:

```sh
# Interactive TUI with an Airspy
uplink1030 --interactive airspy://

# JSON output with a HackRF
uplink1030 hackrf://

# A GQRX recording: frequency, rate and time come from its name
uplink1030 --interactive gqrx_20261006_105707_1033326000_16000000_fc.raw.zst

# Write to a file while also displaying the TUI
uplink1030 --interactive --output uplinks.jsonl airspy://

# Show this file again, ten times faster
uplink1030 --replay uplinks.jsonl --interactive --speed 10
```

Each interrogation is a JSON object, close to those of jet1090. Here, a radar without a code of its own (`II0`) asks `342352` for its altitude and its callsign (BDS 2,0):

```json
{"timestamp":1793385257.0596,"frame":"20970000b1c8a9","uf":"4","pc":0,"rr":18,"di":7,"rrs":0,"los":false,"ovc":false,"tms":0,"interrogator":"II0","bds":"20","icao24":"342352","metadata":[{"rssi":-30.48,"confidence":0.953}]}
```

With `--redis-url`, events are published on Redis, and annotated with the callsigns heard by a jet1090 connected to the same server.

> [!IMPORTANT]
> Interrogations need **at least 8 MS/s**: an Airspy or a HackRF, but not an RTL-SDR.

> [!NOTE]
> The address of an interrogation is mixed with its parity, so a decoding error gives a wrong address rather than an error. Addresses are candidates until heard on 1090 MHz or repeated.

## Library

- `rs1030` is the decoder, a Rust library which needs no device.
- `uplink1030-ffi` has Swift bindings for a live receiver.

## Documentation

- [Interrogations explained](docs/interrogations.md): UF, radar codes, BDS registers
- [Sources of data](docs/sources.md): receivers, their options, recordings
- [Terminal interface](docs/terminal.md): panels, columns, keys
- [Output](docs/output.md): JSON format, 1090 MHz evidence, Redis
- [BDS registers](docs/registers.md): what radars can ask for
- [TCAS](docs/tcas.md): exchanges between aircraft
- [Decoding and tuning](docs/decoding.md)
- [Glossary](docs/glossary.md): what the acronyms mean

## License

[MIT](license.md)
