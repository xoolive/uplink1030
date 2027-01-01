# Terminal interface

```sh
uplink1030 --interactive airspy://

# Also saving what is received
uplink1030 --interactive --output uplinks.jsonl airspy://
```

![uplink1030 in a terminal: a radar with code II3, the aircraft it interrogates, and TCAS exchanges](images/uplink1030.png)

Here, a radar with the code `II3` turns in about 4 seconds, and asks nearly every aircraft for BDS 4,0, 5,0 and 6,0 at each turn.

BDS are registers of the transponder, `II3` is a radar code, and TCAS prevents collisions between aircraft: see [interrogations explained](interrogations.md) and the [glossary](glossary.md).

The interface looks like jet1090's and has the same keys. It needs the standard output: do not redirect it, nor add `--verbose`.

## Panels

- **Radars**: the interrogator codes heard. `II0` is always first, because [it is not a radar](interrogations.md#ii0-is-not-a-radar) but all those without a code.
- **Aircraft interrogated by radars**.
- **TCAS**: interrogations between aircraft: broadcasts **sent** by the aircraft of the row, and interrogations it **received** from others, which are not named. See [Sent and received](tcas.md#sent-and-received).

The same aircraft can be in the last two. An address decoded once and never heard on 1090 MHz is dimmed.

Terminals under 30 lines show radars and one of the two aircraft panels, smaller ones a single panel. Wide ones show the details next to the tables.

### Columns

| Column | Meaning |
| --- | --- |
| `count` | messages of the last 60 seconds |
| `uf11/s` | all-calls per second |
| `addr/s` | addressed messages per second |
| `acft` | different aircraft interrogated |
| `scan` | estimated [time of a turn](#rotation-of-the-antennas) |
| `last` | time since the last message, blank up to 5 s |
| `bds10`, `bds17`… | how often a register is asked for (below) |
| `sites?` | possible radars, with a [catalogue](#catalogue-of-radars) |
| `callsign`, `1090` | what [jet1090 heard](output.md#1090-mhz-evidence) |
| `sent` | TCAS broadcasts [from this aircraft](tcas.md#sent-and-received) |
| `received` | TCAS interrogations addressed to this aircraft, not replies |
| `rssi` | level of the messages, dB |

Under a register, `5.0s` means that it is asked to the same aircraft by the same code every 5 s, and `×7` that it was asked 7 times lately, without a regular interval.

??? info "How the interval is found"

    It is the most common interval, between 2 and 20 s, of the last five minutes. It is given from 10 matching intervals for a radar and 3 for an aircraft, and when at least half of the intervals agree. This is seldom the case for `II0`, which [many systems share](interrogations.md#ii0-is-not-a-radar).

BDS 1,0, 1,7, 2,0, 4,0, 5,0 and 6,0 have a column from 120 columns, only the last three from 100. `other bds` lists [all the others](registers.md) from 140.

### Bottom border

- the state of the receiver, the elapsed time, the number of messages, the source;
- **noise**: median level between interrogations, on the scale of `rssi`;
- **undecoded**: share of the signals which look like an interrogation but make no valid message (collisions, saturation, other modulations);
- **confirmed**: share of the addressed messages whose address was heard on 1090 MHz, or came more than once;
- losses and saturation, from 0.1 %.

## Keys

| Key | |
| --- | --- |
| ++tab++ | next panel |
| ++arrow-up++ ++k++, ++arrow-down++ ++j++, ++end++ | select a row |
| ++home++ ++g++ | back to the top, nothing selected |
| ++enter++ ++d++ | details of the row |
| ++page-up++ ++page-down++ | scroll the details |
| ++slash++ | search an address, a callsign, a code or a site |
| ++s++ | sort by count or by last message |
| ++f++ | only the aircraft of the selected radar |
| ++i++ | [source and reception](sources.md#reception) |
| ++question++ | help |
| ++esc++ | close the details or the filter, then quit |
| ++q++ ++ctrl+c++ | quit |

When [replaying](replay.md): ++space++ pauses, ++plus++ and ++minus++ change the speed, ++r++ restarts.

At the end of a file, the last tables stay on the screen, and ++r++ plays it again. This is not offered with `--output`, `--redis-url` or `--downlink`, which would repeat events or need the 1090 MHz recording again.

### Mouse

The wheel moves the selection. The radar and TCAS panels grow with their rows, up to 20 % and 35 % of the height, and never shrink by themselves: **drag** the border between two panels to set their height, which then stays as you left it.

To select text, hold the key your terminal uses for it: ++shift++, ++option++ in iTerm2, ++fn++ in Terminal.

## Rotation of the antennas

`scan` estimates the time between two passes of the same radar over the same aircraft, from UF4 and UF5. For an ordinary radar, it is the time of a turn.

- `~`: based on addresses which are not confirmed;
- `?`: several values compete, some passes may be missing, or a single aircraft gives it.

??? info "How it is found"

    Messages to the same aircraft more than 0.5 s apart belong to different passes. Intervals between passes, from 2 to 20 s, are counted over five minutes in steps of 0.025 s. The most common one is kept with at least 20 intervals, 10 of them within 0.15 s. Details show the period, turns per minute, spread, number of intervals and number of aircraft.

    This is an observed recurrence, not a measurement of the antenna. All-calls are not used.

## Catalogue of radars

`--catalogue PATH` reads a JSON catalogue of radars, which is not part of uplink1030, and shows the sites which may use a code. Names end with `?`: a code is used by several radars, and uplink1030 does not choose between them.

## How long things stay

| Option | Default | |
| --- | ---: | --- |
| `--activity-window` | 60 s | messages counted in rates and in `count` |
| `--aircraft-expiry` | 60 s | an aircraft without message disappears |
| `--radar-expiry` | 120 s | a radar without message disappears |

Filters and expiry only change the display, never what is saved.
