# iPhone notifications on the Watch 3 Pro

Stub 36 (Watch 3 Pro, header v8) makes the stock notification popup look closer to the iPhone's own, with no phone
app needed for the notifications themselves. The watch still talks to iOS over ANCS as stock; the stub asks for more
of each notification and lays the popup out again:

- the app's icon (from an icon pack, else the stock icon) and an app line, "WhatsApp  now";
- the title in font36M, then the subtitle (the group or thread name) on its own line;
- the full message, up to 1000 bytes, in a scrolling body instead of the stock 180;
- the actions iOS offers ("Reply", "Mark as Read", "Clear") as pills that send PerformNotificationAction;
- a notification removed on the phone closes its popup;
- every app notifies, not only the ones a phone app switched on.

Watch Pro 2 stubs refuse the icon slot and the seen command.

## The gate

The stock parser drops a notification whose app type is off in a 32-byte mask (`0x3800B39C`) that a phone app writes.
Without one, most apps stay off. For each notification the stub opens the mask, runs the stock parser and puts the
mask back, so the stock store, list and popup run as before. To leave it to a phone app as stock, write a file
`/NAND:/wp2apps/notify.cfg` whose first byte is `p`; then only an app that has an icon in the pack is let through on
top of the phone's mask. The file is read once per boot.

## Icon pack

The phone companion apps build the pack: the watch keeps a list of the app ids it has had notifications from
(`apps.seen`, read with the SEEN command `0x90AA`), the iOS app looks each one up in the App Store
(`https://itunes.apple.com/lookup?bundleId=`, `artworkUrl512` and `trackName`), the Android app asks PackageManager.
Both mask the art to a rounded square on black, scale it to 48x48 and install the pack. For development and the
emulator:

```bash
wp2apps icons pack path/to/pngs --output pack.bin     # <app id>.png files, names.txt lines "<app id> <name>"
wp2apps icons install pack.bin --address <watch>      # the next popup shows it
wp2apps icons remove --address <watch>                # the stock icons again
wp2apps icons seen --address <watch>                  # the app ids (personal data: show them to the owner only)
```

- App icons belong to their makers: build a pack per user, never commit one or ship it in a release.
- App ids are personal data: they never leave the user's own phone or computer, and nothing logs them.

Format (`wp2_core::notice`, `src/wp2apps/icons.py`, the companion's `NotificationIcons`):

| Part | Layout |
|---|---|
| Header, 16 B | `"WPIC"`, u16 version 1, u16 count 1..128, u16 side 48, u16 format 1 (RGB565 opaque), 4 zero bytes |
| Index | count entries of 40 B, sorted by hash: u32 FNV-1a 32 of the app id, u32 offset, u8 name length, 31 B UTF-8 name |
| Pixels | 48 x 48 RGB565 little-endian per icon |

The pack goes over the install channel (BEGIN, DATA `0x90A9`, END) into slot `0xF9` (`/NAND:/wp2apps/T.pkg`). END
checks the CRC, the header and every index entry, and the pack is used from the next notification on; DELETE `0xF9`
removes it.

SEEN `0x90AA`, request `[index]`, reply `[status, count, length, id]`: the index-th app id of up to 128, in the order the watch first saw them,
ids up to 62 bytes.

## How it works

Four patches, all in `firmwares/fmc/wp3-stub/src/notice.rs`, addresses in `wp2_core::notice::wp3` (Watch 3 Pro
1.0.1.77):

| Site | Stock | Hook |
|---|---|---|
| `0x1003A83E` `bl 0x100392D8` | Notification Source handler | keeps the EventFlags of the last 8 uids; a Removed event closes the popup if it shows that uid |
| `0x1003B252` `bl 0x1003AB2C` | attribute request (ids 0..5, MTU limits) | asks for ids 0..7: title and subtitle up to 64 bytes, message up to 1000 |
| `0x1003A854` `bl 0x10039398` | Data Source parser | reassembles the reply (it comes in pieces with no header), keeps the extras, opens the gate and gives the stock parser a reply with ids 0..5 only, title and message cut to what it stores (it gives up at id 6) |
| word `0x10001478` | popup `0x128` proc `0x10053FB5` | runs the stock proc, then on create and paint lays the popup out again from the extras; on close frees its fonts |

The app name comes in iOS's GetAppAttributes reply, a moment after the popup is up. The BLE thread only stores it (the
last 8 apps, in RAM); an lv_timer on the UI thread puts it on the app line when it lands, so an app's first
notification shows "now" for a moment, later ones show the name at once. A pack name, when the pack has the app, wins.

The popup only changes when the newest stored title matches the notification the stub holds, so anything else that
opens the popup keeps the stock look.

## Testing

`scripts/notify/ancs_phone.py` (Bumble, `pip install bumble`) plays a fake iPhone against an emulator instance: it
pairs, serves ANCS and AMS, sends the notifications of a JSON script and logs every Control Point write. The emulator does not mark the phone as an iPhone
by itself; set the flag before it connects: `set {char}0x38006ee1=1`. Use only made-up notification contents.
