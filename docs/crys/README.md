# Account Reader for Madoka Exedra

Reads the crystalis, levels and ascension of every kioku into a file you can import into
[TFF's Exedra Toolbox](https://thefrozenfishy.github.io/exedra-dmg-calc/#/character-crys).
Works on Windows (the PC game) and on Android phones.

Download from [releases](https://github.com/thefrozenfishy/exedra-crys-reader/releases):
`crys_reader.exe` for Windows, `crys_reader.apk` for Android.

## Before you start (both)

- Open any kioku's page in the game. ![on the kioku screen](images/kioku.png)
- Sort the crys with gold at the top. ![like this](images/crys.png)
- It reads every kioku in your current filter, so **remove filters first** if you want all of them.
- Don't touch the game while it runs. Progress is saved after every kioku, so you can stop and
  continue later.

## Windows

Needs Windows 10 or 11, nothing else to install.

1. Run the game in a 16:9 window and open a kioku page as above.
2. Start `crys_reader.exe` and answer its questions (new file or continue one, and whether to
   read crys or only levels).
3. Wait until it says it's done. **Ctrl+Shift+Q** stops it early; pick the same file next time
   to continue where it stopped.
4. Import the `my_crys*.json` it made on the
   [Exedra Toolbox's character-crys page](https://thefrozenfishy.github.io/exedra-dmg-calc/#/character-crys).

If something goes wrong:

- "No English OCR language installed" (non-English Windows): Settings > Time & language >
  Language & region > Add a language > English.
- It clicks too early on a slow PC: start it with `crys_reader.exe --sleep 2` (waits twice as long).
- The game window has another title (e.g. an emulator): `crys_reader.exe --target "<window title>"`.
- To report a problem, run `crys_reader.exe --debug` and send the log from the `debug/logs` folder.

## Android

Needs Android 11 or newer. The app reads the game on the phone itself, no PC needed.

1. Download `crys_reader.apk` on the phone and open it. Allow your browser to install apps when
   Android asks.
2. Open **Crys Reader** and follow **1. Setup** to turn on its accessibility service (that's how
   it takes screenshots and taps for you; it only does anything after you press Start).
   - If the switch is greyed out ("Restricted setting"): App info → ⋮ (top right) →
     **Allow restricted settings**, then turn it on.
3. Pick the output (a new file or continue one), whether to read crys or only levels, and the
   speed (choose Slow if animations get cut off on your phone).
4. Open the game on a kioku page as above and press **Start** on the small panel in the top-left
   corner. The panel shrinks into a round bubble showing how many kioku it has read; drag it
   along the edge if it's in your way (keep it at the left or right edge), tap it to get
   Pause / Stop back.
5. When it's done, press **Share** on the panel, or in the app use **Share** / **Save to Downloads**,
   and import the file on the
   [Exedra Toolbox's character-crys page](https://thefrozenfishy.github.io/exedra-dmg-calc/#/character-crys).

- To redo some kioku: in the app, **Remove kioku…** under the file, tick them, and press Start
  again; it only reads the ones that are missing.
- To report a problem: in the app, **Logs → Share latest log**, and send that file.

---

Developers: see [docs/](docs/).
