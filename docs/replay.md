# Replay

A file of decoded messages, saved with `--output`, can be shown again as if it were live:

```sh
# In the terminal interface, ten times faster
uplink1030 --replay uplinks.jsonl --interactive --speed 10

# Only the totals of the whole file, at once
uplink1030 --replay uplinks.jsonl --speed 0 --stats
```

`--speed` is 1 by default, from 0.125 to 1024, or 0 for as fast as possible. In the interface, ++space++ pauses, ++plus++ and ++minus++ change the speed, ++r++ restarts.

Rates and expiry follow the time of the recording, whatever the speed. At the end of the file, the last view stays on the screen.

!!! note "Several recordings"

    A replay reads one file, whose messages are in order: a message more than one second before the previous one is an error. Split files which have several sessions.

What needs the signal is not in a recording: noise, undecoded signals, and the options of the decoder.

## On Redis

Use a topic of its own, so that a replay does not mix with live reception:

```sh
uplink1030 --replay uplinks.jsonl --redis-url redis://127.0.0.1:6379/ \
  --redis-topic uplink1030-replay
```

With `--output`, `--redis-url`, or both, restarting writes the events again.

## Format

Each line needs a `timestamp`, `uf`, `icao24` (6 hexadecimal digits) and `frame` (14 or 28). A malformed line stops the replay, with its number. Recordings from October 2026, with a slightly different [format](output.md#json-format), are read too.
