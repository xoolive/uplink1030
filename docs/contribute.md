# Contribute to the project

uplink1030 is an open-source project distributed under the MIT license.

Contributions in any form are welcome:

- for all contributions, open a pull request on GitHub;
- if you fix a bug, please describe the problem, and add a test which would have caught it;
- if you add or improve a functionality, briefly explain why.

Recordings from other places and other receivers are especially useful.

## Tests

```bash
cargo test --release --workspace
cargo test --release --workspace --all-features       # installed SDKs required
cargo clippy --release --workspace --all-features --all-targets
```

They cover native compressed-file, stdin and TCP end-to-end decoding; synthetic 8/12/16/20 MS/s and chunk-boundary recovery; P6-only/EOF/phase recovery; fixed-address UF11; invalid spare rejection; channel-filter continuity; source metadata/device overrides; output overwrite protection.

## Tried on real devices

Tried on an Airspy in December 2026, at 10 MS/s: live reception with the CLI and with the library, choice of the device by serial number, and recovery after unplugging with the CLI. Not tried on a device: switching the bias tee on, and unplugging with the library.

## This documentation

It is in `docs/`, built with [Zensical](https://zensical.org):

```sh
uvx zensical serve
```
