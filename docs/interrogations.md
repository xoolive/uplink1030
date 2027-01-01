# Interrogations explained

A secondary radar does not see aircraft: it asks them questions on **1030 MHz** (the *uplink*), and their transponders answer on **1090 MHz** (the *downlink*). Aircraft equipped with [TCAS](tcas.md), the system which prevents collisions, also interrogate each other.

An interrogation names the aircraft it is **for**, but not who sent it. At best, it has the code of a radar.

## Uplink formats

The type of an interrogation is its **uplink format** (UF), and the type of a reply its **downlink format** (DF). Each has a number:

| UF | Bits | Sent by | Purpose | Reply |
| ---: | ---: | --- | --- | --- |
| 0 | 56 | aircraft | [TCAS](tcas.md): follow another aircraft | DF0, or DF16 when `rl` is true |
| 4 | 56 | radar | altitude, with or without a register | DF4 or DF20 |
| 5 | 56 | radar | squawk, with or without a register | DF5 or DF21 |
| 11 | 56 | radar | all-call: who is there? | DF11 |
| 16 | 112 | aircraft | TCAS: broadcasts, coordination of avoidance manoeuvres | DF16 for coordination |
| 20 | 112 | radar | as UF4, with a message for the aircraft (Comm-A) | DF4 or DF20 |
| 21 | 112 | radar | as UF5, with a message for the aircraft (Comm-A) | DF5 or DF21 |
| 24 | 112 | radar | extended length message (Comm-C) | DF24 |

## Radar codes

A radar gives its **interrogator code**, so that aircraft can tell radars apart:

- **II codes** (interrogator identifier), from `II0` to `II15`;
- **SI codes** (surveillance identifier), from `SI1` to `SI63`, added when II codes ran short.

A code is **not** the name of a radar: codes are allocated so that neighbours differ, and are used again further away.

### `II0` is not a radar

`II0` means "no code of my own". It is what the standard asks of an interrogator which was not allocated a code. So the `II0` row mixes everything which has none:

- several radars and other ground systems at the same time, for example multilateration systems, which have no rotating antenna;
- radars which have a code, but use `II0` for a short time to find aircraft they missed.

Therefore, do not read the `II0` row as one radar: its `count` and `acft` are totals, and it seldom has a `scan` or regular intervals between registers. An aircraft with `II0` in its `radars` column is interrogated by at least one of these systems, we cannot tell which.

An aircraft cannot tell them apart either: a lockout on `II0` would hide it from all of them, so that it is only allowed for a short time.

TCAS is not in this row: its interrogations have no radar code at all, not even 0. See [TCAS](tcas.md).

!!! note "On 1090 MHz"

    Aircraft also send DF11 by themselves, without being asked, and these have the code 0 too. A DF11 with `II0` is not a sign of a radar.

Once a radar tracks an aircraft, it may set a **lockout**: the aircraft stops answering its all-calls, and only answers the interrogations addressed to it.

## BDS registers

Transponders keep data in 255 registers, numbered by their **BDS** code (*Comm-B data selector*: Comm-B are the messages from the aircraft). Radars read them with UF4, UF5, UF20 and UF21, mostly these:

| Register | Content |
| --- | --- |
| BDS 1,0 | data link capability |
| BDS 1,7 | which registers the aircraft has |
| BDS 2,0 | callsign |
| BDS 3,0 | [TCAS](tcas.md#bds-30-report-to-the-ground) resolution advisory |
| BDS 4,0 | selected altitude, barometric setting |
| BDS 5,0 | roll, track, ground speed, true airspeed |
| BDS 6,0 | heading, indicated airspeed, Mach, vertical rate |

**There are many more**: weather, ADS-B, waypoints, registration, versions of the equipment… See the [list of registers](registers.md).

!!! note

    The reply on 1090 MHz does not say which register it contains: it must be guessed from its content. The interrogation does.

A radar usually asks for a register each time its beam passes over the aircraft, or every few turns. The interval between two requests is what the [terminal interface](terminal.md) shows under `bds40`, `bds50`…

## UF4 and UF5 in detail

Both have the same layout:

```
     5       3       5       3          16                 24 bits
  +-------+-------+-------+-------+----------------+------------------------+
  |  UF   |  PC   |  RR   |  DI   |       SD       |           AP           |
  +-------+-------+-------+-------+----------------+------------------------+
```

| Field | Bits | Meaning |
| --- | ---: | --- |
| UF | 5 | *uplink format* |
| PC | 3 | *protocol*: additional commands to the transponder, 0 for none |
| RR | 5 | *reply request*: a short reply, or a register |
| DI | 3 | *designator identification*: how to read SD |
| SD | 16 | *special designator*: radar code, lockout, communication controls, second half of the register number |
| AP | 24 | *address/parity*: parity combined with the address of the aircraft |

UF only chooses the **header** of the reply: altitude for UF4, squawk for UF5. The register comes from RR and SD:

- RR below 16: a short reply, DF4 or DF5, without register;
- RR from 16: a long reply, DF20 or DF21, with a register. Its first digit is `RR - 16`; the second is `RRS` (reply request subfield), given in SD when DI is 3 or 7, and 0 otherwise.

Any register can be asked in this way. For the usual ones:

| RR | Register, when RRS is 0 |
| ---: | --- |
| 17 | BDS 1,0 |
| 18 | BDS 2,0 |
| 19 | BDS 3,0 |
| 20 | BDS 4,0 |
| 21 | BDS 5,0 |
| 22 | BDS 6,0 |

`RR = 16` is special: with `RRS = 0`, it asks for a message the aircraft has announced, not for a register.

### Example

Two interrogations of the same aircraft, `39bda4`, by a radar whose code is `II3`:

```
20 a9 30 40 bf a0 ad
00100 | 000 | 10101 | 001 | 0011000001000000 | bfa0ad
 UF=4  PC=0   RR=21  DI=1       SD=3040          AP

28 b1 30 40 ac 58 24
00101 | 000 | 10110 | 001 | 0011000001000000 | ac5824
 UF=5  PC=0   RR=22  DI=1       SD=3040          AP
```

The first asks for the altitude and BDS 5,0; the second for the squawk and BDS 6,0. The last 24 bits differ although the aircraft is the same, since they depend on the whole message.

With DI = 1, SD reads as follows:

| Field | Value here | Meaning |
| --- | ---: | --- |
| IIS | 3 | *interrogator identifier*: radar code, `II3` |
| MBS | 0 | *multisite Comm-B*: no action on Comm-B messages |
| MES | 0 | *multisite extended length message*: no action on extended length messages |
| LOS | 1 | *lockout*: do not answer the all-calls of `II3` any more |
| RSS | 0 | *reservation status*: not asked |
| TMS | 0 | *tactical message*: none |

## The signal

An interrogation starts with two short pulses, **P1** and **P2**, then a long one, **P6**, whose phase carries the bits at 4 Mbit/s. A phase reversal near the start of P6 gives the position of the first bit.

Radars may add a pulse, **P5**, out of their main beam: it hides this reversal so that aircraft on the sides do not answer. It makes these interrogations harder to decode for us too: see [alignment](decoding.md#alignment).

!!! info "References"

    ICAO Annex 10, Volume IV, section 3.1.2. For the replies, see [The 1090 Megahertz Riddle](https://mode-s.org).
