# Decoding and tuning

## Steps

1. The mean of the signal is subtracted, 1030 MHz is brought to the centre, and other frequencies are filtered out.
2. Interrogations are found from their first pulses, P1 and P2, or from P6 alone.
3. The phase of P6 is read with several hypotheses of timing and phase, and the most consistent one is kept.
4. The message is checked: known format, length, reserved bits, confidence.

See [the signal](interrogations.md#the-signal) for the pulses.

## How far to trust an address

The last 24 bits of an interrogation are the parity of the message **combined** with the address of the aircraft. The address is found by removing the parity; but if a bit is wrong, this gives another address, and nothing says so.

Addresses are therefore **candidates**. They become credible when:

- the aircraft is heard on 1090 MHz: see [1090 MHz evidence](output.md#1090-mhz-evidence);
- the same address comes several times;
- it is in a list you provide.

All-calls (UF11) and TCAS broadcasts are different: their address is always `ffffff`, so that their 24 bits do check the message.

### A list of known aircraft

```sh
jq -r '.icao24 // empty' downlink.jsonl | sort -u > known_aircraft.txt

uplink1030 capture.raw.zst --sample-rate 16M --center-freq 1032M \
  --known-aircraft known_aircraft.txt
```

The file has one address per line, or is a CSV with addresses in the first column. It is read once, at the start. Addressed messages then have a `known` field, true or false; none is removed.

With `--known-only`, addressed messages to other aircraft are removed. All-calls stay. An aircraft missing from the list is then lost, even when it is real.

## Alignment

The first bit is found from a phase reversal at the start of P6. Without it, a message may be read shifted, or with all its bits inverted.

!!! warning "UF24 before December 2026"

    Earlier versions inverted the bits to make up for a missing reversal. Most of the messages they gave as UF24 were in fact misaligned TCAS broadcasts, or copies of other messages.

Bits are never inverted any more. The reversal may still be hidden, probably by the P5 pulse. Then:

- all-calls and TCAS broadcasts are accepted, since their 24 bits check them, from a confidence of 0.8;
- a UF24 has nothing to check it: it is only given for an address of the `--known-aircraft` list.

## What is missed

Messages which overlap, or are too weak, are lost. The same message found twice within 100 µs is given once.

## Tuning

Try changes on the first seconds of a recording, and compare the totals:

```sh
uplink1030 capture.raw.zst --sample-rate 16M --center-freq 1032M \
  --seconds 30 --stats
```

| Option | Default | |
| --- | --- | --- |
| `--min-confidence` | 0.90 | confidence required: higher gives fewer messages, and fewer errors |
| `--p6-min-amplitude` | 0.025, 0 for an Airspy | minimum amplitude of P6. 0 only compares it to the noise, for weak signals |
| `--lowpass-hz` | 3500000 | width of the channel filter |
| `--decode-rate` | see below | rate of the decoder |
| `--notch-offset-hz` | none | removes an interfering signal, from its distance to the centre |
| `--frequency-offset-hz` | from the centre | distance from the centre to 1030 MHz |
| `--no-p6-first` | | only find interrogations from P1 and P2 |
| `--no-dc-removal` | | keep the mean of the signal |

`--debug` adds measurements of the demodulator to each message.

!!! note "Airspy"

    The minimum amplitude is 0 for an Airspy, whose levels are low: with automatic gain, 0.025 hid 97 % of the messages in a test (17 instead of 501).

### Sample rates

The decoder works at multiples of 4 MS/s: 8, 12, 16, 20… Sources with these rates are decoded as they are; others are converted to 8 MS/s, such as an Airspy at 10 MS/s. `--decode-rate 8M` converts a faster source, to save computing time; weak messages may change.

`--sample-rate` is always the true rate of the source.
