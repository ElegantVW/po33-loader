# Knock

Sixteen pads for a [Teenage Engineering PO-33 K.O!](https://teenage.engineering/guides/po-33/en). A short sound goes on one pad. A long transfer is the whole machine.

The PO-33 does not read files over USB. A pack leaves the computer through a stereo cable. Knock plays that audio. It does not download packs, and it does not ship anyone else's sounds. It is an instrument in Grove, not a mind, so it is not in the menagerie.

## The pads

The window is the same sixteen squares as the PO-33:

```
13  14  15  16     drums
 9  10  11  12
 5   6   7   8     melodic
 1   2   3   4
```

Click a melodic pad that has a sound and it plays. Click a hit and that hit plays. Drop a file from the list onto a pad, or onto a hit. **Put on pad** uses the selected file. **Clear pad** drops that pad. **Clear all** drops every pad and leaves the drawn clips. **Listen** plays the pad on the speakers. **Draw** opens the roll for that pad under the grid. Space plays every drawn clip together. The pattern stays in the app. The PO-33 receives audio.

The bar is the whole unit: 40 seconds, shared by every pad. A sound that would pass 40 seconds is refused, and the other pads stay as they were.

**Save pack** writes one stereo 16-bit wav per filled pad, `01.wav` through `16.wav`, plus `clips.json`. Those files are sounds, not a transfer signal.

## Two kinds of file

Knock measures a file before it will send it.

A file longer than 40 seconds is a whole-machine transfer. So is a file whose name contains "backup", even when the recording is short. Clicking it decodes the backup onto the sixteen pads: melodic sounds on 1–8, drum slices on 9–16. The raw signal is not played through the speakers. Drag a pad onto another pad to move it, or drop it outside the squares to remove it. Drop a short sound on a pad to add it. **Send this transfer** still sends the original file unchanged. The melodic slots land on the unit only if it is receiving: hold **write + sound + record** until the screen says `rcv`, check **Headphones are unplugged**, and press **Send this transfer**. `End` means it landed. `Err` means try again. A receive erases the samples and patterns already on the unit. Knock asks before it sends. **Send** on a pad plays that pad only.

A file of 40 seconds or less, and not named as a backup, is one sound. **Send this pad** plays that pad only. Hold **record** and the same key, from 1 to 16. The other slots on the unit stay.

**Listen on** is where clips are heard. **Pack output** is the device the cable is plugged into. A first launch prefers a headphone jack when Windows lists one and nothing has been chosen yet. A choice you make is kept, including a monitor. Listen never opens the pack output, and the pack never opens the listen device. Knock does not change the computer's volume.

1. Plug a stereo 3.5 mm cable from the pack output into the PO-33 line in on the left side. If the jack does not appear, press **Refresh devices**.
2. Turn the computer volume all the way up. Disconnect Bluetooth headphones. Turn off spatial sound and audio enhancements on that output. Those break the signal.

## Draw

Each pad keeps its own clip: an instrument, its knobs, and the notes. **Keys** (shortcut **M**) holds the letter keys as one chord and only plays it. A second note does not cut the one that is already ringing. **Piano** shows one octave; shift-click latches a key. Neither writes on the roll. Click a file to preview it. A full backup says so and opens onto the pads instead. Arrow keys move through the list after a file is clicked, and **Preview** plays each short file as the selection moves. Drag a file onto a pad to place it. **B** is Draw and **V** is Select on the roll. **Ctrl+Z** undoes a finished gesture. **Use in slot** bakes the clip into that pad. One drawn note becomes a scale on the PO-33, and key 5 plays the original pitch. A drawn chord or riff stays that shape on every key. A drum clip can go **To pads** or **Bounce loop**.

The presets start in a lo-fi pocket: suitcase, stab, and soft Rhodes, an upright, a detuned saw pad, a soft resonant bass, a sine sub, a muted pluck, a bell pluck, an 808, and a drum rack.

## Build

Rust 1.87 or newer.

```
cargo build --release
```

On Linux or macOS, `./build.sh install` copies the binary to `~/.local/lib/faeos/knock`. Grove's `knock` launcher finds it there, or at `~/po33-loader/target/release/knock`. Windows runs `target/release/knock.exe`. A desktop shortcut can point at that file.

`cargo test` is the same on Windows, Linux, and macOS. GitHub Actions runs it on all three. The config file follows the operating system: Roaming on Windows, the XDG config directory on Linux, Application Support on macOS. See `docs/AUDIT.md`.

The last folder, the listen device, and the pack output are remembered in that config file.

## Packs

Put wav, flac, aiff, ogg, or mp3 files in a folder, or in a folder directly inside it. Official transfer files are on [Teenage Engineering's PO-33 downloads page](https://teenage.engineering/downloads/po-33). Other packs stay with the people who made them.
