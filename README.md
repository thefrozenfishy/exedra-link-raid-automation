# Link raid automation tool for Exedra

Plays link raid for you: hosts whenever it can, otherwise joins the first battle in your range.
It can also swap to crys farming when LP runs out (and back when QP runs out), play the next
Tower floor and retry Score Attack stages. Works on Windows and on Android phones.

Download from [releases](https://github.com/thefrozenfishy/exedra-link-raid-automation/releases):
`link_raid_automation-v<N>.exe` for Windows, `link_raid_automation-v<N>.apk` for Android.
Nothing else needs to be installed (no Tesseract any more).

## Windows

1. Put the exe in a folder of its own and start the game (windowed 16:9 works best; 1024x576 is
   the best tested size). The game window must be visible on screen.
2. Start the exe. The app shows every setting on a few pages (see [Settings](#settings)); they
   are saved as you change them, in `link-raid-automation-settings.ini` next to the exe (the same
   file as the old version, so your settings carry over).
3. Press **Start**. The app shrinks to a small round bubble on top of the game: a spinner while
   it runs, pause bars when paused. Click the bubble to see the current screen and the log, and to
   pause or stop. Drag the app or the bubble anywhere; both remember where you put them.
4. Hotkeys, at any time: `Ctrl+Shift+Q` stop, `Ctrl+Shift+E` pause / resume,
   `Ctrl+Shift+P` save a debug screenshot.

Keep the mouse off the game while it runs (it moves the mouse away itself after clicking).

## Android

Android 11 or newer.

1. Download the APK on the phone and open it (allow the browser to install apps when asked).
2. Open **Link Raid Automation** and follow "1. Setup": turn on its accessibility service (it
   takes the screenshots and does the taps). If the switch is greyed out ("Restricted setting"):
   App info → ⋮ → **Allow restricted settings**, then turn it on.
3. Set it up under "2. Settings" (the same settings as on Windows).
4. **Start** opens the game and starts playing. A small bubble at the edge shows it is running;
   tap it to pause, stop or get back to the app. Drag it onto the **✕** at the bottom to stop.
5. Screenshots of gold drops, EX drops and daily rewards (when turned on) are saved in
   Pictures/LinkRaid.

If something goes wrong, the app can share the latest log: send it to TFF.

## Settings

The apps show a short help text under every setting. In short:

### Link raid

* **Team**: the team to use. It _must_ match a team name you have; capitalised words without
  numbers are read best.
* **Levels to join**: e.g. `4,8-12` = 4 and 8 to 12. Use `ex` for the EX level: `4,ex` or `18-ex`.
* **Host battles**: host whenever possible (off = only join), at **Host level** (1-20 or `ex`).
  **First host of the day** uses its own level.
* **Refill LP**: use 3 rings to refill LP once a day.
* **Turn on full auto**: switches a battle to full auto if it is on manual or semi-auto.
* **Get the boss from the schedule**: looks up the current boss online. Otherwise (or if the
  schedule can't be fetched) **Boss** tells the tool where the level is shown.

### Who to join

* **Join friends**: always join when one of the top 3 players is in your friends list (the
  apps' list, `friends.txt` next to the exe on Windows) or your union.
* **Join the community**: always join when one of the top 3 players is on the
  [community list](https://github.com/thefrozenfishy/exedra-link-raid-automation/blob/main/community.txt).
  [Add yourself here](https://thefrozenfishy.github.io/exedra-dmg-calc/#/link-raid).
* **Max level for friends and community**: defaults to the highest level in "Levels to join".
* **Only join friends and community**: skip every other battle.
* **Skip players in hates.txt**: unless a friend or community member is in the same battle.

### Teams per level

Use another team than the default for some levels (and `EX`).

### Crys farming

Swaps between crys farming and link raid when QP or LP runs out, so both are farmed to the end.

* **Crys farm when out of LP** / **Link raid when out of QP**.
* **Team** and **Element** (`flame`, `aqua`, `forest`, `light`, `dark` or `void`) for crys farming.
* **Refill QP**: use 8 cubes to refill QP once a day.
* **Screenshot EX drops / gold drops**.
* **Read all crys when out of QP** (Windows): runs the
  [crys reader](https://github.com/thefrozenfishy/exedra-crys-reader) before swapping. Put
  `crys_reader.exe` in the same folder. Send the result to the
  [Exedra Toolbox](https://thefrozenfishy.github.io/exedra-dmg-calc/#/character-crys) from the
  crys reader. On a phone, use the crys reader app.

### Other

* **Speed**: raise it if your PC or phone is slow and loading screens take longer than the tool waits.
* **Continue past the daily reset**: clicks through the reset and login rewards and goes back to farming.
* **Screenshot the daily reward**.
* **Debug mode**: saves a detailed log, and one screenshot of each screen it recognises in
  `debug/steps/<resolution>/<screen name>.png` (on a phone: Pictures/LinkRaid/debug/steps),
  replaced every run, so it stays small. `NO_ACTION.png` is the last screen it got stuck on.
* **Game window name** (Windows): change it if you renamed the game or use an emulator.

## Bug notes

* Scrolling the join list by hand while it runs, or an unusual window size, can confuse it;
  changing screens fixes it.
