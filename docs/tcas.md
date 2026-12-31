# TCAS

**TCAS**, the *traffic alert and collision avoidance system*, lets aircraft avoid each other without the ground. The standards of ICAO, the International Civil Aviation Organization, call it **ACAS** (*airborne collision avoidance system*). It works like a small radar on board: it interrogates the transponders around it on **1030 MHz**, and measures distances from the replies on **1090 MHz**.

uplink1030 hears the questions, jet1090 hears the answers.

Below, **UF** is an *uplink format*, a type of question on 1030 MHz, and **DF** a *downlink format*, a type of message from a transponder on 1090 MHz. The other acronyms are explained where they appear, and in the [glossary](glossary.md).

## Who asks whom

1. An aircraft hears the DF11 (its address) or DF17 (ADS-B, its position) that another one sends by itself, and learns its address.
2. It interrogates this address with **UF0**, and gets a **DF0**: the delay gives the distance, the reply gives the altitude.
3. It repeats this to follow the other aircraft, up to every second when it is close.
4. When there is a risk of collision, it issues a **resolution advisory** (RA): climb, descend… If the other aircraft has TCAS too, both coordinate with **UF16** and **DF16**, so that they do not choose the same side.

Besides, each TCAS announces itself to all others with a UF16 **broadcast**. They count their neighbours in this way, and interrogate less when there are many.

## Sent and received

The TCAS panel of the [terminal interface](terminal.md) has two counts, over the last 60 seconds. Both are about messages on 1030 MHz, seen from the aircraft of the row:

| Column | What is counted | What we know |
| --- | --- | --- |
| `sent` | broadcasts (UF16) **from** this aircraft | the sender, because it writes its address in the message |
| `received` | UF0, and UF16 for coordination, **addressed to** this aircraft | the target only: the sender is not shown |

So the two columns are not two sides of the same exchange:

- **received is not a reply.** Replies are on 1090 MHz, uplink1030 does not hear them.
- **sent leaves out most of what the aircraft transmits.** Its UF0 name their target, not their sender: they are counted as `received` in the rows of the other aircraft.
- **sent above 0** means that this aircraft has a working TCAS. A blank only means that we heard no broadcast from it.
- **a high received** means that several TCAS follow this aircraft, or that one follows it closely. It does not mean danger.
- both only count what our antenna heard.

??? info "How often an aircraft broadcasts"

    The standard asks for a full circle every 8 to 10 s. Many aircraft have a directional antenna, and probably repeat the message in each direction: in our recordings, two broadcasts of the same aircraft are most often 1 to 3 s apart.

## UF0, UF16, DF16 and BDS 3,0

