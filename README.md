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

## Make a kit

Open **Make**. Add up to 16 of your own hits, one per pad. Empty pads are skipped, and the first filled pad becomes slice 1.

The bar is the PO-33's recording memory: 40 seconds for the whole unit. Teenage Engineering does not publish a sample rate or a byte size, so the bar is time. A hit that would pass 40 seconds is refused, and Save will not write that kit. Silence between hits counts, because the unit records it. A full bar means the kit fills an empty PO-33. Sounds already stored on the unit leave less room.

**Save kit** writes a stereo 16-bit wav into the chosen folder. **Listen** plays that kit through the selected output. Listen is not a transfer, and it does not change the computer's volume.

To store it: hold **record** and one drum pad (9–16), then press Play on the Load view. That fills one slot. The PO-33 cuts the file on transients. A quiet hit can be missed, and a long decay can stick to the next one. Hold FX until the screen says `tri`, and trim that slice on the unit.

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
