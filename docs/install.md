# Installation

Releases and their notes are [on GitHub](https://github.com/xoolive/uplink1030/releases/).

## Install prebuilt binaries

They receive from an Airspy or a HackRF, and need no other library.

=== "Shell script"

    ```sh
    curl --proto '=https' --tlsv1.2 -LsSf https://github.com/xoolive/uplink1030/releases/latest/download/uplink1030-installer.sh | sh
    ```

    Update to the next release with:

    ```sh
    uplink1030-update
    ```

=== "Arch Linux"

    ```sh
    yay -S uplink1030-bin
    ```

=== "Homebrew (macOS)"

    ```sh
    brew install xoolive/homebrew/uplink1030
    ```

    Update to the next release with:

    ```sh
    brew upgrade
    ```

=== "PowerShell (Windows)"

    ```sh
    powershell -ExecutionPolicy ByPass -c "irm https://github.com/xoolive/uplink1030/releases/latest/download/uplink1030-installer.ps1 | iex"
    ```

    Update to the next release with:

    ```sh
    uplink1030-update
    ```

    You will also need [Zadig](https://zadig.akeo.ie/) to install the driver of your receiver, with administrator rights.

## Build from source

With [Rust](https://rustup.rs):

```sh
cargo install uplink1030
```

The latest version, before it is released:

```sh
cargo install --git https://github.com/xoolive/uplink1030 uplink1030
```

### Features

| Feature | Receivers | |
| --- | --- | --- |
| `airspy` | Airspy R2 and Mini | by default |
| `hackrf` | HackRF | by default |
| `soapy` | devices supported by SoapySDR | needs its library (below) |
| `simulate` | none: a recording served like a receiver, [for development](sources.md#simulated-receiver) | |

Recordings, the standard input and TCP need no feature. A source whose feature is missing gives an error which names it.

To add SoapySDR, install its library, then build with `--features soapy`:

=== "Ubuntu"

    ```sh
    sudo apt install libsoapysdr-dev  # plus support for your device
    ```

=== "Arch Linux"

    ```sh
    pacman -S soapysdr
    ```

=== "Homebrew"

    ```sh
    brew install soapysdr  # plus support for your device
    ```
