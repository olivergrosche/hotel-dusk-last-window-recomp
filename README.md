# Hotel Dusk & Last Window Recompiled

An unofficial PC and Android version of two Nintendo DS games: *Hotel Dusk: Room
215* and its sequel *Last Window: The Secret of Cape West*. One program plays both.
It is a static recompilation: the ARM9 code of a game is translated to C and
compiled for your device, and a runtime written in Rust does what the console did.

This is a fork of [Hotel Dusk: Room 215 Recompiled](https://github.com/ygtefemir/hotel_dusk-recomp)
by ygtefemir, who made the recompiler and the runtime. This fork adds Last Window,
German menus and one program for both games. If you only want to play Hotel Dusk, have
a look at the original, too.

**There are no game files here.** You need the ROM of your own copy, and the game is
translated on your own PC or phone. This project is not connected with Nintendo or
Cing.

## What it adds

- Sharper characters and drawings, and 3D scenes at the full resolution of the window
- **Fast forward**, up to three times the usual speed
- **Instant text** instead of letter by letter, if you want
- **Rumble** for gamepads, where the games used the Rumble Pak of the DS. It is off at first
- **Lobby music** in Hotel Dusk can be turned off. The game plays the same piece while you
  walk through most of the hotel, so it is silent there, too
- **Past dialogue**: read again what was said
- A button that **skips a puzzle** if you are stuck
- **Copies of your saved games**, made before the game overwrites the old one
- **Patches**: put a translation into a folder, your ROM file stays as it is
- Keyboard, mouse and gamepad, with keys you can change, and full screen
- A version for Android phones and tablets
- The games in English, French, German, Italian and Spanish, all from your own ROM;
  the menu in English, German and Turkish

## How to play

The downloads for Windows and Android are on the
[page of the releases](https://github.com/olivergrosche/hotel-dusk-last-window-recomp/releases).

You need the **European version** of a game as an `.nds` or `.zip` file. Other
versions do not work.

| Game | Code |
| --- | --- |
| Hotel Dusk: Room 215 | `AWIP` |
| Last Window: The Secret of Cape West | `YLUP` |

**Windows** (64-bit, 10 or 11): unpack the zip into a folder, start
`HotelDuskLastWindow.exe` and add your ROMs on the start page. The first start of a
game takes a few seconds longer. The start page also has the settings, the controls
and your saved games. The F1 menu in a game has a button that leads back to it.

**Android** (8 or newer, 64-bit ARM, Vulkan): install the `.apk`, open the app and add
your ROMs. Play with your finger on the right page. On the left page you walk the way
Kyle looks: drag up to go forward, and to the side to look around. The buttons are next
to the pages, and "Fast" stays on until you touch it again. The saved games are inside
the app and are deleted with it, so export yours before you uninstall it.

You hold the console like a book, so the two screens are its two pages. The pen works on
the right page.

| | Keyboard and mouse | Gamepad (Xbox names) |
| --- | --- | --- |
| Pen | left button, or C | right stick and RT |
| Second finger | right button, or V | L3 |
| D-pad | arrow keys, or W, A, S, D | D-pad or left stick |
| A, B, X, Y | F, Z, X, Y | A, B, X, Y |
| L, R | Q, E | LB, RB |
| START, SELECT | Enter, left Shift | Start, Select |
| Close the lid | Space | LT |
| Mic sound (blowing) | M | R3 |
| Fast forward | hold Tab | choose a button in the menu, then hold it |
| Past dialogue | H | choose a button, or open it from the menu |
| Menu | F1 | Start and Select together |
| Full screen | F11 or Alt+Enter | in the menu |

The F1 menu changes keys, picture, sound and languages. The language of the game
changes after a restart.

### Puzzles that need more than the pen

- **Two things at once.** Point at one and hold the **right** button. Keep holding it,
  point at the other and hold the **left** button too. Then move the mouse. On a
  touchpad, hold V and C instead; with a gamepad, L3 and then RT.
- **Closing the console.** Hold Space for a moment.
- **Blowing.** Hold M. The game does not listen to the microphone of the PC.
- **Stuck?** While a puzzle is open, the F1 menu has the button "Skip this puzzle".
  The story goes on as if you had solved it.

### Your files

Everything of yours is in the folder `data` next to the program: saved games, settings
and `backups` with older copies of your saved games. Put `.bps` or `.ips` patches into
`patches` for Hotel Dusk and `patches-last-window` for Last Window. `cache` holds the
translated code of your games: do not share it.

## How well it works

Hotel Dusk can be played to the end in the original project. Last Window has been
played by a test script and by one player for some time, but **not to the end yet**.
All 41 puzzles on its list were skipped once, and the story went on. If something
stops, please open an issue with `data/error.log` and say where you were.

## What is different from the console

- The graphics card draws the 3D scenes at the full resolution of the window.
- The drawings of the characters and other 2D pictures are redrawn for large screens
  by a small neural network from
  [Anime4K](https://github.com/bloc97/Anime4K). A graphics card that is too slow
  for it gets a simpler method by itself, and the better one again when it is no
  longer busy.
- The F1 menu has a switch for that ("Sharpen characters and drawings"), and two more
  that are off at first: smooth text, and smooth textures in the 3D scenes.
- The two pages are next to each other. The menu can move them apart, up to the width
  of the hinge of the console: then the pictures that cover both pages line up. It can
  also make them smaller or, on Android, larger, with the buttons on them.
- The camera no longer shakes slightly in places where it did on the console, and
  characters leave no trail when they walk.
- The text, the puzzles and the usual speed are the same.

## Building it

You need Rust and, for the way below, the C compiler of Visual Studio.

```
cargo run --release -p hd-recomp -- <rom.nds> --translate
cargo run --release -p hd-runtime -- <rom.nds>
```

The first command writes the translated code to `generated/` or, for Last Window,
`generated-lw/`. Both stay on your PC, and the second command compiles them into the
program. The releases for players are made by `tools/package.ps1` and
`tools/package-android.ps1`. They contain no code of the games: the program translates
the ROM itself and compiles it with [TinyCC](https://bellard.org/tcc/).

| | |
| --- | --- |
| `crates/hd-format` | the compressed files of the game |
| `crates/hd-rom` | the parts of a ROM |
| `crates/hd-arm` | the ARM and Thumb decoder |
| `crates/hd-recomp` | finds the functions and translates them to C |
| `crates/hd-runtime` | memory, graphics, sound and the rest of the console |
| `crates/hd-android` | the app for Android around it |

Tests that need the ROM read its path from the environment variable `HD_ROM`
and skip themselves without it.

## Sources

[GBATEK](https://problemkaputt.de/gbatek.htm), the ARM manuals, and
[melonDS](https://github.com/melonDS-emu/melonDS),
[N64Recomp](https://github.com/N64Recomp/N64Recomp) and
[ds-decomp](https://github.com/AetiasHax/ds-decomp) to look things up. No code
was copied from them.

## License

The code is under the [MIT license](LICENSE). The picture of the start page is
drawn for this project and shows nothing from the games; its fonts, Squada One and
Alegreya Sans, are under the [SIL Open Font License](crates/hd-runtime/src/front/OFL.txt).

The games, their music and their pictures belong to their owners.
