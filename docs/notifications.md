# iPhone notifications on the Watch 3 Pro

Stub 67 (Watch 3 Pro, header v7) makes the stock notification popup look closer to the iPhone's own, with no phone
app needed for the notifications themselves. The watch still talks to iOS over ANCS as stock; the stub asks for more
of each notification and lays the popup out again:

- the app's icon (from an icon pack, else the stock icon) and an app line, "WhatsApp  now";
- the title in font36M, then the subtitle (the group or thread name) on its own line;
- the full message, up to 1000 bytes, in a scrolling body instead of the stock 180;
- the actions iOS offers ("Reply", "Mark as Read", "Clear") as pills that send PerformNotificationAction;
- a notification removed on the phone closes its popup and leaves the watch's list;
- every app notifies, not only the ones a phone app switched on.

The notification list (swipe up from the face) gets the same treatment:

- each card shows the app's icon and name, the title, the subtitle, then the stock preview and date;
- a card's detail page shows the pack icon and the subtitle, and asks iOS for the whole message again (the watch
  stores only 180 bytes, iOS keeps all of it), then adds the iPhone's action ("Reply", "Mark as Read") as a pill;
- deleting a card on the watch, or Clear All, sends the negative action, so the iPhone clears it too; the action pill
  sends the positive action and removes the card.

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

The pack goes over the install channel (BEGIN, DATA `0x90A9`, END) into slot `0xF8` (`/NAND:/wp2apps/T.pkg`). END
checks the CRC, the header and every index entry, and the pack is used from the next notification on; DELETE `0xF8`
removes it.

SEEN `0x90AA`, request `[index]`, reply `[status, count, length, id]`: the index-th app id of up to 128, in the order the watch first saw them,
ids up to 62 bytes.

## How it works

Eleven patches, all in `firmwares/fmc/wp3-stub/src/notice.rs`, addresses in `wp2_core::notice::wp3` (Watch 3 Pro
1.0.1.77):

| Site | Stock | Hook |
|---|---|---|
| `0x1003A83E` `bl 0x100392D8` | Notification Source handler | keeps the EventFlags of the last 8 uids; a Removed event closes the popup if it shows that uid |
| `0x1003B252` `bl 0x1003AB2C` | attribute request (ids 0..5, MTU limits) | asks for ids 0..7: title and subtitle up to 64 bytes, message up to 1000 |
| `0x1003A854` `bl 0x10039398` | Data Source parser | reassembles every reply (it comes in pieces with no header), keeps the extras, opens the gate and gives the stock parser only whole replies: a notification with ids 0..5, title and message cut to what it stores (it gives up at id 6), and an app name while the stock waits for one |
| word `0x10001478` | popup `0x128` proc `0x10053FB5` | runs the stock proc, then on create and paint lays the popup out again from the extras; on close frees its fonts |
| `0x1005F72C` `bl 0x10138C20` | end of the list's card builder, before the crown focus | relays the cards out: icon, app name, title, subtitle, as a flex column |
| `0x100603B4` `bl 0x10138C20` | end of a card's detail page | pack icon, subtitle, the action pill, and the whole message fetched again |
| `0x1005F338`, `0x1005FDDA`, `0x1005FE64` `bl 0x101C977C` | delete one stored notification | queues the negative action for it, then the stock delete |
| `0x1005F3AA` `bl 0x101C979E` | Clear All | queues the negative action for every card, then the stock clear |
| word `0x10218374` | list view close `0x1005EF8D` (descriptor `0x10218354` + 0x20) | the stock close, then the list counts as closed and its scaled icons are freed |

Each stored notification is bound to its uid, app, subtitle and actions by a fingerprint of its store slot (type,
time, title), so the binding follows the slot as the store shifts its ages. Ten bindings, one per slot.

The detail page fetches the message by posting the stock ANCS event 7 with the uid (`0x1003AD84`), the same path a new
notification takes, so it waits its turn if the Control Point is busy. The Data Source hook recognizes the reply by
its uid and keeps it from the stock parser, which already stored that notification.

One lv_timer on the UI thread (`service`, every 100 ms) does the work the BLE thread must not touch:

- it sends the queued actions one at a time when the Control Point is free;
- it puts the fetched message on the detail page;
- it deletes a card iOS removed and, when the list is open, builds the cards again (`0x1005F43C`, as the stock delete
  pill does); while a detail page is up it waits, because the page's delete pill holds a store index;
- it puts the app name on the popup's line. The name comes in iOS's GetAppAttributes reply, a moment after the popup
  is up; the BLE thread only stores it (the last 8 apps, in RAM). An app's first notification shows "now" for a moment,
  later ones show the name at once. A pack name, when the pack has the app, wins.

Pack icons are scaled to the size of the stock icon they replace in the list and on the detail page.

### Replies in pieces

The stock Data Source parser is a state machine that carries its state from one call to the next, with a mode
(`0x3805E1D2`): 0 for notification replies, 1 while it waits for a GetAppAttributes reply. Two notifications close
together put the next request on the air while the first reply is still coming in, and iOS answers in order. So the
hook never drops a reply half way for a new request, and never hands the stock parser a piece whose start it did not
see: read as a start, such a piece stores message text as titles, or reaches the mode 1 parser in its attribute-id
state, where a text byte indexes the attribute-name table and the BT RX thread takes a bus fault. A reply in progress
is given up only when the next fragment opens the reply to another uid the stub asked for, or comes more than 2
seconds later. A notification reply that arrives in mode 1 is parsed in mode 0 (the stock would drop it, so it would
neither pop up nor reach the list), then the mode is put back unless the parse asked for an app name of its own. An
app name reply goes to the stock only in mode 1 and only for the app the stock asked for last (`0x380618D5`), with
the mode 1 parser set back to its first state: that parser steps over the reply's app id by the length of the id it
asked for, so with two requests in flight the other app's reply would put a letter of its id where it reads the
attribute id.

### The popup on a new notification

The stock paint shows the newest stored record. The hook lays the popup out from that record's binding, never from
the newest reply (a later one the stock dropped, or one the paint has not caught up with). A new record on the same
popup rebuilds the app line, the subtitle and the buttons, and the body shows the stub's own copy of the message,
because the body label keeps the pointer it is given. A record with no binding keeps the stock texts with no extras.

## Testing

`scripts/notify/ancs_phone.py` (Bumble, `pip install bumble`) plays a fake iPhone against an emulator instance: it
pairs, serves ANCS and AMS, sends the notifications of a JSON script and logs every Control Point write. The emulator does not mark the phone as an iPhone
by itself; set the flag before it connects: `set {char}0x38006ee1=1`. Use only made-up notification contents.
