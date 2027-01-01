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

## Release

1. In `CHANGELOG.md`, give the version and the date to the `[Unreleased]` section, and merge it on `main` with a green CI.
2. From an up-to-date `main`, try, then run for real:

    ```bash
    cargo release --workspace              # shows what it would do
    cargo release --workspace --execute    # for a new version, add minor or patch
    ```

It publishes `rs1030` and `uplink1030` on crates.io, then pushes the tag. GitHub builds the binaries from the tag, and updates Homebrew and AUR. A version on crates.io cannot be replaced.

## This documentation

It is in `docs/`, built with [Zensical](https://zensical.org), and sent to [mode-s.org/uplink1030](https://mode-s.org/uplink1030/) from `main`. To see it while writing:

```sh
uvx zensical serve
```
