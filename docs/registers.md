# BDS registers

A transponder has 255 numbered registers of 56 bits. The avionics write in them, and radars read them. **BDS** (*Comm-B data selector*) is the number of a register, written with two hexadecimal digits: BDS 4,0 is register `40`, given as `"bds":"40"` in the [output](output.md).

ICAO assigned about fifty of them. No aircraft fills them all, and radars ask for a few only: in our recordings, BDS 2,0, 4,0, 5,0 and 6,0 are 94 % of the requests, and 98 % with BDS 1,0 and 1,7.

!!! note "Question and reply"

    The interrogation says which register is asked. The reply on 1090 MHz does not repeat it: jet1090 must guess from the content, and sometimes gives two possibilities. uplink1030 gives the question, never the content.

## The usual ones

Two services, required in much of Europe, use seven registers. Links go to the description of the content in rs1090, the library of jet1090.

**Elementary surveillance** (ELS): who is this aircraft, and what can it do?

| Register | Name | Content |
| --- | --- | --- |
| [BDS 1,0](https://docs.rs/rs1090/latest/rs1090/decode/bds/bds10/) | data link capability report | what the transponder and the TCAS can do |
| [BDS 1,7](https://docs.rs/rs1090/latest/rs1090/decode/bds/bds17/) | common usage capability report | which of the usual registers have data |
| [BDS 2,0](https://docs.rs/rs1090/latest/rs1090/decode/bds/bds20/) | aircraft identification | callsign |
| [BDS 3,0](https://docs.rs/rs1090/latest/rs1090/decode/bds/bds30/) | ACAS active resolution advisory | the order given by [TCAS](tcas.md#bds-30-report-to-the-ground) |

**Enhanced surveillance** (EHS): what is it doing, and what is it about to do?

| Register | Name | Content |
| --- | --- | --- |
| [BDS 4,0](https://docs.rs/rs1090/latest/rs1090/decode/bds/bds40/) | selected vertical intention | altitude selected by the pilot and by the flight management system, barometric setting |
| [BDS 5,0](https://docs.rs/rs1090/latest/rs1090/decode/bds/bds50/) | track and turn report | roll angle, track, rate of turn, ground speed, true airspeed |
| [BDS 6,0](https://docs.rs/rs1090/latest/rs1090/decode/bds/bds60/) | heading and speed report | magnetic heading, indicated airspeed, Mach, barometric and inertial vertical rates |

These, except BDS 3,0, have a column in the [terminal interface](terminal.md#columns). All others are in `other bds`.

## Weather

| Register | Name | Content |
| --- | --- | --- |
| [BDS 4,4](https://docs.rs/rs1090/latest/rs1090/decode/bds/bds44/) | meteorological routine air report | wind, temperature, pressure, turbulence, humidity |
| [BDS 4,5](https://docs.rs/rs1090/latest/rs1090/decode/bds/bds45/) | meteorological hazard report | turbulence, wind shear, microburst, icing, wake vortex |

Few aircraft fill them.

## ADS-B

Aircraft send the content of these registers by themselves, in DF17 messages. A radar can also read them, and a TCAS asks for BDS 0,5 to [check a position](tcas.md#uf0-follow-an-aircraft).

| Register | Content |
| --- | --- |
| [BDS 0,5](https://docs.rs/rs1090/latest/rs1090/decode/bds/bds05/) | position in flight |
| [BDS 0,6](https://docs.rs/rs1090/latest/rs1090/decode/bds/bds06/) | position on the ground |
| BDS 0,7 | status of these messages |
| [BDS 0,8](https://docs.rs/rs1090/latest/rs1090/decode/bds/bds08/) | callsign and category of aircraft |
| [BDS 0,9](https://docs.rs/rs1090/latest/rs1090/decode/bds/bds09/) | velocity |
| BDS 0,A | messages sent on an event |
| [BDS 6,1](https://docs.rs/rs1090/latest/rs1090/decode/bds/bds61/) | emergency, squawk, resolution advisory |
| [BDS 6,2](https://docs.rs/rs1090/latest/rs1090/decode/bds/bds62/) | selected altitude and heading, autopilot |
| [BDS 6,5](https://docs.rs/rs1090/latest/rs1090/decode/bds/bds65/) | version and accuracy of the equipment |

## All the others

| Register | Assignment |
| --- | --- |
| BDS 0,2 to 0,4 | second to fourth parts of a longer message (linked Comm-B) |
| BDS 0,B, 0,C | air-to-air information: state, intent |
| BDS 0,D, 0,E | reserved for air-to-air information |
| BDS 0,F | reserved for ACAS |
| BDS 1,1 to 1,6 | reserved, extension of BDS 1,0 |
| BDS 1,8 to 1,C | which registers are installed ([1,8](https://docs.rs/rs1090/latest/rs1090/decode/bds/bds18/), [1,9](https://docs.rs/rs1090/latest/rs1090/decode/bds/bds19/)…) |
| BDS 1,D to 1,F | which other Mode S services are installed |
| [BDS 2,1](https://docs.rs/rs1090/latest/rs1090/decode/bds/bds21/) | registration of the aircraft, airline |
| BDS 2,2 | positions of the antennas |
| BDS 2,3, 2,4 | reserved: antennas, parameters of the aircraft |
| BDS 2,5 | type of aircraft |
| BDS 4,1 to 4,3 | next waypoint: name, position, then bearing, time and distance to it |
| BDS 4,6, 4,7 | reserved for the flight management system |
| BDS 4,8 | radio channels in use (VHF) |
| BDS 5,1, 5,2 | position: coarse, fine |
| BDS 5,3 | state relative to the air: heading, airspeeds, Mach, altitude rate |
| BDS 5,4 to 5,6 | next three waypoints |
| BDS 5,F | counters which show that slow parameters changed, such as the selected altitude |
| BDS 6,3, 6,4, 6,6 to 6,F | reserved for ADS-B |
| BDS 7,0 to 7,5 | reserved for future parameters |
| BDS E,1, E,2 | reserved for the self-test of the transponder |
| BDS E,3, E,4 | transponder: part number, software version |
| BDS E,5, E,6 | TCAS: part number, software version |
| BDS F,1, F,2 | military applications |

Registers which are not listed have no assignment, and 0,0 is not a valid number.

!!! warning "Strange registers"

    A single request for a register without assignment is probably a misread message. Look for a request which comes back, or for several aircraft.

!!! info "References"

    ICAO Doc 9871, *Technical Provisions for Mode S Services and Extended Squitter*, table of A.2.1. rs1090: [registers](https://docs.rs/rs1090/latest/rs1090/decode/bds/).
