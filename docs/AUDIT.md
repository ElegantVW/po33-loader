# Knock audit

Checked 2026-12-03 against `main`. Knock is a Grove instrument. It is not in the menagerie.

## What holds

- One window, sixteen pads, a 40-second bar shared by every pad. A sound that would pass the bar is refused and the other pads stay.
- A short file is one pad. A file longer than 40 seconds, or a name containing "backup", is a whole-machine transfer. Clicking a backup decodes it onto the pads with libpo. The raw modem is not played on the speakers. **Send this transfer** still sends the original file and asks first, because a receive erases the unit.
- **Clear all** replaces the pad memory with an empty pack. Drawn clips stay.
- Clicking a filled melodic pad plays that clip. Clicking a filled hit plays that hit. Both use the listen device. Play and Send stop that mixer.
- Keys and the on-screen piano start one voice per note. A new note does not restart the others. Letting go damps the voice. Nothing is written on the roll.
- Config uses the `directories` crate (`pt` / `ElegantVW` / `po33-loader`). Windows keeps it under Roaming. Linux uses the XDG config dir. macOS uses Application Support. The test `config_follows_the_operating_system` checks the layout of the machine it runs on.
- Paths in the scanner are stored with `/`. Pack folder names reject `\` and `/` and the other characters Windows forbids, so a pack saved on one system can be opened on another.
- The audio path is cpal: WASAPI on Windows, Core Audio on macOS, ALSA on Linux. No Windows-only crate. The vendored decoder is C99 (`cc`).
- Transfer audio opens the pack-output device only. Listen, a pad click, a hit click, and Space open the listen device. **Send** on one pad uses the pack output. A whole-machine send still asks, and still requires **Headphones are unplugged**. That send does not clear the pads in memory.
- The app does not open the network, does not change the system volume, and does not write packs, the config, or a contact address into git.
- libpo is vendored and used to decode a backup onto the pads. Knock does not build a new modem file. It plays a file you already have, or audio it rendered for one pad.

## What the tests do not cover

- A real sound device. `plays_and_stops_a_short_tone` stays ignored so CI does not need a speaker.
- A physical PO-33. Backup decode is checked with a generated one-slot transfer. Pattern notes inside a backup are not drawn; the format does not settle that map.
- GitHub Actions runs `cargo test` on Ubuntu, Windows, and macOS. That is the compatibility check. This machine ran the Windows job locally.

## Left as they are

- Grove launches Knock with `bin/knock` and `KNOCK_BIN`. The heavy binary is built on the machine (`build.sh install`), not stored in faeOS.
