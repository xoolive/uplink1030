# Glossary

## Radars and aircraft

| | Stands for | Meaning |
| --- | --- | --- |
| SSR | secondary surveillance radar | a radar which asks questions to transponders, and reads their replies |
| Mode S | mode "select" | the protocol of these questions and replies, where each aircraft has its own address |
| transponder | transmitter-responder | the device on board which replies |
| uplink | | to the transponder, on 1030 MHz: the interrogations |
| downlink | | from the transponder, on 1090 MHz: the replies, and what aircraft send by themselves |
| ICAO | International Civil Aviation Organization | writes the standards; `icao24` is the 24-bit address of an aircraft, written with 6 hexadecimal digits |
| ADS-B | automatic dependent surveillance – broadcast | position and speed that aircraft send by themselves |
| squawk | | four-digit code given by the controller to the aircraft, also called identity or Mode A code |
| lockout | | order not to answer the all-calls of a radar code any more |

## Messages

| | Stands for | Meaning |
| --- | --- | --- |
| UF | uplink format | type of an interrogation: UF4, UF11… |
| DF | downlink format | type of a reply: DF4, DF11… |
| all-call | | UF11, a question to all aircraft: who is there? |
| BDS | Comm-B data selector | number of a [register](registers.md) of the transponder, such as BDS 2,0 for the callsign |
| Comm-A, Comm-B | | 56-bit messages: Comm-A to the aircraft, Comm-B from the aircraft |
| Comm-C | | longer messages to the aircraft, in several parts |
| ELS, EHS | elementary surveillance, enhanced surveillance | the two services which read the usual registers |
| ELM | extended length message | what Comm-C messages make together |
| II | interrogator identifier | radar code from 0 to 15 |
| SI | surveillance identifier | radar code from 1 to 63 |
| P1, P2, P5, P6 | pulses | the parts of [the signal](interrogations.md#the-signal) of an interrogation |

## TCAS

| | Stands for | Meaning |
| --- | --- | --- |
| TCAS | traffic alert and collision avoidance system | the equipment which prevents collisions between aircraft |
| ACAS | airborne collision avoidance system | the name of the same function in the ICAO standards |
| RA | resolution advisory | order given to the pilot by TCAS: climb, descend… |

## Fields of the interrogations

They have the same names, in lowercase, in the [output](output.md#by-uplink-format).

| | Stands for | In | Meaning |
| --- | --- | --- | --- |
| AP | address/parity | all | the last 24 bits: address of the aircraft mixed with the parity |
| RL | reply length | UF0, UF16 | short reply (DF0) or long reply (DF16) |
| AQ | acquisition | UF0, UF16 | true for the first contact with an aircraft |
| DS | data selector | UF0 | register asked by a TCAS |
| MU | message, ACAS | UF16 | content of the message |
| PC | protocol | UF4, 5, 20, 21 | additional commands to the transponder |
| RR | reply request | UF4, 5, 20, 21 | short reply, or register asked |
| DI | designator identification | UF4, 5, 20, 21 | how to read SD |
| SD | special designator | UF4, 5, 20, 21 | radar code, lockout, and other subfields (below) |
| MA | message, Comm-A | UF20, 21 | message to the aircraft |
| PR | probability of reply | UF11 | share of the aircraft which should answer, to avoid overlapping replies |
| IC, CL | interrogator code, code label | UF11 | together, the radar code |
| RC, NC, MC | reply control, number of C-segment, message Comm-C | UF24 | part of a long message |

Subfields of SD:

| | Stands for | Meaning |
| --- | --- | --- |
| IIS | interrogator identifier subfield | the II code |
| SIS | surveillance identifier subfield | the SI code |
| LOS, LSS | lockout subfield, lockout surveillance subfield | lockout, for an II code or an SI code |
| RRS | reply request subfield | second digit of the register asked |
| MBS, MES | multisite Comm-B, multisite ELM subfields | reservation of long exchanges by one radar |
| RSS | reservation status subfield | asks which radar has a reservation |
| TMS | tactical message subfield | links several messages |
| OVC | overlay control | asks for the number of the register to be mixed with the parity of the reply |
| TCS, RCS, SAS | type control, rate control, surface antenna subfields | what an aircraft sends by itself on the ground |

## Fields of the replies

| | Stands for | In | Meaning |
| --- | --- | --- | --- |
| AC | altitude code | DF0, 4, 16, 20 | altitude |
| VS | vertical status | DF0, DF16 | 0 in flight, 1 on the ground |
| SL | sensitivity level | DF0, DF16 | how early the TCAS reacts; 0 when it does not work |
| RI | reply information | DF0, DF16 | state of the TCAS, or maximum speed of the aircraft |
| MV | message, ACAS | DF16 | content of the message |
| DR | downlink request | DF4, 5, 20, 21 | the aircraft has something to report |

## Reception

| | Stands for | Meaning |
| --- | --- | --- |
| SDR | software-defined radio | receiver whose signal is processed by a computer: Airspy, HackRF… |
| I/Q | in-phase and quadrature | the two values of each sample given by such a receiver |
| MS/s | million samples per second | speed of the receiver |
| RSSI | received signal strength indicator | level of a message, `rssi` |
| dB | decibel | logarithmic unit: 10 dB more is a power 10 times higher |
| DBPSK | differential binary phase-shift keying | way of writing bits in the phase of P6 |
| JSON | JavaScript object notation | text format of the output; JSONL has one object per line |
