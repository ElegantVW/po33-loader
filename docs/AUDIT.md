# Audit

Checked against the source of Knock 0.2.0. This is a reading of the program, not a third-party review.

- Transfer audio opens the pack-output device only. Listen and Space open the listen device only. `send_pad` passes the transfer device into the listen path, so a pad send uses the jack. `listen_slot` and the roll pass the listen device.
- Nothing in the program sets the Windows volume. There is no volume API.
- A file over 40 seconds cannot be sent as one pad. `transfer_kind` returns a whole-machine transfer when the duration is greater than 40, or when the file name contains "backup". Placing that file selects it and refuses the pad.
- Send of a whole-machine file still requires the erase confirmation and the headphones checkbox. The in-memory pads are not cleared by that send.
- The program does not open the network and does not write packs, the config, or a contact address into git.
- libpo is not linked. The program does not generate a transfer signal. It plays a file you already have, or audio it rendered for one pad.
