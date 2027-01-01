# Output

By default, each interrogation is written on the standard output as one line of JSON, and diagnostics on the standard error.

| Option | |
| --- | --- |
| `--interactive`, `-i` | [terminal interface](terminal.md) instead |
| `--output PATH`, `-o` | also add the events to a file, as JSON lines |
| `--redis-url URL` | also publish them [on Redis](#redis) |
| `--pretty` | indented JSON on the standard output |
| `--stats` | only totals, at the end |

`--output` adds to an existing file, and each line is written at once. Use a new file to keep sessions apart.

## JSON format

One JSON object per interrogation, aligned with jet1090 (`timestamp`, `frame`, `icao24`, string `uf` like jet1090's `df`, two-hex-digit `bds`). It is flat, except for the reception measurements in `metadata`. Example:

```json
{"timestamp":1793385257.0596,"frame":"20970000b1c8a9","uf":"4","pc":0,"rr":18,"di":7,"rrs":0,"los":false,"ovc":false,"tms":0,"interrogator":"II0","bds":"20","icao24":"342352","metadata":[{"rssi":-30.48,"confidence":0.953}]}
```

### Always present

- `timestamp`: estimated time of reception of P6, in seconds (Unix, UTC).
    - Live sources: from the clock of the computer when the samples arrive. It does not drift when samples are lost, but is not synchronised with GNSS.
    - Recordings: time of the start, from the name or `--start-time`, plus the position in the file. Without a start time, seconds **from the start of the file**.
- `frame`, `uf`: hex frame, uplink format.
- `icao24`: AP-recovered address (`ffffff` for all-calls), except in TCAS broadcasts (below).
- `metadata`: an array with one observation, `rssi` and `confidence`. Recordings up to October 2026 have both at the top level; replay reads the two layouts.
    - `rssi`: 10·log10 of channel-filtered P6 power, dB relative to normalised IQ. Comparable within one receiver setup only.
    - `confidence`: mean DBPSK decision confidence, a waveform metric, **not a probability of frame validity**.

### By uplink format

Fields are absent when not applicable. See [interrogations explained](interrogations.md), and the [glossary](glossary.md#fields-of-the-interrogations) for the names of the fields.

| UF | Fields |
| --- | --- |
| 0 | `rl`, `aq`, `bds` (from `DS`, only when nonzero) |
| 4, 5 | `pc`, `rr`, `di`, `SD` subfields flattened (`los`, `ovc`, `tms`, `rrs`, `lss`, `mbs`, `mes`, `rss`, `tcs`, `rcs`, `sas`), `interrogator`, `bds` (queried register, `RR ≥ 16`) |
| 11 | `pr`, `interrogator` |
| 16 | `rl`, `aq`, `kind` (`acas_b`, `ra_b`, `resolution`, `unknown`), `mid` (sender, when given) |
| 20, 21 | as UF4/5, plus `ma` (56-bit Comm-A hex) and `comm_a` (`tis_uplink`, `tcas_sensitivity_level_command`, `differential_gps_correction`, `tcas_ra_broadcast`, `acas_broadcast`, `unknown`) with its decoded fields |
| 24 | `rc`, `nc`, `mc` (80-bit Comm-C hex) |

A TCAS broadcast (UF16, `kind` `acas_b`) is addressed to every aircraft and names its sender: `icao24` is then the **sender**, with `address_role` `"sender"`, and `ap` keeps the address of the AP field (`ffffff`). `icao24` is absent when the sender's address is not usable.

Reserved/spare bits are not exported; they remain in `frame`. UF11 `IC`/`CL` and SD `IIS`/`SIS` are exported only as `interrogator`:

| `interrogator` | Meaning |
| --- | --- |
| `"II0"`…`"II15"` | II code: UF11 `CL=0`, or `IIS` for DI 0, 1, 7 |
| `"SI1"`…`"SI63"` | SI code: UF11 `CL=1..4` → (CL−1)·16+IC, or `SIS` for DI 3 |
| `"SI0"` | the SI0 bit pattern, **not an allocated code** |
| `"invalid"` | not interpretable (UF11 `CL=5..7`; rejected by the receiver) |

The same strings are used for jet1090's DF11 `interrogator`, so uplink and downlink can be joined directly. DI 2 messages carry no interrogator.

### Optional

- `known`: only with `--known-aircraft`, on addressed messages; `true` when the recovered address is in the list. Without a list, every addressed message is a [**candidate**](decoding.md#how-far-to-trust-an-address) and UF11 is checked against the all-call address.
- `seen_1090`, `seen_1090_age`, `callsign`, `interrogator_seen_1090`: only with 1090 MHz evidence, see [below](#1090-mhz-evidence).
- `--debug` adds demodulator diagnostics: `seconds` (sample position ÷ decoder rate), `p6_sample` (decoder-rate index), `detection_method` (`p1_p2`/`p6`), `demodulation_offset_samples`, `phase_rotation_rad`, `symbol_coherence`, `sync_correlation`, `signal_power`, `noise_mag`, `threshold_mag`, and `decoded_at` (wall-clock time at output; `decoded_at − timestamp` is the message age at output). Comparing `seconds` with `timestamp` on a live source exposes sample loss.

The source and its sample rates are written on the standard error at the start, not in each message.

## 1090 MHz evidence

Events can be annotated with what jet1090 heard on 1090 MHz **before** them. Annotation never removes an event. The [terminal interface](terminal.md) shows the callsigns, and which aircraft were heard.

- Recordings: `--downlink PATH` reads a jet1090 JSONL file (`.jsonl` or `.jsonl.zst`), in step with the uplink clock.
- Live sources: with `--redis-url`, jet1090 is followed on the same server, on `--downlink-topic` (default `jet1090`).

An address counts as heard for `--downlink-ttl` seconds (default 120). Addressed messages get `seen_1090` and, when heard, `seen_1090_age` in seconds and the `callsign` if known; all-calls get `interrogator_seen_1090`, whether an aircraft answered this code on 1090 MHz.

## Redis

```sh
uplink1030 airspy:// --interactive --output uplinks.jsonl \
  --redis-url redis://127.0.0.1:6379/
```

Each event is published as one compact JSON message, with `PUBLISH`, on the topic `uplink1030`, or the one given with `--redis-topic`. It works with every source, with the terminal interface and with a [replay](replay.md#on-redis).

An event is published as soon as it is decoded, **then** written locally. So when Redis stops answering:

- uplink1030 waits and connects again every 5 s (`--redis-retry-interval`). The interface shows `redis wait`;
- decoding waits too, and a live receiver loses samples meanwhile;
- with `--redis-retry-interval 0`, the event is not published, and decoding goes on.

If Redis cannot be reached at the start, uplink1030 stops with an error.

!!! note

    Redis does not keep published messages: only connected subscribers get them. After a cut, the last event may be published twice.
