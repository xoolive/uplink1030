# Sources of data

A source is a receiver, a recording, or a stream of I/Q samples:

```sh
uplink1030 airspy://                       # a receiver
uplink1030 capture.raw.zst                 # a recording
uplink1030 tcp://127.0.0.1:9000            # samples over TCP
producer | uplink1030 -                    # samples on the standard input
```

!!! warning "At least 8 MS/s"

    The samples must really be taken at 8 MS/s or more: resampling a narrower recording does not bring back what is missing. This excludes the **RTL-SDR** (2.4 MS/s), directly or through SoapySDR, TCP or a recording, as well as an Airspy Mini at 3 or 6 MS/s.

## Software-defined radio

Airspy and HackRF are included. SoapySDR needs [a feature](install.md#features) when building.

### Airspy

```sh
uplink1030 airspy://
uplink1030 'airspy://?gain=35'
uplink1030 'airspy://?serial=0x0123456789ABCDEF'
```

Without options, it receives at 1030 MHz and 10 MS/s, with a gain of 50, the highest sensitivity preset. An Airspy Mini accepts 10 MS/s too, even when it only lists 3 and 6 MS/s.

### HackRF

```sh
uplink1030 hackrf://
uplink1030 'hackrf://?freq=1032M&rate=16M&lna_gain=16&vga_gain=34'
```

Both commands do the same. The HackRF is tuned to 1032 MHz, since it has a spike at the centre of its band; uplink1030 brings the signal back.

### SoapySDR

```sh
uplink1030 'soapy://driver=lime?rate=16M&gain=40'
```

### Options

| Option | Receivers | |
| --- | --- | --- |
| `rate` | all | samples per second (`10M`) |
| `freq` | all | centre frequency (`1030M`) |
| `gain` | all | dB, or `auto` |
| `lna_gain`, `vga_gain` | Airspy, HackRF | gain of a stage, instead of `gain` |
| `mixer_gain` | Airspy | same |
| `gain_mode` | Airspy | `linearity` or `sensitivity` |
| `serial` | Airspy | choose a device by its serial number |
| `amp` | HackRF | `1` for its amplifier |
| `bias_tee` | all | `1` to power an external amplifier |

An unknown option is an error. `--sample-rate` and `--center-freq` replace `rate` and `freq`, on the device too.

!!! danger "Bias tee"

    `bias_tee=1` puts a DC voltage on the antenna connector: turn it on only if what is connected there accepts it. It is off by default, and turned off when an Airspy is closed. A program which is killed may leave it on.

### Reconnection

A receiver which is missing, unplugged, or silent for 5 s is opened again after 1 s, then 2, 4… up to 30 s. Meanwhile, the interface and the output files stay open. Without the interface, each failure is written on the standard error.

Settings which cannot work stop the program at once.

### Reception

In the [terminal interface](terminal.md), ++i++ shows the connection, the last error, and, over the last ten seconds:

- **levels**: noise, and level of the messages (median, first and last decile), in dB on the scale of `rssi`;
- **saturated** samples: lower the gain when not zero. Raise it when messages are close to the noise;
- **load**: computing time over signal time. Near 100 %, samples get lost;
- **lost** samples, from the time elapsed since the connection.

!!! note "Airspy"

    - Its tuner may saturate before its converter: 0 % of saturated samples does not exclude it.
    - **Levels read 6 dB higher since desperado 0.7** (December 2026) for the same signal, `rssi` included. Earlier recordings of messages are not on the same scale. Signal to noise is unchanged.

## Recordings

```sh
uplink1030 gqrx_20261006_105707_1033326000_16000000_fc.raw.zst
```

The names given by GQRX have the time, the frequency and the rate: nothing else is needed. Here, 16 MS/s around 1033.326 MHz, from which 1030 MHz is extracted.

For other names, give them:

```sh
uplink1030 capture.raw.zst --sample-rate 16M --center-freq 1033.326M \
  --start-time 2026-10-06T10:57:07Z

uplink1030 'file:///path/capture.cf32?rate=16M&freq=1032M'
```

!!! warning

    Otherwise, 20 MS/s around 1030 MHz are assumed. Without a start time, `timestamp` counts seconds from the start of the file.

- Files are raw interleaved I/Q, without header: `cf32` by default, or `--format cu8`, `cs8`, `cs16`. WAV files are not read.
- `.zst` files are decompressed while reading.
- A directory is searched for `.cf32` and `.raw` files, compressed or not.
- `--seconds 30` stops after 30 seconds of signal.

## Samples over TCP or the standard input

```sh
producer | uplink1030 - --sample-rate 16M --center-freq 1032M
uplink1030 'tcp://127.0.0.1:9000?rate=16M&freq=1032M&format=cf32'
```

These are raw I/Q samples, not decoded messages such as Beast. A stream which ends is not opened again.

## Simulated receiver

For development, a program built with `--features simulate` serves a recording like a receiver, with its failures:

```sh
uplink1030 'simulate:///path/gqrx_….raw.zst?drop=20&fail=2&loss=0.01'
```

Here, it is unplugged every 20 s, two attempts fail before each connection, and 1 % of the samples are lost.
