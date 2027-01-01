# uplink1030

**uplink1030** receives and decodes the **questions** that radars and aircraft send to transponders, the devices on board which reply, on 1030 MHz.

Tools such as [jet1090](https://mode-s.org/jet1090) decode what aircraft say on 1090 MHz: the positions they broadcast (ADS-B), and the replies to radars. uplink1030 listens to the other half of the conversation:

- which **radar codes** are active around you, and how fast their antennas seem to turn;
- which aircraft each of them interrogates, and which **registers** of the transponder (BDS) it asks for, how often;
- the exchanges between the **TCAS** of aircraft, which prevent collisions.

All the acronyms are in the [glossary](glossary.md).

![uplink1030 in a terminal: a radar with code II3, the aircraft it interrogates, and TCAS exchanges](images/uplink1030.png)

```sh
# The live view, with an Airspy
uplink1030 --interactive airspy://

# One JSON object per interrogation, from a recording
uplink1030 gqrx_20261006_105707_1033326000_16000000_fc.raw.zst
```

It offers:

- **live reception** with an Airspy or a HackRF, which are opened again when unplugged;
- **recordings**: raw I/Q files, compressed or not, with the settings found in the names given by GQRX;
- **output** as JSON lines, on Redis, and in a terminal interface;
- **the link with 1090 MHz**: callsigns and aircraft heard by jet1090, next to the interrogations;
- a Rust library, with Swift bindings.

## User guide

- [Installation](install.md)
- [Interrogations explained](interrogations.md): start here if radar codes and registers are new to you
- [BDS registers](registers.md): what radars can ask for
- [TCAS](tcas.md): the exchanges between aircraft, what is sent and received
- [Sources of data](sources.md)
- [Terminal interface](terminal.md)
- [Output](output.md): JSON format, Redis, 1090 MHz
- [Replay](replay.md)
- [Decoding and tuning](decoding.md)
- [Library](library.md)
- [Glossary](glossary.md): what the acronyms mean
- [Contribute to the project](contribute.md)

!!! warning "An RTL-SDR is not enough"

    Interrogations carry 4 million bits per second. The receiver needs **at least 8 MS/s**, beyond what an RTL-SDR samples. See the [sources of data](sources.md).

!!! note "Addresses are candidates"

    An interrogation has no checksum of its own: its last 24 bits mix the parity with the address of the aircraft. A decoding error gives another address, not an error. See [how far to trust an address](decoding.md#how-far-to-trust-an-address).
