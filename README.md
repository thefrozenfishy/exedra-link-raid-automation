# Link raid automation tool for Exedra

An **autoplayer** for Exedra. It plays link raid for you (hosts whenever it can, otherwise joins
the first battle in your range), can swap to crys farming when LP runs out (and back when QP runs
out), does your [daily chores](#daily-chores) at the reset, plays the next Tower floor and retries
Score Attack stages. Works on Windows and on Android phones.

It also has the **crys reader** (formerly its own tool, exedra-crys-reader): it reads the
crystalis, levels and ascension of every kioku into a file for
[TFF's Exedra Toolbox](https://thefrozenfishy.github.io/exedra-dmg-calc/#/character-crys). Switch
tools with the tabs along the top of the window on Windows (Autoplayer, Read crys, Reroll crys)
or along the bottom of the app on Android (Autoplayer, Crys Reader, Reroller); the app opens in the one you used
last. The [crys reroller](#crys-reroller) is in there too. See [Crys reader](#crys-reader).

Download from [releases](https://github.com/thefrozenfishy/exedra-link-raid-automation/releases):
`link_raid_automation-v<N>.exe` for Windows, `link_raid_automation-v<N>.apk` for Android.
Nothing else needs to be installed (no Tesseract any more).

## Windows

1. Put the exe in a folder of its own and start the game (windowed 16:9 works best; 1024x576 is
   the best tested size). The game window must be visible on screen.
2. Start the exe. The app shows every setting on a few pages (see [Settings](#settings)); they
   are saved as you change them, in `link-raid-automation-settings.ini` next to the exe (the same
   file as the old version, so your settings carry over).
3. Press **Start Autoplayer**. The app shrinks to a small round bubble on top of the game: a spinner while
   it runs, pause bars when paused. Click the bubble to see the current screen and the log, and to
   pause or stop. Drag the app or the bubble anywhere; both remember where you put them.
4. Hotkeys, at any time: `Ctrl+Shift+Q` stop, `Ctrl+Shift+E` pause / resume,
   `Ctrl+Shift+P` save a debug screenshot.

Keep the mouse off the game while it runs (it moves the mouse away itself after clicking).

## Android

Android 11 or newer.

1. Download the APK on the phone and open it (allow the browser to install apps when asked).
2. Open **TFF** (the app's name on your phone) and follow "1. Setup": turn on its accessibility service (it
   takes the screenshots and does the taps). If the switch is greyed out ("Restricted setting"):
   App info → ⋮ → **Allow restricted settings**, then turn it on.
3. Set it up under "2. Settings" (the same settings as on Windows).
4. **Start Autoplayer** opens the game and starts playing. A small bubble at the edge shows it is running;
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
* **Refill LP**: refill LP with rings when it runs out.
* **Rings a day**: how many rings to use a day, 1 to 10 (the game allows 10). The tool goes by the refill window's count of what's left today.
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
* **Refill QP**: refill QP with Magical Cubes when it runs out.
* **Cubes a day**: how many cubes to use a day, 1 to 8 (the game allows 8). The tool goes by the refill window's count of what's left today.
* **Screenshot EX drops / gold drops**.
* **Read all crys when out of QP** (Windows): runs the [crys reader](#crys-reader) (built in)
  before swapping. Send the result to the
  [Exedra Toolbox](https://thefrozenfishy.github.io/exedra-dmg-calc/#/character-crys) from the
  crys reader. On a phone, switch the app to the crys reader (Crys Reader tab).

### Daily chores

Off by default. On the home screen it does the chores that have something to do, then goes back
to farming:

* collects the Magia Box and bulk skips the event quests (Bulk Skip, the icon right of your
  character);
* **Max out QP with cubes**: adds today's QP with Magical Cubes, only as many as you have, so it
  never spends Magica Stones;
* **Spend 50 QP on kioku EXP**: 5 skips of the Kioku upgrade quest;
* **Play the 5 free PvP matches** (off by default): in Player Match, picks an opponent whose
  "+N points upon win" tag matches **PvP opponents worth** (135, 90 or 45) and who isn't on the
  **PvP no-fight list** (`pvp_no_fight.txt`, one name per line, edited on the same page), skips
  the battle and reads the result. It refreshes the opponents up to 5 times per tag; with **Go
  lower when stuck** it then tries the next lower tag, otherwise it stops and leaves the rest of
  the plays to you. **Fight players it can't read** (on by default) decides what happens when an opponent's name
  doesn't read: fight them anyway, or treat them as no-fight. It only ever presses Play while free
  plays are left. With **Avoid players it
  lost to** (on by default) every match goes into `pvp_log.txt` and players it lost to are added
  to the no-fight list;
* claims the missions (every tab with a red dot, until none is left, then the Monthly Missions)
  and the gift box;
* event quests ("Play the event quests", on by default): each event with free plays left (the
  number top right) plays its next battle until they're used up, with the team you set or else your
  link raid kill team. Events with all 15 battles cleared are skipped, the bulk skip does those;
* **Then go to**: link raid (as after any reset) or crys farming.

The QP chores (bulk skip, QP from cubes, kioku EXP) run once a game day: after the reset, or when
the Bulk Skip icon has its red dot, so restarting the tool doesn't buy the kioku EXP twice. The
Magia Box, PvP, missions and gift box run whenever their icon on the home screen has a red dot
(at most every half hour each), the event quests once a day after the other chores, and if you start the tool on
Player Match, Missions, the Gift Box or the event quests it does that one right there. To try them all without waiting (Windows), start
`link_raid_automation.exe --chores-now` from the home screen.

### Other

* **Speed**: raise it if your PC or phone is slow and loading screens take longer than the tool waits.
* **Continue past the daily reset**: clicks through the reset and login rewards and goes back to farming.
* **Screenshot the daily reward**.
* **Debug mode**: saves a detailed log, and one screenshot of each screen it recognises in
  `debug/steps/<resolution>/<screen name>.png` (on a phone: Pictures/LinkRaid/debug/steps),
  replaced every run, so it stays small. `NO_ACTION.png` is the last screen it got stuck on.
* **Game window name** (Windows): change it if you renamed the game or use an emulator.

## Crys reader

Reads the crystalis, levels and ascension of every kioku into `crys_export/my_crys*.json`, which you send to
[TFF's Exedra Toolbox](https://thefrozenfishy.github.io/exedra-dmg-calc/#/character-crys).

Before you start (both):

- Open any kioku's page in the game. ![on the kioku screen](docs/crys/images/kioku.png)
- Sort the crys with gold at the top. ![like this](docs/crys/images/crys.png)
- It reads every kioku in your current filter, so **remove filters first** if you want all of them.
- Don't touch the game while it runs. Progress is saved after every kioku, so you can stop and
  continue later.

### Windows

1. Run the game in a 16:9 window and open a kioku page as above.
2. Start the exe and pick the **Read crys** tab at the top (it opens there next
   time). A small
   panel sits on top of the game (drag it anywhere): pick the output (a new file, or continue
   one: it skips kioku already in it), whether to read crys or only levels, and the speed, then
   press **Start Crys Reader**.
3. The panel shrinks to a round bubble showing how many kioku it has read; click it for Pause /
   Stop. **Ctrl+Shift+Q** also stops.
4. When it's done, press **Send to Toolbox**: the Toolbox opens in your browser with the reading
   in it and shows what changed; confirm there.

- To redo some kioku: pick "Continue" on that file, **Remove kioku…**, tick them, then Start.
  **Delete this file…** removes a whole file.
- "No English OCR language installed" (non-English Windows): Settings > Time & language >
  Language & region > Add a language > English.
- The game window has another title (e.g. an emulator):
  `link_raid_automation.exe crys --target "<window title>"`.
- To report a problem: `link_raid_automation.exe crys --debug`, and send the log from
  `debug/logs`.

### Android

1. In the app, pick the **Crys Reader** tab at the bottom (the
   accessibility service from "1. Setup" is the same one the link raid bot uses).
2. Pick the output (a new file or continue one), whether to read crys or only levels, and the
   speed (Slow if animations get cut off on your phone).
3. Open the game on a kioku page as above and press **Start Crys Reader** on the small panel in the top-left
   corner. It shrinks to a bubble showing how many kioku it has read; tap it for Pause / Stop.
   Drag the bubble onto the **✕** at the bottom to close it ("Open the game" brings it back).
4. When it's done, **Open app** on the panel, then **Send to Toolbox** under the file. **Share** /
   **Save to Downloads** give you the file itself, **Remove kioku…** drops some to read again,
   **Delete file…** removes the whole file.

## Crys reroller

Rolls a crystalis's three boost effects with the game's **Auto Roll** until the effects you
pick are perm-locked. Windows: the **Reroll crys** tab next to **Read crys** on the crys
reader's panel. Android: the **Reroller** tab at the bottom of the app, then the panel over the
game.

- Pick up to three targets: an effect and either value of the game's top rarity S (e.g. crit
  rate 4.5% or 5%) or only the top value (5%). SPD's S is only +4.
- Open the crys's **Boost Effect Roll** in the game and press **Start Crys Reroller**.
- Each round it opens Auto Roll, ticks rarity S and the effects still missing with the rarest
  first (crit rate and crit DMG, then break effect, then SPD, then the rest), sets 500 rolls and
  rolls. When it stops, it perm-locks a slot only if it fits your target (a 4.5% crit rate
  when you asked for 5% is rolled again) and nothing rarer is still missing: an SPD +4 that
  turns up while it hunts crit rate is rolled over, so the slot and the lock items go to the
  crit hunt first. Then the next round, until every target is in (the last one needs no lock).
- Stop on the panel, or **Ctrl+Shift+Q** on Windows.

## Updates

When a newer release is out, both apps show a banner at the top: click it for the download.
Under it are the names of the last three changes you're missing (code commits since your
version); "Hide details" folds the list away and is remembered. Those names are the commit
titles, so they're written for users: see [CONTRIBUTING.md](CONTRIBUTING.md). Dev builds always
show the latest release and its last three changes.

## Bug notes

* Scrolling the join list by hand while it runs, or an unusual window size, can confuse it;
  changing screens fixes it.
