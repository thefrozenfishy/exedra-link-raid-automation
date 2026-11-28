# Account Reader for Madoka Exedra

Reads the crystalis, levels and ascension of every kioku into a file you can import into
[TFF's Exedra Toolbox](https://thefrozenfishy.github.io/exedra-dmg-calc/#/character-crys).

## Requires

- Windows 10 or 11. Nothing else to install: text is read with Windows' built-in OCR.
  - If your Windows is not in English and the tool says no English OCR language is installed:
    Settings > Time & language > Language & region > Add a language > English.
- Download `crys_reader.exe` from [releases](https://github.com/thefrozenfishy/exedra-crys-reader/releases).

## Usage

- Run the game in a 16:9 window.
- Open any kioku page, then start the exe. ![on the kioku screen](images/kioku.png)
  - Have the crys sorted with gold at the top. ![like this](images/crys.png)
- It runs until it has read every kioku in your active filter.
  - **NB:** remove filters first if you want _all_ characters.
  - Ctrl+Shift+Q stops it. Progress is saved after every kioku; pick the same file next time to continue.
- Import the resulting `my_crys*.json` into the [Exedra Toolbox](https://thefrozenfishy.github.io/exedra-dmg-calc/#/character-crys).

## Options

- `--debug` prints every step and writes a log to `debug/logs/`.
- `--target <window title>` if the game window has another title (e.g. an emulator).
- `--auto --filename <name> [--skip-crys]` runs without the start-up questions.
- `--sleep <n>` makes every wait n times longer, for slow PCs.
- `--phone` reads an Android phone over USB from the PC (see [docs/TESTING.md](docs/TESTING.md)).

## Android

`crys_reader.apk` (Android 11+, in testing) does the same on the phone itself: turn on its
accessibility service once, then start/stop it from a small panel in the game.
See [docs/ANDROID.md](docs/ANDROID.md).

## Development

- `kernel/`: the reader logic (`kernel/src/crys.rs`), screen layout and digit reading.
- `shells/cli/`: `crys_reader.exe` (PC game window or phone over adb).
- `shells/android/`: the Android app (Kotlin) with the kernel built as a native library.
- Build: install Rust (https://rustup.rs), then `cargo build --release -p crys-reader`.
- [docs/TESTING.md](docs/TESTING.md): testing on PC and phone;
  [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): design and the measured phone layout.
