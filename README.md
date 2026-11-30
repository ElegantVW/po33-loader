# PO-33 Loader

Plays a soundpack out of the computer so a [Teenage Engineering PO-33 K.O!](https://teenage.engineering/guides/po-33/en) can take the transfer.

The PO-33 does not read files over USB. A pack is a stereo recording of its backup signal. This program plays that file. It does not download packs, and it does not ship anyone else's sounds.

## Load a pack

1. Plug a stereo 3.5 mm cable from the computer line out into the PO-33 line in on the left side.
2. Turn the computer volume all the way up. Disconnect Bluetooth headphones. Turn off spatial sound and audio enhancements on that output. Those break the signal.
3. Open PO-33 Loader, choose the folder that holds your packs, and pick the output the cable is plugged into.
4. Pick a file. Check **Headphones are unplugged**. Press Play.

Full backup: on the PO-33, hold **write + sound + record** until the screen says `rcv`, then press Play in the app. `End` means it landed. `Err` means try again. A full backup erases the samples and patterns already on the unit.

One melodic slot: hold **record** and a key from 1–8, then press Play. That stores the whole sound in that slot.

One drum slot: hold **record** and one drum pad (9–16), then press Play. That fills one slot and leaves the rest of the unit alone.

The app cannot tell a backup file from a slot file, so it asks which gesture you are using.

## Make a pack

Open **Make**. A pack has all 16 sound slots. Slots 1–8 are melodic: one sound each, played as a scale. Slots 9–16 are drum kits: up to 16 hits, and the PO-33 slices them. Empty slots use no time.

The bar is the whole unit: 40 seconds, shared by every slot. Teenage Engineering does not publish a sample rate or a byte size, so the bar is time. A sound that would pass 40 seconds is refused, and Save will not write that pack. Silence between drum hits counts, because the unit records it. A full bar fills an empty PO-33. Sounds already stored leave less room.

**Save pack** writes one stereo 16-bit wav per filled slot into a folder: `01.wav` through `16.wav`. **Listen** plays the selected slot. Listen is not a transfer, and it does not change the computer's volume.

This is not a backup squeal. It does not wipe the unit, and it does not store patterns. For each file, hold **record** and that same key, then press Play on Load. Play a melodic file into a key from 1–8, and a drum file into a key from 9–16. A quiet drum hit can be missed. Hold FX until the screen says `tri`, and trim that slice on the unit.

## Design a part

Open **Design**. Pick a Rhodes or a synth preset and move the knobs. The presets start in a lo-fi pocket: a suitcase electric piano, a short stab, a soft pad, a detuned saw pad, a soft resonant bass, and a sine sub.

The grid is two bars. Press an empty cell and drag right to draw a note. Press a note to remove it. Notes stacked in the same column are a chord. Notes that start later are a riff. **Minor 7** and **Minor 9** stamp a chord you can edit. **Clear** empties the grid.

The keys preview the tone. They do not write on the grid. **Listen** plays the grid. **Use in slot** bakes it into the pack. One drawn note becomes a scale on the PO-33, and key 5 plays the original pitch. A drawn chord or riff stays that shape on every key. A drum slot takes the first empty hit.

Listen is not a transfer, and it does not change the computer's volume.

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
