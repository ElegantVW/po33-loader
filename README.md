# PO-33 Loader

Plays a soundpack out of the computer so a [Teenage Engineering PO-33 K.O!](https://teenage.engineering/guides/po-33/en) can take the transfer.

The PO-33 does not read files over USB. A pack is a stereo recording of its backup signal. This program plays that file. It does not download packs, and it does not ship anyone else's sounds.

## Load a pack

1. Plug a stereo 3.5 mm cable from the computer line out into the PO-33 line in on the left side.
2. Turn the computer volume all the way up. Disconnect Bluetooth headphones. Turn off spatial sound and audio enhancements on that output. Those break the signal.
3. Open PO-33 Loader, choose the folder that holds your packs, and pick the output the cable is plugged into.
4. Pick a file. Check **Headphones are unplugged**. Press Play.

Full backup: on the PO-33, hold **write + sound + record** until the screen says `rcv`, then press Play in the app. `End` means it landed. `Err` means try again. A full backup erases the samples and patterns already on the unit.

One drum slot: hold **record** and one drum pad (9–16), then press Play. That fills one slot and leaves the rest of the unit alone.

The app cannot tell a backup file from a sliced kit, so it asks which gesture you are using.

## Build

Rust 1.87 or newer.

```
cargo build --release
```

The binary is `target/release/po33-loader` (`po33-loader.exe` on Windows).

On Windows, a desktop shortcut can point at that exe. Linux and macOS run the same binary.

The last folder and output device are remembered in the user config directory.

## Packs

Put wav, flac, aiff, ogg, or mp3 files in a folder, or in a folder directly inside it. Official transfer files are on [Teenage Engineering's PO-33 downloads page](https://teenage.engineering/downloads/po-33). Other packs stay with the people who made them.