These four are easy to mix up. The first three are messages; **BDS 3,0** is a register, a place in the memory of the transponder where the last RA is kept ([BDS registers](interrogations.md#bds-registers)).

| | UF0 | UF16 | DF16 | BDS 3,0 |
| --- | --- | --- | --- | --- |
| What it is | interrogation | interrogation or broadcast | reply | register of the transponder |
| Frequency | 1030 MHz | 1030 MHz | 1090 MHz | read on 1090 MHz |
| From | a TCAS | a TCAS | the interrogated aircraft | the aircraft which has the RA |
| To | one aircraft | one aircraft, or all | the TCAS which asked | a radar which asked |
| Purpose | follow an aircraft | announce oneself, coordinate, tell an RA | answer UF0 or UF16 | report an RA to the ground |
| When | all the time | broadcasts all the time, the rest during an RA | all the time | during an RA, and 18 s after |
| Heard by | uplink1030 | uplink1030 | jet1090 | jet1090 |

DF0 is the short reply to UF0: altitude, but no message field.

### UF0: follow an aircraft

Three fields matter: **RL** (*reply length*: false for a DF0, true for a DF16), **AQ** (*acquisition*: true for the first contact), and the register asked, `bds`.

| `rl` | `aq` | `bds` | Meaning | Reply |
| --- | --- | --- | --- | --- |
| false | true | | first contact, to find the distance | DF0, with the maximum speed of the aircraft |
| false | false | | tracking | DF0, with the state of its TCAS |
| true | false | `05` | tracking, with the position asked | DF16, with BDS 0,5 |

The last one is **hybrid surveillance**. A TCAS can follow a distant aircraft with its ADS-B positions rather than interrogate it. It must first check them: it measures the distance, and compares it with the position in the reply.

For example, `39bda4` is asked for its position:

```
00 80 14 00 1c 3d fb
UF=0  RL=1  AQ=0  DS=05 (BDS 0,5)  AP: 39bda4
```

and this is one of its replies on 1090 MHz:

```
80 a1 86 1f 58 31 f0 7d 46 5a 0c 4d 97 6e
DF=16  VS=0  SL=5  RI=3  AC=altitude  MV=5831f07d465a0c (BDS 0,5)  AP: 39bda4
```

In the interrogation, **DS** (*data selector*) is the register asked, and **AP** (*address/parity*) the address of the aircraft mixed with the parity. In the reply:

- **VS**, *vertical status*: 0 in flight, 1 on the ground;
- **SL**, *sensitivity level* of the TCAS, from 1 to 7: how early it reacts;
- **RI**, *reply information*: 3 means that `39bda4` has a TCAS which can give vertical RAs;
- **AC**, *altitude code*;
- **MV**, the *message*: here, the register asked.

### UF16: three messages

The first byte of the message field, **MU**, tells them apart:

| MU starts with | `kind` | Addressed to | Content |
| --- | --- | --- | --- |
| `32` | `acas_b` | all | the address of the sender: "I have a TCAS" |
| `31` | `ra_b` | all | the current RA, with the squawk and altitude of the sender |
| `30` | `resolution` | the other aircraft | "do not pass above" or "do not pass below", and the address of the sender |

Almost all the UF16 are of the first kind:

```
80 80 00 00 32 00 00 00 39 64 f1 cb 71 79
UF=16  RL=1  AQ=0  MU=32 000000 3964f1  AP: ffffff (all)
```

uplink1030 gives the `kind` and the address of the sender (`icao24` for a broadcast `acas_b`, `mid` for a `resolution`), but does not decode the advisories themselves. RA broadcasts are in the [output](output.md), not in the TCAS panel, since they have no address.

!!! warning "Check a resolution message before you believe it"

    RAs are rare, and a misread message may look like one. The few `resolution` and `ra_b` of our recordings were addressed to aircraft never heard otherwise, or could not be confirmed. A real one comes several times, between two aircraft which exist and are close, with DF16 or BDS 3,0 on 1090 MHz.

### DF16: not only for RAs

The message field of a DF16, **MV**, depends on the question:

- after a **UF0** with `rl` true: the register asked, nearly always BDS 0,5;
- after a **UF16** for coordination: it starts with `30`, and tells the RA of the aircraft which replies.

A DF16 is therefore not a sign of an RA. In our recording of the screenshot, all but a few contain a position.

### BDS 3,0: report to the ground

UF16 and DF16 are between aircraft. For controllers, the transponder keeps the RA in register BDS 3,0: which RA, whether it is over, and the aircraft which caused it.

- The transponder signals that a report is ready in its replies to radars (field **DR**, *downlink request*).
- A radar asks for it with UF4 or UF5 and `RR = 19` (*reply request*). uplink1030 shows it as `30` in `other bds`.
- The aircraft replies with a DF20 or DF21 which contains BDS 3,0.

A coordination DF16 also starts with `30`, and gives the same description of the RA, but not the other aircraft. The difference is who asked: another aircraft, or a radar.

A radar which asks for BDS 3,0 does not prove that there was an RA: the reply does.

!!! info "References"

    ICAO Annex 10, Volume IV: 3.1.2.8 (UF0, DF0, DF16), 4.3.7 (exchanges), 4.3.8.4.2 (content of UF16, DF16 and BDS 3,0), 4.5.1 (hybrid surveillance).
