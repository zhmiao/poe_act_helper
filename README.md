# PoE2 Act Decoder

A Rust rewrite of the act decoder from [exile-UI](https://github.com/Lailloken/Exile-UI) for Path of Exile 2.
It runs as a normal desktop window next to the game. There's no in-game overlay.

## What it does

- **Zone layouts.** It reads the game's `Client.txt` log to see which zone you entered, then shows the possible layouts for that zone.
- **Deep decoder.** Left-click (or press 1-9) on the layout you see. Pictures marked ▼ have a deeper choice, so you narrow it down step by step. Right-click rules a layout out. Backspace goes back a level, Esc resets the zone. Rotate and flip buttons match the picture to your minimap. Picks reset when you enter a new instance of the zone (new seed).
- **Leveling guide.** exile-UI's PoE2 guide with icons and colors. It moves to the next step when you enter the step's target zone. If you enter a zone the guide only reaches later (for example you played while the app was closed), it catches up to that zone. Towns, hideouts and zones you already went through don't move it. There are ◀ ▶ buttons and "Jump to my zone". Hint pictures show up under the steps that mention them.

## Running

On Windows, run `poe2-act-decoder.exe`. It looks for `Client.txt` in the usual Steam and standalone folders. If it can't find it, set the path under ⚙ Settings.
The first time you run it, click **Download zone layouts** (about 13 MB from exile-UI's `layouts_2` branch on GitHub).

The settings and layout images are kept in `%APPDATA%\poe2-act-decoder\`.

## Building

```
cargo build --release                                  # for this machine
cargo build --release --target x86_64-pc-windows-gnu   # Windows exe from Linux (needs mingw-w64)
cargo test                                             # unit tests
cargo test -- --ignored                                # also tests the real layout download
```

## Code map

- `src/log.rs`: reads and follows Client.txt (`Generating level N area "ID" with seed S`)
- `src/layouts.rs`: the layout image index, the deep decoder rules, rotate/flip, and the downloader
- `src/guide.rs`: loads the guide, handles step filtering and the target zone, and turns the markup into colored pieces
- `src/areas.rs`: zone names and acts
- `src/app.rs`: the egui window

## Credits

The layout images, guide, zone data, icons and hint pictures all come from exile-UI by Lailloken, under the MIT license (`assets/EXILE-UI-LICENSE.md`).
