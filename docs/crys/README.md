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
2. Start `crys_reader.exe`. A small panel opens in the game's top-left corner (drag it anywhere): pick the output (a new
   file, or continue one: it skips kioku already in it), whether to read crys or only levels,
   and the speed, then press **Start**.
3. The panel shrinks to a round bubble showing how many kioku it has read. Drag it anywhere
   (it doesn't get in the reader's way); click it for Pause / Stop. **Ctrl+Shift+Q** also stops.
4. When it's done, press **Send to Toolbox**: the Toolbox opens in your browser with the reading
   in it and shows what changed; confirm there. (**Open folder** shows the `my_crys*.json` file,
   which you can still import by hand.)

- To redo some kioku: pick "Continue" on that file, **Remove kioku…**, tick them, then Start.
- "No English OCR language installed" (non-English Windows): Settings > Time & language >
  Language & region > Add a language > English.
- The game window has another title (e.g. an emulator): start it as
  `crys_reader.exe --target "<window title>"`.
- To report a problem, start it as `crys_reader.exe --debug` and send the log from the
  `debug/logs` folder.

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
   Pause / Stop back. The panel can be dragged too. To close it, drag the bubble onto the **✕** at the bottom of the screen
   ("Open the game" in the app brings it back).
5. When it's done, press **Open app** on the panel (it closes the overlay), then **Send to Toolbox**
   under the file: the Toolbox opens in your browser with the reading in it and shows what changed.
   (**Share** / **Save to Downloads** give you the file itself.)

- To redo some kioku: in the app, **Remove kioku…** under the file, tick them, and press Start
  again; it only reads the ones that are missing.
- To report a problem: in the app, **Logs → Share latest log**, and send that file.

---

Developers: see [docs/](docs/).
