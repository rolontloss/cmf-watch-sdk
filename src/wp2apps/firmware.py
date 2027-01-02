import hashlib
import lzma
import re
import struct
import zlib

from . import aboutlabel, package

STOCK_SHA256_PREFIX = "30e7978c39d8fb79"
STUB_OFFSET = 0x25A080
HEAP_LITERALS = (0x188508, 0x188588, 0x1885F4)
HEAP_OLD = 0x676B80
HEAP_BASE = 0x380A9340
HEAP_NEW = 0x675B80
STUB_RAM = HEAP_BASE + HEAP_NEW
STUB_RAM_SIZE = 0x1000
APP_VBASE = 0x10000000
NOR_APP_OFFSET = 0x24000
NOR_APP_SIZE = 0x34B000
# own budget, the NOR app partition has ~964 KiB after app.bin (docs/recon.md); Ember's font is 0x27000 of it
STUB_MAX = 0x39000
STUB_HEADER = struct.Struct("<4sIIIIIII")
# header version 2 adds the watch face guard's hooks (fw/wp2-stub/src/wfguard.rs)
STUB_HEADER_V2 = struct.Struct("<4sIIIIIII5I")
# header version 3 adds the procedural widget type table and image list hook (fw/wp2-stub/src/wfproc.rs), the
# image format hooks (fw/wp2-stub/src/wfimg.rs) and the data source hook (fw/wp2-stub/src/wfsrc.rs)
STUB_HEADER_V3 = struct.Struct("<4sIIIIIII5I5I")
# header version 4 adds the wake hook (fw/wp2-stub/src/wfproc.rs, stub 13)
STUB_HEADER_V4 = struct.Struct("<4sIIIIIII5I5II")
# header version 5 adds the Grid View layout (fw/wp2-stub/src/applist.rs)
STUB_HEADER_V5 = struct.Struct("<4sIIIIIII5I5III")
# header version 6 adds the emoji font's open (fw/wp2-stub/src/emoji.rs, docs/emoji.md)
STUB_HEADER_V6 = struct.Struct("<4sIIIIIII5I5IIII")
# header version 7 adds the card list read (fw/wp2-stub/src/card.rs) and the deleted views' proc (view.rs), 0 = none
STUB_HEADER_V7 = struct.Struct("<4sIIIIIII5I5IIIIII")
CARDS_READ_CALL, STOCK_PROP_READ = 0x1009B7F8, 0x100E096C
# header version 8 adds the gesture callbacks (fw/wp2-stub/src/swipe.rs): a 3-pointer table the stock registers in
# place of its own; the literal is ui_service_register_gesture_default_callback's (docs/recon.md "Cinder: interactive
# back swipe")
STUB_HEADER_V8 = struct.Struct("<4sIIIIIII5I5IIIIIII")
GESTURE_LITERAL, STOCK_GESTURE = 0x10189144, 0x101FD85C
# header version 27: the table has a fourth word, the path of the animation the stock's scroll_end starts (its literal
# there, the only reference to the sine)
GESTURE_PATH = (0x10189008, 0x101D7C89)
# header version 9 adds the open animation (fw/wp2-stub/src/open.rs): the view stack push's `bl` of the jump
# (docs/recon.md "Open animation")
STUB_HEADER_V9 = struct.Struct("<4sIIIIIII5I5IIIIIIII")
PUSH_JUMP_CALL, STOCK_JUMP = 0x101893EC, 0x101891F8
# header version 10 adds the figOS face proc, the refusing proc and its view ids (firmwares/figos/wp2-stub)
STUB_HEADER_V10 = struct.Struct("<4sIIIIIII5I5IIIIIIIIIII")
# header version 11 adds the AOD hook (figOS's always-on display): early-suspend's call of the stock AOD enter
STUB_HEADER_V11 = struct.Struct("<4sIIIIIII5I5IIIIIIIIIIII")
# header version 15 adds the BLE disconnect alert hooks (fw/wp2-stub/src/ble.rs): three stock `bl` sites fired on
# phone disconnect
STUB_HEADER_V15 = struct.Struct("<4sIIIIIII5I5IIIIIIIIIIIIIIII3I")
BLE_DISCONN_SITES = (
    (0x1015F778, 0x1014C818),  # "Ble disconnected MAC"
    (0x100CC130, 0x101B9A32),  # "wewear connect: 0"
    (0x100E0568, 0x101464B4),  # r4 == 0 disconnect-only block
)
# header version 16 adds the composer's post (fw/wp2-stub/src/dots.rs): the view manager's only call of
# display_composer_post (docs/recon.md "Page dots")
STUB_HEADER_V16 = struct.Struct("<4sIIIIIII5I5IIIIIIIIIIIIIIII3II")
POST_CALL, STOCK_POST = 0x1018D0BE, 0x1010184C
# header version 17 adds UTF-8 safe notification copy & iOS ANCS fixes (fw/wp2-stub/src/msg.rs)
STUB_HEADER_V17 = struct.Struct("<4sIIIIIII5I5IIIIIIIIIIIIIIII3II5I")
STOCK_MEMCPY = 0x101BF3AA
MSG_TITLE_COPY_CALL, MSG_BODY_COPY_CALL = 0x100C463E, 0x100C468A
MSG_BODY_OFF_FIX = (0x100C463C, bytes.fromhex("0a93"), bytes.fromhex("0a96"))  # str r3 -> str r6 (unclamped title_len)
MSG_BLE_TITLE_LIMIT = (0x100D4E6A, bytes.fromhex("3a2b"), bytes.fromhex("fe2b"))  # cmp r3, #58 -> #254
MSG_DETAIL_TITLE_WRAP = (0x10072CA4, bytes.fromhex("4b1c4ff6fe711940"), bytes.fromhex("490000bf00bf00bf"))  # 2-line title
ANCS_TITLE_COPY_CALL = 0x100530E8
ANCS_REQ_ATTRS_CALL, STOCK_ANCS_WRITE_CP = 0x100536D6, 0x10053598
ANCS_DS_NOTIFY_CALL, STOCK_ANCS_DS_NOTIFY = 0x100533D0, 0x10052A64
# header version 18 adds the message popup's open and its buzz (fw/wp2-stub/src/notes.rs)
STUB_HEADER_V18 = struct.Struct("<4sIIIIIII5I5IIIIIIIIIIIIIIII3II5I2I")
# header version 19 adds Ember's quick settings (shade.rs: the proc of the control centre's view) and its font (font.rs:
# the `bl fs_open` in the text font reader 0x10182DCC, so every opener of a font gets the firmware's own copy)
STUB_HEADER_V19 = struct.Struct("<4sIIIIIII5I5IIIIIIIIIIIIIIII3II5I2I3I")
CTRL_VIEW, CTRL_PRESENTER = 1, 0x1006E45D
FONT_OPEN_CALL = 0x10182E32
# sport_prepartion_view's label "GPS" is 68 px wide, in our letters (font32) the word takes 73 and its S went to a second
# line: movs r1, #68 -> #80; the next thing in the row starts 130 px after the label's icon
GPS_LABEL_WIDTH = (0x1007B48E, bytes((68, 0x21)), bytes((80, 0x21)))
# and the user's accent in the stock UI (accent.rs, a table of 4 hooks and 10 colors): the b.w at the end of the 7 lv_obj_set_style_*
# setters that take a color, of lv_style_set_text_color, the 4 chart series drawn in the accent, and the cache clean
# after a picture is decoded
ACCENT_OBJ = tuple((at, 0x101C6F9A) for at in (0x101C7374, 0x101C739E, 0x101C73D2, 0x101C7406, 0x101C743A, 0x101C748C,
                                               0x101C74C0))
ACCENT_STYLE = ((0x101CC77E, 0x1013B0A4),)
ACCENT_SERIES = tuple((at, 0x10136128) for at in (0x100707FE, 0x10081682, 0x100A1B34, 0x100A26EC))
ACCENT_PICTURE = ((0x10187C54, 0x101BEE00),)
# and the literal of 0x100DAC8C, the ten colors a face can have (the editor's dots and every face read them there)
ACCENT_FACES = (0x100DAC9C, 0x101FF59C)
# and the activity rings, sRGB words and the RGB565 `movw r1` of the card's three numbers: calories, exercise and stand in
# the colors of the Apple Watch (docs/recon.md "Activity rings"); the icons are accent.rs's
RINGS = (0xFA114F, 0xA6FF00, 0x00FFF6)
RING_WORDS = (((0x10081DC0, 0xFB471F), (0x1009BFB8, 0xFB471F)),
              ((0x10081DD0, 0xE3E1E6), (0x1009BFC0, 0xE3E1E6)),
              ((0x10081DD4, 0xABABAF), (0x1009BFC4, 0xABABAF)))
RING_MOVW = ((0x1009BF04, 0xFA23), (0x1009BF4A, 0xE71C), (0x1009BF90, 0xAD55))
# header version 20 adds the round scroll bar's look (scrollbar.rs, a table of 4 hooks): the event callback in the class
# of jx_scroll_bar, its two scroll callbacks (down, sideways) and the callback of the timer that hides it
STUB_HEADER_V20 = struct.Struct("<4sIIIIIII5I5IIIIIIIIIIIIIIII3II5I2I4I")
SCROLL_BAR = ((0x101F36CC, 0x100D9235), (0x100D94E4, 0x101B62B3), (0x100D94E8, 0x101B63A3), (0x100D92F8, 0x101B6291))
# header version 21 adds the outline of a slot in the watch face editor (frame.rs): the call that gives a face's frame
# (item type 8) its picture
STUB_HEADER_V21 = struct.Struct("<4sIIIIIII5I5IIIIIIIIIIIIIIII3II5I2I5I")
SLOT_FRAME = (0x100DD9DC, 0x1005A02C)
# header version 22 adds the way back of the screen transitions (fx.rs): the `bl`s of the jump in the view stack's pop
# and reset, the display engine driver's compose, a word of its API, and the presenter of the boxes' view (docs/recon.md "Transitions on the composer")
STUB_HEADER_V22 = struct.Struct("<4sIIIIIII5I5IIIIIIIIIIIIIIIII3II5I2I9I")
DE_COMPOSE = (0x101F6DC0, 0x2FFB35BD)
BOX_VIEW, BOX_PRESENTER = 0x3E, 0x100D8A61
POP_JUMP_CALLS = (0x1018981E, 0x101895DC)
# ... and every request to the heap that views, pictures and apps share, before its allocator stops the watch for lack
# of a block (docs/recon.md "JHeap never returns NULL")
HEAP_CALLS, STOCK_HEAP_ALLOC = (0x10188538, 0x10188564, 0x101885CE), 0x10147124
NOTE_SITES = (
    (0x100D7496, 0x100E58D0),  # the popup's open
    (0x100E595A, 0x100E08B8),  # its vibration
)
# header version 23 adds extended BLE BAS (0x2A19 + 0x2BED) & HFP battery sync (fw/wp2-stub/src/bat.rs)
STUB_HEADER_V23 = struct.Struct("<4sIIIIIII5I5IIIIIIIIIIIIIIIII3II5I2I9I2I")
BAS_SVC_ENTRY, STOCK_BAS_ATTRS, STOCK_BAS_COUNT = 0x101DF304, 0x101FCE2C, 4
BAT_CHECK_CALL, STOCK_BAT_GET = 0x1014A4FE, 0x101CE70E
# header version 24 adds Ember's player: the proc of the music view (music.rs) and the entry of the music widget
# (music_widget.rs)
STUB_HEADER_V24 = struct.Struct("<4sIIIIIII5I5IIIIIIIIIIIIIIIII3II5I2I9I2II")
# header version 25 adds the proc of the Activity view and the create of the grey activity widgets (activity.rs)
STUB_HEADER_V25 = struct.Struct(STUB_HEADER_V24.format + "2I")
# header version 26 adds the hook of MOTOR_CALL and "Custom" in Haptic: its rows (data) and three hooks (vibration.rs),
# the proc of the charger's box (charge.rs) and the step to another color in the face editor (accent.rs)
STUB_HEADER_V26 = struct.Struct(STUB_HEADER_V25.format + "7I")
# header version 28 adds the call of the heart rate's driver (heart.rs, docs/recon-health.md "Heart rate")
STUB_HEADER_V28 = struct.Struct(STUB_HEADER_V26.format + "I")
HEART_CALL, STOCK_HEART = 0x101050E4, 0x10104B8C
# header version 29 adds continuous tracking (ppg.rs): the two calls of the VC9202 driver's step (docs/recon-health.md
# "Beat intervals")
STUB_HEADER_V29 = struct.Struct(STUB_HEADER_V28.format + "I")
PPG_CALLS, STOCK_PPG = (0x10104C2E, 0x10104D96), 0x101048A0
MUSIC_VIEW, MUSIC_PRESENTER = 0x90, 0x10073F59
ACTIVITY_VIEW, ACTIVITY_PRESENTER = 0x79, 0x10081DF5
MUSIC_WGT, STOCK_MUSIC_WGT = 0x5C, 0x101F0758
# {wgt_reg entry: its create}: calories 7 and 8, stand 13 and 14, exercise 19 and 20; activity.rs has the same creates
RING_WGTS = {0x101F0238: 0x1009DD61, 0x101F0260: 0x1009E0D5, 0x101F0A7C: 0x100A6F41, 0x101F0AA4: 0x100A72C9,
             0x101F0500: 0x100A0279, 0x101F0528: 0x100A05E9}
AOD_CALL, STOCK_AOD_ENTER = 0x1005E13C, 0x100677C0
# header version 12 adds the launcher's key callback (fw/wp2-stub/src/key.rs): the literal it registers with
# ui_manager_register_callback(3, …) at 0x1005DEAC (docs/recon.md "Launcher key handler"); and setlist_view's layout
# (fw/wp2-stub/src/settings.rs): +0xC of its presenter descriptor 0x101F1EB8
STUB_HEADER_V12 = struct.Struct("<4sIIIIIII5I5IIIIIIIIIIIIII")
KEY_LITERAL, STOCK_KEY = 0x1005E170, 0x1005DB09
SETTINGS_LAYOUT, STOCK_SETTINGS_LAYOUT = 0x101F1EC4, 0x100B5329
# header version 13 adds the clock view's presenter (an app as the watch face, fw/wp2-stub/src/view.rs)
STUB_HEADER_V13 = struct.Struct("<4sIIIIIII5I5IIIIIIIIIIIIIII")
# header version 14 adds emoji_rom: the address of the firmware's own emoji (add_emoji), 0 for none
STUB_HEADER_V14 = struct.Struct("<4sIIIIIII5I5IIIIIIIIIIIIIIII")
FACE_VIEW = 0x10
CLOCK_PRESENTER = 0x1006E3F5  # the stock clock view's presenter (wp2-stub view.rs CLOCK_PRESENTER)
# the thread switch-out hook printks "Thread %p run time %d ms" for a thread of priority <= 14 that ran > 10 ms; it
# runs in PendSV, where printk's mutex asserts and the kernel panics. An app thread busy for > 10 ms (figOS drawing)
# reboots the watch. `bls` that skips the printk for short runs (docs/recon.md, "figOS firmware, stage 3")
HOG_PRINT = 0x1004D722
# the message popup after FUN_100C45A4 stored a phone message: `bl 0x101B9EEE` (msgbox_cache_popup(0x105, 0)) in the
# ANCS parser and in the phone app's message command (docs/recon.md "figOS firmware, phone link and messages")
MESSAGE_POPUPS = (0x10052B22, 0x100D4E98)
MESSAGE_POPUP = 0x101B9EEE
VIEW_RECORD = struct.Struct("<IIIIHHHH")
VIEW_TABLE, VIEW_TABLE_END = 0x100004B8, 0x100013E8
# 0x101461AC and 0x10055458 hold the same values but bound neighbouring tables (docs/recon.md)
VIEW_START_LITERALS = (0x1018BC24, 0x1018DF3C)
VIEW_END_LITERALS = (0x1018BC28, 0x1018DF40)
VIEW_ID = 0xF0
# an app's own page next to the face: the same view proc, the loader starts slot `id - 0xF8` (wp2-core cards.rs)
# (stub 8: 16 slots, 0x100..0x107 past the stock ids, which end at 237; stub 29: 24 slots, 0x108..0x10F)
PAGE_VIEWS = range(0xF8, 0x110)
BOOT_CALL = 0x101884FA
STOCK_HEAP_INIT = 0x10146AA4
BLE_CALL = 0x100D34F0
# procedural face widgets (wfc tag 0x82 + 0x5C): 0x18-byte entries {u32 type, create, destroy, update, tick, opt}
# for types 0..3 and a 0xFFFF entry. The five loops that walk it stop at 0xFF, so any other type runs past the end
# (docs/recon.md, "Watch 3 Pro faces"). Header version 3 points them at the stub's table, which ends with 0xFF
PROC_TYPES = 0x101F3D6C
PROC_TYPES_LITERALS = (0x100DC3BC, 0x100DC828, 0x100DCC40, 0x100DCCD8, 0x100DDE80)
PROC_TYPE = struct.Struct("<6I")
PROC_STOCK = 4  # entries copied from the stock
PROC_TYPES_MAX = 32
PROC_END = 0xFF
# the parser of 0x82 drops a widget without an image here (Rainbow Lollipop's type 4 has none)
PROC_LIST_CALL = 0x100DB378
STOCK_IMAGE_LIST = 0x101B7810
# format 28 (ETC2) of Watch 3 Pro faces: the format mapping in the face's image loader and in the header reader
# 0x101B8E28 (items are drawn with the latter's), and the loader's LZ4 call
IMAGE_CF_CALLS, STOCK_IMAGE_CF = (0x100DB7B6, 0x101B8E5E), 0x101B8FD2
IMAGE_UNPACK_CALL, STOCK_IMAGE_UNPACK = 0x100DB9F0, 0x101822C0
# the data source dispatcher 0x100DAA90 on a source past its table (0x8D): mvn r0, #0xf, then it returns
SOURCE_UNKNOWN, STOCK_SOURCE_UNKNOWN = 0x100DAACC, bytes.fromhex("6ff00f00")
# the launcher's late-resume (message 0x28): `bl` of the return-to-face check, right before AOD exit 0x10067828
# (docs/recon.md, "Screen wake")
WAKE_CALL, STOCK_RESUME = 0x1005E1B0, 0x100C286C
# `bl fs_open` in the stock emoji font open FUN_10182950, the only place emoji28.font is opened for drawing
# (docs/emoji.md)
EMOJI_OPEN_CALL, STOCK_FS_OPEN = 0x101829A8, 0x10107030
# the watch face guard's hooks in the order of both stub headers
WF_BOOT, WF_SAVED, POWER_DOWN, FORCED_REBOOT, WF_PARSE = range(5)
# (bl site, its stock target, hook), docs/recon.md "Watch face boot guard"
GUARD_WP2 = (
    (0x100DE098, 0x101B93B6, WF_BOOT),  # WFManager_Init: the list is final, saved or default
    (0x100B2264, 0x100DD16C, WF_SAVED),  # the face list editor closes
    (0x100DD1F6, 0x100DD16C, WF_SAVED),  # WFManager_Load_ByIdx of a picked index
    (0x100DD42E, 0x100DD16C, WF_SAVED),  # WFManager_SetCurrIdxForUi
    (0x100DE1E8, 0x100DD16C, WF_SAVED),  # the phone's set, list or upload (WFM PendHandle)
    (0x10148C9E, 0x1014A8FC, POWER_DOWN),  # system_power_off
    (0x10148D32, 0x1014A8FC, POWER_DOWN),  # system_power_reboot
    (0x101CE678, 0x100C6234, FORCED_REBOOT),  # ota force reboot
    (0x100DD2A6, 0x100DC3C0, WF_PARSE),  # WFManager_Load_ByIdx parses the active face
)
STOCK_BLE_READ = 0x100CC284
# Watch 3 Pro jx402_08 1.0.1.77 (wp2-core wfguard.rs WP3): the stub goes at the end of app.bin
WP3_STOCK_SHA256_PREFIX = "815a21fc80aa3941"
WP3_STUB_OFFSET = 0x2BD280
# stub, the copied view table and the copied widget registry (firmwares/fmc/wp3-stub/link.ld). The 3 Pro's fw0_sys
# partition is 0x34B000 bytes as on the Watch Pro 2 (cmf.arnv.dev's NOR table: 0x24000..0x36F000, then a reserved
# 0x64000), so 0x8DD80 bytes follow the stock app.bin; check_acth checks the whole image against NOR_APP_SIZE
WP3_STUB_MAX = 0x20000
# the stub and the copies add_stub_wp3 puts after it: the stock view table (0xE60 bytes), the stub's view and its 128
# page views (20 bytes each, stub 71) and the widget registry. They are data the stock reads through its repointed
# literals, so they may run past the stub's link region; the loader and the label follow, and check_acth bounds the
# whole image by the partition
WP3_STUB_AREA = WP3_STUB_MAX + 0x2000
WP3_STUB_HEADER = struct.Struct("<4sI5I")
# header version 2 (firmwares/fmc/wp3-stub): the guard's hooks, the app list's List and Grid update handlers, the view proc
# and the view name of the stub's view WP3_VIEW_ID
WP3_STUB_HEADER_V2 = struct.Struct("<4sI9I")
# version 3 adds the boot hook (StubRam) and the install channel's hook (firmwares/fmc/wp3-stub ble.rs)
WP3_STUB_HEADER_V3 = struct.Struct("<4sI11I")
# version 4 adds the app widget's wgt_reg entry (firmwares/fmc/wp3-stub card.rs): a copy of the stock registry with it
# as WP3_WGT_ID, and the app page views WP3_PAGE_VIEWS with the view proc
WP3_STUB_HEADER_V4 = struct.Struct("<4sI12I")
# versions 5 to 0xF are FMC's own (firmwares/fmc/wp3-stub main.rs): version 4, then FMC's hooks. Version 5 adds the
# goal buzz hooks: type 5's create, destroy and tap handler (firmwares/fmc/wp3-stub goal.rs)
WP3_STUB_HEADER_V5 = struct.Struct("<4sI15I")
# version 6 adds the crown hook (firmwares/fmc/wp3-stub crown.rs)
WP3_STUB_HEADER_V6 = struct.Struct("<4sI16I")
# version 7 adds the notification hooks (stub 67, firmwares/fmc/wp3-stub notice.rs, docs/notifications.md): the ANCS
# Notification Source and Data Source calls, the attribute request call and the message popup's proc word, then the
# message list: the `bl FOCUS` ending its card builder and its detail page, the three `bl DELETE` and `bl CLEAR_ALL`
WP3_STUB_HEADER_V7 = struct.Struct("<4sI25I")
# version 8 adds the face editor's color hook (stub 68, firmwares/fmc/wp3-stub accent.rs)
WP3_STUB_HEADER_V8 = struct.Struct("<4sI26I")
# version 9 (stub 70) adds the card-list hook: the app pages after the stock cards (firmwares/fmc/wp3-stub pager.rs)
WP3_STUB_HEADER_V9 = struct.Struct("<4sI27I")
# version 0x10 is Ember's (firmwares/ember/wp3-stub main.rs): version 4, then its own nine: view 1's proc, the
# composer's post, the gesture table's scroll callback, CardList's read of the cards, the proc of a deleted view, the
# text fonts' open, the picture of a slot's frame, the scroll bar's table (4) and the accent's (4 and the face colors)
WP3_STUB_HEADER_EMBER = struct.Struct("<4sI21I")
# version 0x11 adds the proc of the music view and of the music card
WP3_STUB_HEADER_EMBER_11 = struct.Struct("<4sI22I")
# version 0x12 adds the step to another color in the face editor
WP3_STUB_HEADER_EMBER_12 = struct.Struct("<4sI23I")
WP3_HEADERS = {1: WP3_STUB_HEADER, 2: WP3_STUB_HEADER_V2, 3: WP3_STUB_HEADER_V3, 4: WP3_STUB_HEADER_V4,
               5: WP3_STUB_HEADER_V5, 6: WP3_STUB_HEADER_V6, 7: WP3_STUB_HEADER_V7, 8: WP3_STUB_HEADER_V8,
               9: WP3_STUB_HEADER_V9,
               0x10: WP3_STUB_HEADER_EMBER, 0x11: WP3_STUB_HEADER_EMBER_11, 0x12: WP3_STUB_HEADER_EMBER_12}
WP3_FACE_COLOR = (0x101CF1E0, 0x101CF0EC)  # as FACE_COLOR_CALL
# crown reversal (docs/recon.md, "Crown reversal after a finger scroll"): the indev proc 0x101375B8's vertical crown
# branch stores vect.y and scroll_sum.x with `strd r2, r1, [r4, #0x34]` and leaves scroll_sum.y; the patcher puts a
# `bl` to the stub's crown hook there, which also clears scroll_sum.y
WP3_CROWN_CALL, WP3_STOCK_CROWN = 0x101378A6, bytes.fromhex("c4e90d21")
# wp2-core notice.rs wp3: (site, stock target) of the three `bl`s, then the popup proc's registry word and its value
WP3_NOTICE_CALLS = ((0x1003A83E, 0x100392D8), (0x1003B252, 0x1003AB2C), (0x1003A854, 0x10039398))
WP3_NOTICE_PROC_WORD, WP3_NOTICE_PROC = 0x10001478, 0x10053FB5
WP3_NOTICE_FOCUS = 0x10138C20
WP3_NOTICE_LIST_CALL, WP3_NOTICE_DETAIL_CALL = 0x1005F72C, 0x100603B4
WP3_NOTICE_DELETE, WP3_NOTICE_DELETE_CALLS = 0x101C977C, (0x1005F338, 0x1005FDDA, 0x1005FE64)
WP3_NOTICE_CLEAR, WP3_NOTICE_CLEAR_CALL = 0x101C979E, 0x1005F3AA
WP3_NOTICE_LIST_CLOSE_WORD, WP3_NOTICE_LIST_CLOSE = 0x10218374, 0x1005EF8D
# the face editor's color scroller 0x101CF0EC calls set_color (0x100D5A94) here; the stub's hook makes the accent
# setting follow the face when the user picks a color
WP3_EDITOR_CALL, WP3_STOCK_SET_COLOR = 0x101CF128, 0x100D5A94
# several pages (docs/recon.md, "Several pages"): both builders of the pager's view group call the stock CardList for
# the stored cards' view ids; the stub's hook adds the app pages after them
WP3_CARD_LIST, WP3_CARD_LIST_CALLS = 0x100949DC, (0x10044D20, 0x10044F76)
# goal buzz (docs/recon.md, "Goal buzz"): entry 5 (type 5, Briqbot's clips) of the widget type table 0x1022082C,
# its create and destroy words, and the create's literal of the tap handler (each the only reference to its value)
WP3_GOAL_SITES = ((0x102208A8, 0x100D7F25), (0x102208AC, 0x101D5C4D), (0x100D7FAC, 0x101D5C1F))
# Ember's sites (docs/recon.md "Watch 3 Pro: Ember"), as CTRL_*, POST_CALL, SCROLL_BAR and ACCENT_* on the Watch Pro 2
WP3_CTRL_VIEW, WP3_CTRL_PRESENTER = 1, 0x1005A471
WP3_MUSIC_PRESENTERS = {MUSIC_VIEW: 0x10060A81, 0x10A: 0x10060A9D}  # the screen, the card next to the face
WP3_CARDS_READ = (0x100949EC, 0x100DA35C)
WP3_FONT_OPEN = (0x101968FA, 0x10115F18)
WP3_SLOT_FRAME = (0x100D60B0, 0x101C675C)
WP3_POST_CALLS, WP3_STOCK_POST = (0x101A299A, 0x101A37A8, 0x101A389E), 0x1010689C
WP3_GESTURE_SCROLL = (0x10232E90, 0x101F93F7)
WP3_SCROLL_BAR = ((0x10220098, 0x100D1721), (0x100D1864, 0x101D1EBB), (0x100D1868, 0x101D1FD9), (0x100D17E8, 0x101D1E17))
WP3_ACCENT_OBJ = tuple((at, 0x101E609C) for at in (0x101E64C0, 0x101E64EA, 0x101E6514, 0x101E6548, 0x101E6586,
                                                   0x101E65BA, 0x101E6616, 0x101E664A))
WP3_ACCENT_STYLE = ((0x101EBC90, 0x10148E04),)
WP3_ACCENT_SERIES = tuple((at, 0x10144748) for at in (0x1005D188, 0x10075DD0, 0x1009AF12))
WP3_ACCENT_PICTURE = ((0x1019BE4E, 0x101DC6DC),)
WP3_ACCENT_FACES = (0x100D2C84, 0x10235316)
# as RING_WORDS: views 0x78 and 0x79, card 0x112 (rings, numbers), card 0x108 (numbers, rings)
WP3_RING_WORDS = (((0x1021A1F8, 0xFB471F), (0x1021A420, 0xFB471F), (0x100799A4, 0xFB471F), (0x1021A4DC, 0xFB471F), (0x1021A4BC, 0xFB471F)),
                  ((0x1021A1FC, 0xE3E1E6), (0x1021A424, 0xE3E1E6), (0x100799AC, 0xF2F2F2), (0x1021A4E4, 0xE3E1E6), (0x1021A4C4, 0xE3E1E6)),
                  ((0x1021A200, 0x777777), (0x1021A428, 0x777777), (0x100799B0, 0x777777), (0x1021A4E0, 0x767579), (0x1021A4C0, 0x767579)))
# model.rs wgt_reg, wgt_free_id, wgt_reg_literal, wgt_reg_bound: 24 stock entries, read only by the lookup
# 0x1009498C (`cmp r0, #0x17` there, the table's literal at 0x1009499C), which only the card layout calls
WP3_WGT_REG, WP3_WGT_COUNT = 0x1021BEA0, 24
WP3_WGT_ID = WP3_WGT_COUNT
WP3_WGT_LITERAL, WP3_WGT_BOUND = 0x1009499C, 0x1009498C
# model.rs page_view_base, app_slots (cards.rs WP3)
WP3_PAGE_VIEWS = range(0x151, 0x151 + 128)
# ResFbHeap size in three literal slots (model.rs heap_literals); the stub's StubRam takes its top 4 KiB
WP3_HEAP_LITERALS = (0x1019C654, 0x1019C700, 0x1019C76C)
WP3_HEAP_OLD = 0x636B00
WP3_HEAP_NEW = WP3_HEAP_OLD - STUB_RAM_SIZE
WP3_BOOT_CALL, WP3_STOCK_HEAP_INIT = 0x1019C646, 0x10152F18
# `bl read_payload` in the BLE dispatcher's default branch; the frame is in r4 there
WP3_BLE_CALL, WP3_STOCK_BLE_READ = 0x100C253A, 0x100C0EEC
# (rodata slot, its stock handler): the update handler (+8 after the 0xC18487B4 marker) of the List and of the Grid
# style's view ops, in the header's order (wp2-core model.rs applist_hook_slot / applist_grid_hook_slot)
WP3_APPLIST = ((0x10215A68, 0x10047351), (0x10215948, 0x10046D99))
# 20-byte records {name, proc (word 1), 0, u16 id, u16 0x102, u16 466, u16 466} (model.rs view_*)
WP3_VIEW_TABLE, WP3_VIEW_TABLE_END = 0x1000050C, 0x1000136C
WP3_VIEW_START_LITERALS = (0x101A1304, 0x101A3194)
WP3_VIEW_END_LITERALS = (0x101A1308, 0x101A3198)
WP3_VIEW_RECORD = struct.Struct("<IIIHHHH")
# model.rs menu_view: a free wake-lock id (0x118..0x146 are msgbox and wake ids), the loader's lock later
WP3_VIEW_ID = 0x147
GUARD_WP3 = (
    (0x100D6E20, 0x101D5A02, WF_BOOT),
    (0x100A5D84, 0x100D577C, WF_SAVED),
    (0x100D5804, 0x100D577C, WF_SAVED),
    (0x100D5A5A, 0x100D577C, WF_SAVED),
    (0x100D6F78, 0x100D577C, WF_SAVED),
    (0x10155226, 0x101570C0, POWER_DOWN),
    (0x101552C8, 0x101570C0, POWER_DOWN),
    (0x1015533A, 0x100BA94C, FORCED_REBOOT),
    (0x100D58B2, 0x100D48B4, WF_PARSE),
)
# list style descriptor +0xC: its layout; the same slot of the waterfall style ("Grid View", 0x101EB184)
APPLIST_LAYOUT = 0x101EB160
STOCK_APPLIST_LAYOUT = 0x1005EEE5
APPLIST_GRID_LAYOUT = 0x101EB190
STOCK_APPLIST_GRID_LAYOUT = 0x1005F181
# widget registry of the cards left of the watch face: 99 pointers, NULL at 0x40 (docs/recon.md, "Widget cards");
# the stub's entry: {u8 id, u8 size class, u16 state size, u32 scene, u32 tap action, 5 Thumb callbacks}
WGT_REG = 0x101EFC88
WGT_ID = 0x40
WGT_COUNT = 99  # ids 0x00..0x62; the lookup returns NULL above
WGT_ENTRY = struct.Struct("<BBHII5I")
# the only stock call that switches the motor on (docs/recon.md); 0x100FB168 and 0x100FB2A8 pass pulse 0
MOTOR_CALL = 0x100FB398
STOCK_MOTOR = 0x100FB4B4
# zero gap between the end of the stock image (0x10259E3C) and the ksdfs tail (0x1025A000); stock only reads
# 32 bytes at 0x10259E3B there. Inside app.bin, so a motor-only patch keeps the file size
MOTOR_HOOK = 0x10259F00
MOTOR_HOOK_SIZE = 14
# vibration settings (setvib_view): an LVGL roller, options = "%s\n%s\n%s" of Strong / Standard / Off; the roller
# index is the level (property 0x24), levels index a strength table checked with `cmp #2` (docs/recon.md)
LEVELS = 0x101F4A00
LEVELS_LITERALS = (0x100E17F0, 0x100E1810)
LEVELS_BOUNDS = (0x100E17CE, 0x100E17FA)  # cmp r3, #2
ROLLER_FORMAT = 0x1021D65D
ROLLER_FORMAT_LITERALS = (0x100BBADC, 0x100BBBD0)  # create, language refresh
CROWN_MAX = 0x100BB892  # cmp r1, #1: the crown steps up while index <= 1
WEAK_TABLE = 0x10259E80  # in the zero gap, after the 32 bytes stock reads
WEAK_FORMAT = WEAK_TABLE + 16
# Latin label: the selected row's font48m has full ASCII but only `БИРСавгдзийклнрстуъыь` of Cyrillic ("Слабый" lacks б)
WEAK_LABEL = "Weak"
# Weak is shown between Standard and Off (roller index 2) but stays level 3, so Off keeps level 2 (phone sync):
# index <-> level swaps 2 and 3 where setvib_view crosses between them
STOCK_PREVIEW, STOCK_SET_LEVEL, STOCK_GET_LEVEL = 0x100BB730, 0x100BB6F4, 0x100BB6B8
PREVIEW_CALLS = ((0x100BB8AE, "b.w"), (0x100BB938, "bl"))  # crown, value changed: preview(index)
SET_LEVEL_CALLS = (0x100BBC00,)  # check button: level = index
GET_LEVEL_CALLS = (0x100BB966, 0x100BBA3E)  # create: index = level, roller selected = level
PICK_POP, STOCK_POP = 0x100BBC08, 0x101897FC  # ... and the check button's b.w that closes the view
# cmp r0,#2; beq 1f; cmp r0,#3; bne 2f; movs r0,#2; b 2f; 1: movs r0,#3; 2:
SWAP_2_3 = bytes.fromhex("022803d0032802d1022000e00320")
CHARGE_PROC, STOCK_CHARGE_PROC = 0x10001464, 0x10068CA5  # of box 0x106, in the table of the boxes (0x100013E8)
FACE_COLOR_CALL, STOCK_FACE_COLOR = 0x101B3CB8, 0x101B3BC4  # a swipe or the crown in the face editor's colors
# setlist_view (0x44) row 7 shows the level's name as its subtitle: r3 = view + 0x1AC + level * 8, an array of the 3
# scene texts {char *, u32}; level 3 read past it and showed nothing. The two adds become `bl` to a hook + nop.w
SETLIST_SUBTITLE = 0x100B54B2  # add.w r3, r4, r3, lsl #3
SETLIST_SUBTITLE_ADD = 0x100B54B8  # add.w r3, r3, #0x1ac
STOCK_SUBTITLE = bytes.fromhex("04ebc303"), bytes.fromhex("03f5d673")
NOP_W = bytes.fromhex("aff30080")


def sum32(data: bytes) -> int:
    data = bytes(data) + bytes(-len(data) % 4)
    return sum(struct.unpack(f"<{len(data) // 4}I", data)) & 0xFFFFFFFF


def fix_acth(app: bytearray, size: int | None = None) -> None:
    if len(app) % 4:
        raise ValueError("app length must be a multiple of 4")
    size = len(app) - 0x200 if size is None else size
    struct.pack_into("<I", app, 0x18, size)
    struct.pack_into("<I", app, 0x1C, 0)
    struct.pack_into("<I", app, 0x20, 0)
    struct.pack_into("<I", app, 0x1C, (0xFFFFFFFF - sum32(app[0x200:0x200 + size])) & 0xFFFFFFFF)
    struct.pack_into("<I", app, 0x20, (0xFFFFFFFF - sum32(app[:0x200])) & 0xFFFFFFFF)


def check_acth(app: bytes, max_len: int = NOR_APP_SIZE) -> None:
    # app_image_check() of the Actions SDK bootloader (header at 0, vectors at 0x200)
    size, checksum = struct.unpack_from("<II", app, 0x18)
    hdr_size, flags = struct.unpack_from("<H", app, 0x24)[0], struct.unpack_from("<I", app, 0x2C)[0]
    reset = struct.unpack_from("<I", app, 0x204)[0]
    if (app[:8] != b"ACTHHTCA" or hdr_size != 0x200 or flags or not reset & 1
            or not APP_VBASE <= reset <= APP_VBASE + max_len or not 0 < size <= len(app) - 0x200
            or size % 4 or len(app) > max_len or sum32(app[:0x200]) != 0xFFFFFFFF
            or (sum32(app[0x200:0x200 + size]) + checksum) & 0xFFFFFFFF != 0xFFFFFFFF):
        raise ValueError("ACTH header fails the bootloader image check")


def _thumb_branch(at: int, target: int, second: int) -> bytes:
    off = target - (at + 4)
    if off % 2 or not -(1 << 24) <= off < 1 << 24:
        raise ValueError(f"branch {at:#x} -> {target:#x} is out of range")
    s = (off >> 24) & 1
    i1, i2 = (off >> 23) & 1, (off >> 22) & 1
    j1, j2 = (i1 ^ 1) ^ s, (i2 ^ 1) ^ s
    hw1 = 0xF000 | s << 10 | (off >> 12) & 0x3FF
    hw2 = second | j1 << 13 | j2 << 11 | (off >> 1) & 0x7FF
    return struct.pack("<HH", hw1, hw2)


def thumb_bl(at: int, target: int) -> bytes:
    return _thumb_branch(at, target, 0xD000)


def thumb_b_w(at: int, target: int) -> bytes:
    return _thumb_branch(at, target, 0x9000)


# The resource versions app.bin checks at boot (ver_chk 0x1015A84C; a mismatch opens the "upgrade again" screen) and the
# OTA installer compares a package's resource files with (it writes only those whose version differs): {u8 file id,
# 3 pad, u32 version, bit 31 a flag} x 5 (docs/recon.md "Cinder: deleted stock apps")
RES_VERSIONS = 0x101EAF18
RES_E_ID, RES_E_EMPTY_VERSION = 14, 6
WP3_RES_VERSIONS = 0x10215740  # the Watch 3 Pro's: {char *path, u32 file id, u32 version} x 6


def sdfs(files: dict[str, bytes]) -> bytes:
    """An SDFS image (Actions SDK sdfs.h): a 32-byte header {"sdfs.bin", u32 count, u32 size, u32, u32 entry sum, u32},
    then a 32-byte entry per file {name[12], u32 offset from the image start, u32 size, u32, u32, u32 data sum}, the data
    512-aligned. The stock checks both sums at boot (0x100F5E44: words of the entries; words of each file's data, a
    last partial word left out) and a failed one is the "upgrade again" screen (docs/recon.md, "figOS firmware, one
    image"). Names up to 12 bytes; read as /NAND:E/<name> with sd_fopen."""
    def words(b: bytes) -> int:
        return sum(struct.unpack_from(f"<{len(b) // 4}I", b)) & 0xFFFFFFFF
    at = -(-32 * (len(files) + 1) // 512) * 512
    entries, data = b"", b""
    for name, body in files.items():
        if not 0 < len(name.encode()) <= 12:
            raise ValueError(f"SDFS name {name!r}: 1..12 bytes")
        entries += struct.pack("<12sIIIII", name.encode(), at + len(data), len(body), 0, 0, words(body))
        data += body + bytes(-len(body) % 512)
    head = bytes(at - 32 - len(entries))
    size = at + len(data)
    return struct.pack("<12sIIIII", b"sdfs.bin", len(files), size, 0, words(entries), 0) + entries + head + data


def sdfs_files(image: bytes) -> dict[str, bytes]:
    """The files of an SDFS image (`sdfs`)."""
    if image[:8] != b"sdfs.bin":
        raise ValueError("not an SDFS image")
    files = {}
    for i in range(1, struct.unpack_from("<I", image, 12)[0] + 1):
        name, at, size = struct.unpack_from("<12sII", image, 32 * i)
        files[name.rstrip(b"\0").decode()] = image[at:at + size]
    return files


def res_e_version(content: bytes) -> int:
    """res_e's version for this content: the OTA writes res_e only when its version differs from the running app's table,
    so every new content needs a new one (5 is the stock's, 6 the empty one's); app.bin's table gets the same."""
    return 0x100 + zlib.crc32(content) % 0x7FFF0000


def res_entry(app: bytes, file_id: int) -> int:
    """Where a resource's {file id, u32 version} is in a patched app.bin of either model."""
    wp3 = app[WP3_STUB_OFFSET:WP3_STUB_OFFSET + 4] == b"WP3S"
    for at in range(WP3_RES_VERSIONS + 4, WP3_RES_VERSIONS + 6 * 12, 12) if wp3 else range(RES_VERSIONS, RES_VERSIONS + 5 * 8, 8):
        if app[at - APP_VBASE] == file_id:
            return at
    raise ValueError(f"no resource version for file id {file_id}")


def res_version(app: bytes, file_id: int) -> int:
    return struct.unpack_from("<I", app, res_entry(app, file_id) + 4 - APP_VBASE)[0] & 0x7FFFFFFF


def set_res_e_version(app: bytearray, version: int) -> None:
    at = res_entry(app, RES_E_ID) + 4
    old = struct.unpack_from("<I", app, at - APP_VBASE)[0]
    put(app, at, struct.pack("<I", old), struct.pack("<I", old & 0x80000000 | version))


def thumb_movw_r1(value: int) -> bytes:
    return struct.pack("<HH", 0xF240 | value >> 1 & 0x400 | value >> 12, value << 4 & 0x7000 | 0x100 | value & 0xFF)


def put_rings(app: bytearray, words) -> None:
    for sites, color in zip(words, RINGS):
        for at, stock in sites:
            put(app, at, struct.pack("<I", stock), struct.pack("<I", color))


def put(app: bytearray, addr: int, old: bytes, new: bytes) -> None:
    off = addr - APP_VBASE
    if bytes(app[off:off + len(old)]) != old:
        raise ValueError(f"unexpected bytes at {addr:#x}")
    app[off:off + len(new)] = new


def motor_q10(permille: int) -> int:
    if not 0 < permille < 1000:
        raise ValueError(f"motor strength {permille} is not in 1..999 permille")
    return (permille * 1024 + 500) // 1000


def motor_hook(permille: int) -> bytes:
    """Replaces `bl STOCK_MOTOR` (r3 = pulse = stock strength, 0 = off): r3 = r3 * q10 >> 10, then stock."""
    k = motor_q10(permille)
    movw_r12 = struct.pack("<HH", 0xF240 | (k >> 11 & 1) << 10 | k >> 12, (k >> 8 & 7) << 12 | 12 << 8 | k & 0xFF)
    mul_r3_r3_r12 = bytes.fromhex("03fb0cf3")
    lsrs_r3_10 = bytes.fromhex("9b0a")
    code = movw_r12 + mul_r3_r3_r12 + lsrs_r3_10
    return code + thumb_b_w(MOTOR_HOOK + len(code), STOCK_MOTOR)


def weak_row(out: bytearray, permille: int) -> int:
    """A fourth vibration level, shown before Off, at `permille` of full strength. Returns the end of the added data."""
    if not 0 < permille < 1000:
        raise ValueError("weak row strength is 1..999 permille")
    fmt = b"%s\n%s\n" + WEAK_LABEL.encode() + b"\n%s\0"
    put(out, WEAK_TABLE, bytes(16 + len(fmt)), struct.pack("<4I", 255, 250, 0, 255 * permille // 1000) + fmt)
    for lit in LEVELS_LITERALS:
        put(out, lit, struct.pack("<I", LEVELS), struct.pack("<I", WEAK_TABLE))
    for at in LEVELS_BOUNDS:
        put(out, at, bytes.fromhex("022b"), bytes.fromhex("032b"))
    for lit in ROLLER_FORMAT_LITERALS:
        put(out, lit, struct.pack("<I", ROLLER_FORMAT), struct.pack("<I", WEAK_FORMAT))
    put(out, CROWN_MAX, bytes.fromhex("0129"), bytes.fromhex("0229"))
    at = (WEAK_FORMAT + len(fmt) + 3) & ~3
    preview, at = at, _swap_hook(out, at, STOCK_PREVIEW)
    set_level, at = at, _swap_hook(out, at, STOCK_SET_LEVEL)
    get_level = at
    code = b"\x08\xb5" + thumb_bl(at + 2, STOCK_GET_LEVEL) + SWAP_2_3 + b"\x08\xbd"  # push {r3,lr} .. pop {r3,pc}
    put(out, at, bytes(len(code)), code)
    for call, kind in PREVIEW_CALLS:
        enc = thumb_bl if kind == "bl" else thumb_b_w
        put(out, call, enc(call, STOCK_PREVIEW), enc(call, preview))
    for call in SET_LEVEL_CALLS:
        put(out, call, thumb_bl(call, STOCK_SET_LEVEL), thumb_bl(call, set_level))
    for call in GET_LEVEL_CALLS:
        put(out, call, thumb_bl(call, STOCK_GET_LEVEL), thumb_bl(call, get_level))
    at = (at + len(code) + 3) & ~3
    end = _subtitle_hook(out, at)
    if end > MOTOR_HOOK:
        raise ValueError("weak row code runs into the motor hook")
    return end


def haptic_custom(out: bytearray, rows: int, get: int, preview: int, pick: int) -> None:
    """"Custom" between "Weak" and Off, the stub's (vibration.rs), which then does what the hooks of weak_row did; without
    "Weak" the roller stays the stock's."""
    if out[ROLLER_FORMAT_LITERALS[0] - APP_VBASE:][:4] != struct.pack("<I", WEAK_FORMAT):
        return
    for lit in ROLLER_FORMAT_LITERALS:
        put(out, lit, struct.pack("<I", WEAK_FORMAT), struct.pack("<I", rows))
    put(out, CROWN_MAX, bytes.fromhex("0229"), bytes.fromhex("0329"))
    calls = [(at, kind, preview) for at, kind in PREVIEW_CALLS] + [(at, "bl", get) for at in GET_LEVEL_CALLS]
    for call, kind, hook in calls:
        put(out, call, b"", (thumb_bl if kind == "bl" else thumb_b_w)(call, hook))
    # the check button: r0 = the roller's row up to the jump that pops the view
    for call in SET_LEVEL_CALLS:
        put(out, call, b"", NOP_W)
    put(out, PICK_POP, thumb_b_w(PICK_POP, STOCK_POP), thumb_b_w(PICK_POP, pick))


def _subtitle_hook(out: bytearray, at: int) -> int:
    """cmp r3,#3; <stock adds>; it eq; adreq r3, text; bx lr; text = {"Weak", 0}. Returns the end."""
    code = b"\x03\x2b" + b"".join(STOCK_SUBTITLE) + b"\x08\xbf\x00\xa3\x70\x47"  # adr: Align(PC, 4) = at + 16
    text = at + len(code)
    data = code + struct.pack("<II", text + 8, 0) + WEAK_LABEL.encode() + b"\0"
    put(out, at, bytes(len(data)), data)
    put(out, SETLIST_SUBTITLE, STOCK_SUBTITLE[0], thumb_bl(SETLIST_SUBTITLE, at))
    put(out, SETLIST_SUBTITLE_ADD, STOCK_SUBTITLE[1], NOP_W)
    return at + len(data)


def _swap_hook(out: bytearray, at: int, target: int) -> int:
    """SWAP_2_3 on r0, then tail-call target. Returns the next 4-aligned address."""
    code = SWAP_2_3 + thumb_b_w(at + len(SWAP_2_3), target)
    put(out, at, bytes(len(code)), code)
    return (at + len(code) + 3) & ~3


# /NAND2: (stub nand2.rs, docs/recon.md "res_e as a second FAT volume"): FatFs volume 3 ("USB", no disk on the WP2) in
# both of its name tables, VolumeStr and the diskio names, gets the name "NAND2"; the mount point string follows it
NAND2_TABLES = (0x101FB1CC, 0x101FB1E4)
NAND2_STOCK = 0x1023C948  # "USB"
NAND2_NAMES = b"NAND2\0\0\0/NAND2:\0"
# The stock's one write-back cache under FatFs (4 sectors, docs/recon.md "Disk cache") writes a dirty page it gives up to
# the disk of the request that takes its place: with two disks, /NAND2:'s data over /NAND:'s. Take the page's own disk.
NAND2_CACHE = (0x1012504A, bytes.fromhex("18ee100a"), bytes.fromhex("d7f83000"))  # vmov r0, s16 -> ldr.w r0, [r7, #0x30]
NAND2_RESERVE = 16 << 20  # the FAT starts this far into res_e (nand2.rs RESERVE): res_e's SDFS must end before it


def patch(app: bytes, stub: bytes | None = None, *, motor: int | None = None, reserve: bool = True,
          weak: int | None = None, label: str | None = None, drop_views: tuple[str, ...] = (),
          keep_widgets: tuple[int, ...] | None = None, empty_res_e: bool = False, quiet_hog: bool = False,
          no_message_popup: bool = False, blob: tuple[int, bytes] | None = None, res_e_version: int | None = None, emoji: bytes | None = None, nand2: bool = False,
          loader: bytes | None = None, _verify: bool = True) -> bytes:
    """motor: stock vibrations at this many permille of their strength; reserve: the loader's heap reservation;
    weak: a fourth vibration level at this many permille; label: the firmware's name, "<version>-<label>" on the About page (add_label);
    drop_views: stock views (by name) whose entry in the stub's copy of the view table gets the stub's gone_view proc,
    which closes the view again at once (Cinder);
    keep_widgets: the only stock widgets (wgt_reg ids) cards may show, the other registry slots are cleared (the app
    widget WGT_ID stays); empty_res_e: app.bin expects res_e at RES_E_EMPTY_VERSION, the version `ota-image
    --empty-res-e` gives the empty res_e (Cinder); quiet_hog: no "run time" printk from the thread switch hook
    (HOG_PRINT); no_message_popup: the stock keeps phone messages in its list but opens no popup for them (figOS shows
    them itself); blob: (address, bytes) put on NOR at that address after everything else, read in place (figOS's
    fonts); res_e_version: app.bin expects res_e at this version (res_e_version(), figOS's own res_e);
    emoji: a font (wp2apps.emoji.build) the stub serves in place of the stock one (add_emoji); nand2:
    FatFs volume 3 is "NAND2", which the stub mounts as /NAND2: in res_e (NAND2_TABLES);
    loader: the App Loader's package, which the stub installs at boot (add_loader)."""
    if _verify and not hashlib.sha256(app).hexdigest().startswith(STOCK_SHA256_PREFIX):
        raise ValueError("not the stock JX402 1.0.0.73 app.bin (sha256 mismatch)")
    if stub is not None and not reserve:
        raise ValueError("the stub needs the heap reservation")
    out = bytearray(app)
    size = struct.unpack_from("<I", out, 0x18)[0]
    if reserve:
        for off in HEAP_LITERALS:
            put(out, APP_VBASE + off, struct.pack("<I", HEAP_OLD), struct.pack("<I", HEAP_NEW))
    if motor is not None:
        put(out, MOTOR_HOOK, bytes(MOTOR_HOOK_SIZE), motor_hook(motor))
        put(out, MOTOR_CALL, thumb_bl(MOTOR_CALL, STOCK_MOTOR), thumb_bl(MOTOR_CALL, MOTOR_HOOK))
        size = max(size, MOTOR_HOOK + MOTOR_HOOK_SIZE + 2 - APP_VBASE - 0x200)
    if weak is not None:
        end = weak_row(out, weak)
        size = max(size, (end - APP_VBASE - 0x200 + 3) & ~3)
    if drop_views and stub is None:
        raise ValueError("drop_views needs the stub (its copy of the view table and gone_view)")
    if quiet_hog:
        put(out, HOG_PRINT, b"\x0d\xd9", b"\x0d\xe0")  # bls -> b, past the printk
    if no_message_popup:
        for at in MESSAGE_POPUPS:
            put(out, at, thumb_bl(at, MESSAGE_POPUP), NOP_W)
    if stub is not None:
        add_stub(out, stub, drop_views)
    if keep_widgets is not None:
        drop_widgets(out, keep_widgets)
    if empty_res_e or res_e_version:
        set_res_e_version(out, res_e_version or RES_E_EMPTY_VERSION)
    out += bytes(-len(out) % 4)
    if nand2:
        if stub is None:
            raise ValueError("nand2 needs the stub (it mounts the volume)")
        names = APP_VBASE + len(out)
        out += NAND2_NAMES
        put(out, *NAND2_CACHE)
        for at in NAND2_TABLES:
            put(out, at, struct.pack("<I", NAND2_STOCK), struct.pack("<I", names))
    if label:
        add_label(out, app, label)
    if emoji is not None:
        if stub is None:
            raise ValueError("built-in emoji need the stub")
        add_emoji(out, emoji)
    if blob:
        at, data = blob
        if at < APP_VBASE + len(out) or at % 4 or at + len(data) > APP_VBASE + NOR_APP_SIZE:
            raise ValueError(f"blob at {at:#x}..{at + len(data):#x} does not fit between the app's end "
                             f"{APP_VBASE + len(out):#x} and the partition's {APP_VBASE + NOR_APP_SIZE:#x}")
        out += bytes(at - APP_VBASE - len(out)) + data + bytes(-len(data) % 4)
    if loader is not None:
        if stub is None:
            raise ValueError("a built-in App Loader needs the stub")
        add_loader(out, loader, "wp2")
    # stock size stops before the appended ksdfs tail; appended code must be covered
    fix_acth(out, None if stub is not None or label else size)
    check_acth(out)
    return bytes(out)


def drop_widgets(out: bytearray, keep: tuple[int, ...]) -> None:
    """Clears every stock wgt_reg slot not in `keep`: a card skips a widget whose slot is empty ("wgt_reg not
    found", docs/recon.md "Cinder: deleted stock apps")."""
    if unknown := set(keep) - set(range(WGT_COUNT)):
        raise ValueError(f"no stock widget(s) {sorted(unknown)}")
    for wid in set(range(WGT_COUNT)) - set(keep) - {WGT_ID}:
        at = WGT_REG + 4 * wid
        put(out, at, out[at - APP_VBASE:at - APP_VBASE + 4], bytes(4))


def view_entries(app: bytes) -> list[tuple[str, bytes]]:
    """The stock view table as (name, 0x18-byte entry) pairs."""
    entries = []
    for at in range(VIEW_TABLE - APP_VBASE, VIEW_TABLE_END - APP_VBASE, 0x18):
        name = struct.unpack_from("<I", app, at)[0] - APP_VBASE
        entries.append((app[name:app.index(b"\0", name)].decode(), bytes(app[at:at + 0x18])))
    return entries


def add_stub(out: bytearray, stub: bytes, drop_views: tuple[str, ...] = ()) -> None:
    version = struct.unpack_from("<I", stub, 4)[0]
    header = {2: STUB_HEADER_V2, 3: STUB_HEADER_V3, 4: STUB_HEADER_V4, 5: STUB_HEADER_V5,
              6: STUB_HEADER_V6, 7: STUB_HEADER_V7, 8: STUB_HEADER_V8, 9: STUB_HEADER_V9,
              10: STUB_HEADER_V10, 11: STUB_HEADER_V11, 12: STUB_HEADER_V12,
              13: STUB_HEADER_V13, 14: STUB_HEADER_V14,
              15: STUB_HEADER_V15, 16: STUB_HEADER_V16, 17: STUB_HEADER_V17, 18: STUB_HEADER_V18,
              19: STUB_HEADER_V19, 20: STUB_HEADER_V20, 21: STUB_HEADER_V21, 22: STUB_HEADER_V22,
              23: STUB_HEADER_V23, 24: STUB_HEADER_V24, 25: STUB_HEADER_V25, 26: STUB_HEADER_V26, 27: STUB_HEADER_V26,
              28: STUB_HEADER_V28, 29: STUB_HEADER_V29}.get(version, STUB_HEADER)
    magic, version, boot, ble, view_proc, view_name, applist, widget, *rest = header.unpack_from(stub)
    guard = rest[:5]
    types, proc_list, image_cf, image_unpack, source, wake, grid, emoji, cards_read, gone, gesture, push, face, \
        refuse, refused, aod, key, settings, face_presenter, emoji_rom, \
        *ble_disconn, post, msg_copy_title, msg_copy_body, ancs_copy_title, ancs_req_attrs, ancs_ds_notify, \
        popup, buzz, shade, font_open, accent, scroll_bar, slot_frame, pop, de, \
        boxes, heap, bas_attrs, bat_report, music, music_widget, activity, ring_widget, motor, \
        haptic_rows, haptic_get, haptic_preview, haptic_pick, charge, face_color, heart, ppg = (*rest[5:], *(0,) * 55)[:55]
    if emoji_rom:
        raise ValueError("bad stub header: emoji_rom is set by add_emoji")
    base = APP_VBASE + STUB_OFFSET
    hooks = (ble, applist, proc_list, image_cf, image_unpack, source, wake, grid, emoji, cards_read, gone, push, face,
             refuse, aod, key, settings, face_presenter, *ble_disconn, post,
             msg_copy_title, msg_copy_body, ancs_copy_title, ancs_req_attrs, ancs_ds_notify, popup, buzz, shade, font_open,
             slot_frame, pop, de, boxes, heap, bat_report, music, activity, ring_widget, motor,
             haptic_get, haptic_preview, haptic_pick, charge, face_color, heart, ppg)
    code = (boot, view_proc) + tuple(p for p in hooks if p)
    code += tuple(guard)
    if (magic != b"WP2S" or version not in range(1, 30) or not all(p & 1 for p in code)
            or not all(base <= p & ~1 < base + len(stub) for p in (*code, view_name))):
        raise ValueError("bad stub header")
    if accent:
        if accent % 4 or not base <= accent <= base + len(stub) - 20:
            raise ValueError("bad stub accent table")
        *accent, faces = struct.unpack_from("<5I", stub, accent - base)
        if (not all(p & 1 and base <= p & ~1 < base + len(stub) for p in accent)
                or faces % 2 or not base <= faces <= base + len(stub) - 20):
            raise ValueError("bad stub accent table")
    if scroll_bar:
        if scroll_bar % 4 or not base <= scroll_bar <= base + len(stub) - 16:
            raise ValueError("bad stub scroll bar table")
        scroll_bar = struct.unpack_from("<4I", stub, scroll_bar - base)
        if not all(p & 1 and base <= p & ~1 < base + len(stub) for p in scroll_bar):
            raise ValueError("bad stub scroll bar table")
    if gesture:
        words = 4 if version >= 27 else 3
        if gesture % 4 or not base <= gesture <= base + len(stub) - 4 * words:
            raise ValueError("bad stub gesture table")
        gestures = struct.unpack_from(f"<{words}I", stub, gesture - base)
        if not all(p & 1 and base <= p & ~1 < base + len(stub) for p in gestures):
            raise ValueError("bad stub gesture table")
    if widget:
        if widget % 4 or not base <= widget <= base + len(stub) - WGT_ENTRY.size:
            raise ValueError("bad stub widget entry")
        entry = WGT_ENTRY.unpack_from(stub, widget - base)
        wid, callbacks = entry[0], entry[5:]
        if wid != WGT_ID or not all(p & 1 and base <= p & ~1 < base + len(stub) for p in callbacks):
            raise ValueError("bad stub widget entry")
    if music_widget:
        if music_widget % 4 or not base <= music_widget <= base + len(stub) - WGT_ENTRY.size:
            raise ValueError("bad stub music widget entry")
        entry = WGT_ENTRY.unpack_from(stub, music_widget - base)
        if entry[0] != MUSIC_WGT or not all(p & 1 and base <= p & ~1 < base + len(stub) for p in entry[5:]):
            raise ValueError("bad stub music widget entry")
    if types:
        _check_proc_types(out, stub, types)
    if len(out) != STUB_OFFSET:
        raise ValueError(f"app.bin is {len(out):#x} bytes; the stub goes at {STUB_OFFSET:#x}")
    out += stub
    out += bytes(-len(out) % 8)
    table = APP_VBASE + len(out)
    entries = view_entries(out)
    if unknown := set(drop_views) - {name for name, _ in entries}:
        raise ValueError(f"no stock view(s) {sorted(unknown)}")
    if drop_views and not gone:
        raise ValueError("drop_views needs a stub with gone_view (header version 7)")
    # a dropped view keeps its id and name; its proc is the stub's gone_view (no style desc), which closes it again
    out += b"".join(entry[:4] + struct.pack("<III", gone, 0, 0) + entry[16:] if name in drop_views else entry
                    for name, entry in entries)
    refused_ids = set()
    if refused:
        if not base <= refused <= base + len(stub) - 16:
            raise ValueError("bad stub refused list")
        refused_ids = {v for v in struct.unpack_from("<8H", stub, refused - base) if v}
    # figOS: the face's view takes the stub's face proc (no style desc), the refused views its refusing proc
    for at in range(table - APP_VBASE, len(out), VIEW_RECORD.size):
        rec = VIEW_RECORD.unpack_from(out, at)
        if face and rec[4] == FACE_VIEW:
            VIEW_RECORD.pack_into(out, at, view_name, face, 0, 0, *rec[4:])
        elif face_presenter and rec[4] == FACE_VIEW:
            # the stock clock record keeps its name and proc 0; its presenter is the stub's, which calls the stock one
            if rec[2] != CLOCK_PRESENTER:
                raise ValueError(f"clock view presenter {rec[2]:#x}, expected {CLOCK_PRESENTER:#x}")
            VIEW_RECORD.pack_into(out, at, rec[0], rec[1], face_presenter, *rec[3:])
        elif shade and rec[4] == CTRL_VIEW:
            if rec[2] != CTRL_PRESENTER:
                raise ValueError(f"control centre presenter {rec[2]:#x}, expected {CTRL_PRESENTER:#x}")
            VIEW_RECORD.pack_into(out, at, rec[0], shade, 0, *rec[3:])
        elif music and rec[4] == MUSIC_VIEW:
            if rec[2] != MUSIC_PRESENTER:
                raise ValueError(f"music view presenter {rec[2]:#x}, expected {MUSIC_PRESENTER:#x}")
            VIEW_RECORD.pack_into(out, at, rec[0], music, 0, *rec[3:])
        elif activity and rec[4] == ACTIVITY_VIEW:
            if rec[2] != ACTIVITY_PRESENTER:
                raise ValueError(f"activity view presenter {rec[2]:#x}, expected {ACTIVITY_PRESENTER:#x}")
            VIEW_RECORD.pack_into(out, at, rec[0], activity, 0, *rec[3:])
        elif boxes and rec[4] == BOX_VIEW:
            if rec[2] != BOX_PRESENTER:
                raise ValueError(f"box view presenter {rec[2]:#x}, expected {BOX_PRESENTER:#x}")
            VIEW_RECORD.pack_into(out, at, rec[0], rec[1], boxes, *rec[3:])
        elif rec[4] in refused_ids:
            VIEW_RECORD.pack_into(out, at, rec[0], refuse, 0, 0, *rec[4:])
    for view_id in (VIEW_ID, *PAGE_VIEWS):
        out += VIEW_RECORD.pack(view_name, view_proc, 0, 0, view_id, 0x102, 466, 466)
    if len(out) - STUB_OFFSET > STUB_MAX:
        raise ValueError(f"stub and view table take {len(out) - STUB_OFFSET:#x} bytes; the limit is {STUB_MAX:#x}")
    for lit in VIEW_START_LITERALS:
        put(out, lit, struct.pack("<I", VIEW_TABLE), struct.pack("<I", table))
    for lit in VIEW_END_LITERALS:
        put(out, lit, struct.pack("<I", VIEW_TABLE_END), struct.pack("<I", APP_VBASE + len(out)))
    put(out, BOOT_CALL, thumb_bl(BOOT_CALL, STOCK_HEAP_INIT), thumb_bl(BOOT_CALL, boot & ~1))
    if ble:
        put(out, BLE_CALL, thumb_bl(BLE_CALL, STOCK_BLE_READ), thumb_bl(BLE_CALL, ble & ~1))
    if applist:
        put(out, APPLIST_LAYOUT, struct.pack("<I", STOCK_APPLIST_LAYOUT), struct.pack("<I", applist))
    if grid:
        put(out, APPLIST_GRID_LAYOUT, struct.pack("<I", STOCK_APPLIST_GRID_LAYOUT), struct.pack("<I", grid))
    if cards_read:
        put(out, CARDS_READ_CALL, thumb_bl(CARDS_READ_CALL, STOCK_PROP_READ), thumb_bl(CARDS_READ_CALL, cards_read & ~1))
    if widget:
        put(out, WGT_REG + 4 * WGT_ID, bytes(4), struct.pack("<I", widget))
    if music_widget:
        put(out, WGT_REG + 4 * MUSIC_WGT, struct.pack("<I", STOCK_MUSIC_WGT), struct.pack("<I", music_widget))
    if ring_widget:
        for entry, create in RING_WGTS.items():
            put(out, entry + 0x10, struct.pack("<I", create), struct.pack("<I", ring_widget))
    if motor:
        # with `motor=` the scaling hook sits at the call and goes on to ours in place of the stock's
        if out[MOTOR_CALL - APP_VBASE:][:4] == thumb_bl(MOTOR_CALL, STOCK_MOTOR):
            put(out, MOTOR_CALL, thumb_bl(MOTOR_CALL, STOCK_MOTOR), thumb_bl(MOTOR_CALL, motor & ~1))
        else:
            tail = MOTOR_HOOK + MOTOR_HOOK_SIZE - 4
            put(out, tail, thumb_b_w(tail, STOCK_MOTOR), thumb_b_w(tail, motor & ~1))
    if haptic_rows:
        haptic_custom(out, haptic_rows, haptic_get & ~1, haptic_preview & ~1, haptic_pick & ~1)
    if charge:
        put(out, CHARGE_PROC, struct.pack("<I", STOCK_CHARGE_PROC), struct.pack("<I", charge))
    if face_color:
        put(out, FACE_COLOR_CALL, thumb_bl(FACE_COLOR_CALL, STOCK_FACE_COLOR), thumb_bl(FACE_COLOR_CALL, face_color & ~1))
    if heart:
        put(out, HEART_CALL, thumb_bl(HEART_CALL, STOCK_HEART), thumb_bl(HEART_CALL, heart & ~1))
    if ppg:
        for at in PPG_CALLS:
            put(out, at, thumb_bl(at, STOCK_PPG), thumb_bl(at, ppg & ~1))
    if proc_list:
        put(out, PROC_LIST_CALL, thumb_bl(PROC_LIST_CALL, STOCK_IMAGE_LIST), thumb_bl(PROC_LIST_CALL, proc_list & ~1))
    for call, target, hook in (*((at, STOCK_IMAGE_CF, image_cf) for at in IMAGE_CF_CALLS),
                               (IMAGE_UNPACK_CALL, STOCK_IMAGE_UNPACK, image_unpack)):
        if hook:
            put(out, call, thumb_bl(call, target), thumb_bl(call, hook & ~1))
    if source:
        put(out, SOURCE_UNKNOWN, STOCK_SOURCE_UNKNOWN, thumb_b_w(SOURCE_UNKNOWN, source & ~1))
    if wake:
        put(out, WAKE_CALL, thumb_bl(WAKE_CALL, STOCK_RESUME), thumb_bl(WAKE_CALL, wake & ~1))
    if gesture:
        put(out, GESTURE_LITERAL, struct.pack("<I", STOCK_GESTURE), struct.pack("<I", gesture))
        if version >= 27:
            put(out, GESTURE_PATH[0], struct.pack("<I", GESTURE_PATH[1]), struct.pack("<I", gestures[3]))
    if push:
        put(out, PUSH_JUMP_CALL, thumb_bl(PUSH_JUMP_CALL, STOCK_JUMP), thumb_bl(PUSH_JUMP_CALL, push & ~1))
    if pop:
        for at in POP_JUMP_CALLS:
            put(out, at, thumb_bl(at, STOCK_JUMP), thumb_bl(at, pop & ~1))
    if heap:
        for at in HEAP_CALLS:
            put(out, at, thumb_bl(at, STOCK_HEAP_ALLOC), thumb_bl(at, heap & ~1))
    if de:
        put(out, DE_COMPOSE[0], struct.pack("<I", DE_COMPOSE[1]), struct.pack("<I", de))
    if post:
        put(out, POST_CALL, thumb_bl(POST_CALL, STOCK_POST), thumb_bl(POST_CALL, post & ~1))
    if aod:
        put(out, AOD_CALL, thumb_bl(AOD_CALL, STOCK_AOD_ENTER), thumb_bl(AOD_CALL, aod & ~1))
    if key:
        put(out, KEY_LITERAL, struct.pack("<I", STOCK_KEY), struct.pack("<I", key))
    if settings:
        put(out, SETTINGS_LAYOUT, struct.pack("<I", STOCK_SETTINGS_LAYOUT), struct.pack("<I", settings))
    for (at, stock), hook in zip(BLE_DISCONN_SITES + NOTE_SITES, (*ble_disconn, popup, buzz)):
        if hook:
            put(out, at, thumb_bl(at, stock), thumb_bl(at, hook & ~1))
    if font_open:
        put(out, FONT_OPEN_CALL, thumb_bl(FONT_OPEN_CALL, STOCK_FS_OPEN), thumb_bl(FONT_OPEN_CALL, font_open & ~1))
        put(out, *GPS_LABEL_WIDTH)
    if accent:
        for sites, jump, hook in zip((ACCENT_OBJ, ACCENT_STYLE, ACCENT_SERIES, ACCENT_PICTURE),
                                     (thumb_b_w, thumb_b_w, thumb_bl, thumb_bl), accent):
            for at, stock in sites:
                put(out, at, jump(at, stock), jump(at, hook & ~1))
        put(out, ACCENT_FACES[0], struct.pack("<I", ACCENT_FACES[1]), struct.pack("<I", faces))
        put_rings(out, RING_WORDS)
        for (at, stock), rgb in zip(RING_MOVW, RINGS):
            put(out, at, thumb_movw_r1(stock), thumb_movw_r1(rgb >> 8 & 0xF800 | rgb >> 5 & 0x7E0 | rgb >> 3 & 0x1F))
    if scroll_bar:
        for (at, stock), hook in zip(SCROLL_BAR, scroll_bar):
            put(out, at, struct.pack("<I", stock), struct.pack("<I", hook))
    if slot_frame:
        at, stock = SLOT_FRAME
        put(out, at, thumb_bl(at, stock), thumb_bl(at, slot_frame & ~1))
    if bas_attrs:
        if bas_attrs % 4 or not base <= bas_attrs <= base + len(stub) - 7 * 20:
            raise ValueError("bad stub bas_attrs table")
        put(out, BAS_SVC_ENTRY, struct.pack("<II", STOCK_BAS_ATTRS, STOCK_BAS_COUNT), struct.pack("<II", bas_attrs, 7))
    if bat_report:
        put(out, BAT_CHECK_CALL, thumb_bl(BAT_CHECK_CALL, STOCK_BAT_GET), thumb_bl(BAT_CHECK_CALL, bat_report & ~1))
    if msg_copy_title:
        put(out, *MSG_BODY_OFF_FIX)
        put(out, MSG_TITLE_COPY_CALL, thumb_bl(MSG_TITLE_COPY_CALL, STOCK_MEMCPY),
            thumb_bl(MSG_TITLE_COPY_CALL, msg_copy_title & ~1))
        put(out, *MSG_BLE_TITLE_LIMIT)
        put(out, *MSG_DETAIL_TITLE_WRAP)
    if msg_copy_body:
        put(out, MSG_BODY_COPY_CALL, thumb_bl(MSG_BODY_COPY_CALL, STOCK_MEMCPY),
            thumb_bl(MSG_BODY_COPY_CALL, msg_copy_body & ~1))
    if ancs_copy_title:
        put(out, ANCS_TITLE_COPY_CALL, thumb_bl(ANCS_TITLE_COPY_CALL, STOCK_MEMCPY),
            thumb_bl(ANCS_TITLE_COPY_CALL, ancs_copy_title & ~1))
    if ancs_req_attrs:
        put(out, ANCS_REQ_ATTRS_CALL, thumb_bl(ANCS_REQ_ATTRS_CALL, STOCK_ANCS_WRITE_CP),
            thumb_bl(ANCS_REQ_ATTRS_CALL, ancs_req_attrs & ~1))
    if ancs_ds_notify:
        put(out, ANCS_DS_NOTIFY_CALL, thumb_bl(ANCS_DS_NOTIFY_CALL, STOCK_ANCS_DS_NOTIFY),
            thumb_bl(ANCS_DS_NOTIFY_CALL, ancs_ds_notify & ~1))
    if emoji:
        put(out, EMOJI_OPEN_CALL, thumb_bl(EMOJI_OPEN_CALL, STOCK_FS_OPEN), thumb_bl(EMOJI_OPEN_CALL, emoji & ~1))
    if types:
        for lit in PROC_TYPES_LITERALS:
            put(out, lit, struct.pack("<I", PROC_TYPES), struct.pack("<I", types))
    if guard:
        put_guard(out, GUARD_WP2, guard)


def put_guard(out: bytearray, sites: tuple, hooks: list[int]) -> None:
    for at, stock, hook in sites:
        put(out, at, thumb_bl(at, stock), thumb_bl(at, hooks[hook] & ~1))


def _check_proc_types(app: bytearray, stub: bytes, table: int) -> None:
    """The stock's entries unchanged, then entries of the stub's own handlers, the last one for PROC_END: a face with
    that type matches it, so it needs handlers too."""
    base, size = APP_VBASE + STUB_OFFSET, PROC_TYPE.size
    count = min(PROC_TYPES_MAX, (base + len(stub) - table) // size) if base <= table and not table % 4 else 0
    entries = [PROC_TYPE.unpack_from(stub, table - base + i * size) for i in range(count)]
    kinds = [entry[0] & 0xFFFF for entry in entries]
    if count <= PROC_STOCK or PROC_END not in kinds[PROC_STOCK:]:
        raise ValueError("bad stub type table: no end")
    stock = PROC_TYPES - APP_VBASE
    if stub[table - base:table - base + PROC_STOCK * size] != app[stock:stock + PROC_STOCK * size]:
        raise ValueError("bad stub type table: the stock types differ")
    own = entries[PROC_STOCK:kinds.index(PROC_END, PROC_STOCK) + 1]
    for _, *handlers, opt in own:
        if not all(p & 1 and base <= p & ~1 < base + len(stub) for p in handlers + [opt] * bool(opt)):
            raise ValueError("bad stub type table: handler outside the stub")


def patch_wp3(app: bytes, stub: bytes, *, label: str | None = None, drop_views: tuple[str, ...] = (),
              keep_widgets: tuple[int, ...] | None = None, res_e_version: int | None = None,
              loader: bytes | None = None) -> bytes:
    """Watch 3 Pro: appends firmwares/fmc/wp3-stub and points the GUARD_WP3 calls at it; a version 2 stub also gets the
    WP3_APPLIST slots and a view-table record for WP3_VIEW_ID (add_stub_wp3). label: add_label after the stub.
    drop_views, keep_widgets, res_e_version: as in `patch`, with Ember's stub; loader: as in `patch`."""
    if not hashlib.sha256(app).hexdigest().startswith(WP3_STOCK_SHA256_PREFIX):
        raise ValueError("not the stock jx402_08 1.0.1.77 app.bin (sha256 mismatch)")
    out = bytearray(app)
    add_stub_wp3(out, stub, drop_views, keep_widgets)
    if res_e_version:
        set_res_e_version(out, res_e_version)
    if label:
        add_label(out, app, label)
    if loader is not None:
        add_loader(out, loader, "wp3")
    fix_acth(out)
    check_acth(out)
    return bytes(out)


def add_stub_wp3(out: bytearray, stub: bytes, drop_views: tuple[str, ...] = (),
                 keep_widgets: tuple[int, ...] | None = None) -> None:
    """Version 1: the guard only. Version 2: also the app-list update slots and the stub's view, whose record goes
    into a copy of the view table after the stub (the stock literals are repointed at the copy, as on WP2).
    Version 3: also the boot hook with the ResFbHeap shrunk by StubRam, and the BLE default-branch hook.
    Versions 5 to 0xF are FMC's: version 4 and FMC's hooks. Version 5: also the goal buzz: type 5's create/destroy table
    words and its tap handler literal (WP3_GOAL_SITES). Version 6: also the crown hook, a `bl` in place of the vertical
    crown branch's store (WP3_CROWN_CALL). Version 7: also the notification hooks: three `bl`s of the ANCS client and the
    message popup's proc word. Version 8: also the face editor's set_color call repointed at the stub's hook
    (WP3_EDITOR_CALL). Version 9: also the card-list hook, a `bl` in place of each pager builder's `bl CardList`
    (WP3_CARD_LIST_CALLS)."""
    if len(stub) < WP3_STUB_HEADER.size:
        raise ValueError("bad stub header")
    magic, version = struct.unpack_from("<4sI", stub)
    if magic != b"WP3S" or version not in WP3_HEADERS or len(stub) < WP3_HEADERS[version].size:
        raise ValueError("bad stub header")
    fields = WP3_HEADERS[version].unpack_from(stub)[2:]
    widget, ember, goal, crown, notice, editor, card_ids = None, (), (), None, (), None, None
    if version == 1:
        code, view_name, hooks = fields, None, ()
    else:
        code, view_name, hooks = fields[:8], fields[8], fields[9:11]
        code += hooks
        if version >= 4:
            widget = fields[11]
        if 5 <= version < 0x10:
            goal = fields[12:15]
            code += goal
        if 6 <= version < 0x10:
            crown = fields[15]
            code += (crown,)
        if 7 <= version < 0x10:
            notice = fields[16:25]
            code += notice
        if 8 <= version < 0x10:
            editor = fields[25]
            code += (editor,)
        if 9 <= version < 0x10:
            card_ids = fields[26]
            code += (card_ids,)
    base = APP_VBASE + WP3_STUB_OFFSET
    if version >= 0x10:
        ember = fields[12:]
        for at, size in zip(ember[7:], (16, 20)):
            if at % 4 or not base <= at <= base + len(stub) - size:
                raise ValueError("bad stub header")
        scroll_bar = struct.unpack_from("<4I", stub, ember[7] - base)
        *accent, faces = struct.unpack_from("<5I", stub, ember[8] - base)
        if faces % 2 or not base <= faces <= base + len(stub) - 14:
            raise ValueError("bad stub header")
        code += (*ember[:7], *scroll_bar, *accent, *ember[9:])
    elif drop_views or keep_widgets is not None:
        raise ValueError("drop_views and keep_widgets need Ember's stub (header version 0x10)")
    if not all(p & 1 and base <= p & ~1 < base + len(stub) for p in code):
        raise ValueError("bad stub header")
    if view_name is not None and not base <= view_name < base + len(stub):
        raise ValueError("bad stub header")
    if widget is not None:
        check_wp3_widget(stub, base, widget)
    if len(stub) > WP3_STUB_MAX:
        raise ValueError(f"stub takes {len(stub):#x} bytes; the limit is {WP3_STUB_MAX:#x}")
    if len(out) != WP3_STUB_OFFSET:
        raise ValueError(f"app.bin is {len(out):#x} bytes; the stub goes at {WP3_STUB_OFFSET:#x}")
    guard = code[:5]
    out += stub
    if version == 1:
        out += bytes(-len(out) % 4)
        put_guard(out, GUARD_WP3, guard)
        return
    applist, view_proc = code[5:7], code[7]
    out += bytes(-len(out) % 8)
    table = APP_VBASE + len(out)
    out += out[WP3_VIEW_TABLE - APP_VBASE:WP3_VIEW_TABLE_END - APP_VBASE]
    out += WP3_VIEW_RECORD.pack(view_name, view_proc, 0, WP3_VIEW_ID, 0x102, 466, 466)
    if widget is not None:
        for view_id in WP3_PAGE_VIEWS:
            out += WP3_VIEW_RECORD.pack(view_name, view_proc, 0, view_id, 0x102, 466, 466)
    view_end = APP_VBASE + len(out)
    if widget is not None:
        out += bytes(-len(out) % 4)
        registry = APP_VBASE + len(out)
        stock = out[WP3_WGT_REG - APP_VBASE:WP3_WGT_REG - APP_VBASE + 4 * WP3_WGT_COUNT]
        if keep_widgets is not None:
            if unknown := set(keep_widgets) - set(range(WP3_WGT_COUNT)):
                raise ValueError(f"no stock widget(s) {sorted(unknown)}")
            for wid in set(range(WP3_WGT_COUNT)) - set(keep_widgets):
                stock[4 * wid:4 * wid + 4] = bytes(4)
        out += stock + struct.pack("<I", widget)
        put(out, WP3_WGT_LITERAL, struct.pack("<I", WP3_WGT_REG), struct.pack("<I", registry))
        put(out, WP3_WGT_BOUND, struct.pack("<H", 0x2800 | WP3_WGT_COUNT - 1), struct.pack("<H", 0x2800 | WP3_WGT_ID))
    if len(out) - WP3_STUB_OFFSET > WP3_STUB_AREA:
        raise ValueError(f"stub and view table take {len(out) - WP3_STUB_OFFSET:#x} bytes; "
                         f"the limit is {WP3_STUB_AREA:#x}")
    for lit in WP3_VIEW_START_LITERALS:
        put(out, lit, struct.pack("<I", WP3_VIEW_TABLE), struct.pack("<I", table))
    for lit in WP3_VIEW_END_LITERALS:
        put(out, lit, struct.pack("<I", WP3_VIEW_TABLE_END), struct.pack("<I", view_end))
    for (slot, stock), hook in zip(WP3_APPLIST, applist):
        put(out, slot, struct.pack("<I", stock), struct.pack("<I", hook))
    put_guard(out, GUARD_WP3, guard)
    if hooks:
        boot, ble = hooks
        for lit in WP3_HEAP_LITERALS:
            put(out, lit, struct.pack("<I", WP3_HEAP_OLD), struct.pack("<I", WP3_HEAP_NEW))
        put(out, WP3_BOOT_CALL, thumb_bl(WP3_BOOT_CALL, WP3_STOCK_HEAP_INIT), thumb_bl(WP3_BOOT_CALL, boot & ~1))
        put(out, WP3_BLE_CALL, thumb_bl(WP3_BLE_CALL, WP3_STOCK_BLE_READ), thumb_bl(WP3_BLE_CALL, ble & ~1))
    if ember:
        shade, post, scroll, cards_read, gone, font_open, slot_frame = ember[:7]
        dropped = set()
        for at in range(table, view_end, WP3_VIEW_RECORD.size):
            text, _, _, view_id, *_ = WP3_VIEW_RECORD.unpack_from(out, at - APP_VBASE)
            name = out[text - APP_VBASE:out.index(0, text - APP_VBASE)].decode()
            if view_id == WP3_CTRL_VIEW:
                put(out, at + 4, struct.pack("<2I", 0, WP3_CTRL_PRESENTER), struct.pack("<2I", shade, 0))
            elif view_id in WP3_MUSIC_PRESENTERS and ember[9:]:
                put(out, at + 4, struct.pack("<2I", 0, WP3_MUSIC_PRESENTERS[view_id]), struct.pack("<2I", ember[9], 0))
            elif name in drop_views:  # keeps its id and name; closes itself again (as in add_stub)
                struct.pack_into("<2I", out, at + 4 - APP_VBASE, gone, 0)
                dropped.add(name)
        if unknown := set(drop_views) - dropped:
            raise ValueError(f"no stock view(s) {sorted(unknown)}")
        for (at, stock), hook in ((WP3_CARDS_READ, cards_read), (WP3_FONT_OPEN, font_open), (WP3_SLOT_FRAME, slot_frame)):
            put(out, at, thumb_bl(at, stock), thumb_bl(at, hook & ~1))
        for (at, stock), hook in zip((WP3_FACE_COLOR,), ember[10:]):
            put(out, at, thumb_bl(at, stock), thumb_bl(at, hook & ~1))
        for at in WP3_POST_CALLS:
            put(out, at, thumb_bl(at, WP3_STOCK_POST), thumb_bl(at, post & ~1))
        for (at, stock), hook in zip((WP3_GESTURE_SCROLL, *WP3_SCROLL_BAR, WP3_ACCENT_FACES),
                                     (scroll, *scroll_bar, faces)):
            put(out, at, struct.pack("<I", stock), struct.pack("<I", hook))
        for sites, jump, hook in zip((WP3_ACCENT_OBJ, WP3_ACCENT_STYLE, WP3_ACCENT_SERIES, WP3_ACCENT_PICTURE),
                                     (thumb_b_w, thumb_b_w, thumb_bl, thumb_bl), accent):
            for at, stock in sites:
                put(out, at, jump(at, stock), jump(at, hook & ~1))
        put_rings(out, WP3_RING_WORDS)
    for (site, stock), hook in zip(WP3_GOAL_SITES, goal):
        put(out, site, struct.pack("<I", stock), struct.pack("<I", hook))
    if crown is not None:
        put(out, WP3_CROWN_CALL, WP3_STOCK_CROWN, thumb_bl(WP3_CROWN_CALL, crown & ~1))
    if editor is not None:
        put(out, WP3_EDITOR_CALL, thumb_bl(WP3_EDITOR_CALL, WP3_STOCK_SET_COLOR), thumb_bl(WP3_EDITOR_CALL, editor & ~1))
    if card_ids is not None:
        for site in WP3_CARD_LIST_CALLS:
            put(out, site, thumb_bl(site, WP3_CARD_LIST), thumb_bl(site, card_ids & ~1))

    if notice:
        ns, request, ds, proc, cards, page, delete, clear, list_close = notice
        for (site, stock), hook in zip(WP3_NOTICE_CALLS, (ns, request, ds)):
            put(out, site, thumb_bl(site, stock), thumb_bl(site, hook & ~1))
        put(out, WP3_NOTICE_PROC_WORD, struct.pack("<I", WP3_NOTICE_PROC), struct.pack("<I", proc))
        put(out, WP3_NOTICE_LIST_CLOSE_WORD, struct.pack("<I", WP3_NOTICE_LIST_CLOSE), struct.pack("<I", list_close))
        bls = [(WP3_NOTICE_LIST_CALL, WP3_NOTICE_FOCUS, cards), (WP3_NOTICE_DETAIL_CALL, WP3_NOTICE_FOCUS, page),
               *((site, WP3_NOTICE_DELETE, delete) for site in WP3_NOTICE_DELETE_CALLS),
               (WP3_NOTICE_CLEAR_CALL, WP3_NOTICE_CLEAR, clear)]
        for site, stock, hook in bls:
            put(out, site, thumb_bl(site, stock), thumb_bl(site, hook & ~1))


def add_emoji(out: bytearray, font: bytes) -> None:
    """Appends the font as a ROM (wp2apps.emoji.rom) and points the stub header's emoji_rom at it; the stub (header
    version 14) hands it to the stock reader (docs/emoji.md)."""
    from . import emoji  # the parameter of patch() has the name
    if struct.unpack_from("<I", out, STUB_OFFSET + 4)[0] < 14:
        raise ValueError("built-in emoji need stub header version 14")
    out += bytes(-len(out) % 4)
    struct.pack_into("<I", out, STUB_OFFSET + STUB_HEADER_V13.size, APP_VBASE + len(out))
    out += emoji.rom(font)
    out += bytes(-len(out) % 4)


def add_loader(out: bytearray, data: bytes, model: str) -> None:
    """Appends the App Loader's package and its trailer {"WP2L", u32 size}. The stub (58, wp2-core bundled.rs) looks for
    them at the image's very end, so nothing may follow."""
    pkg = package.parse(data)
    if pkg.kind != package.KIND_LOADER or pkg.model != model:
        raise ValueError(f"not an App Loader for {model}")
    out += bytes(-len(out) % 4) + data + bytes(-len(data) % 4) + struct.pack("<4sI", b"WP2L", len(data))


def check_wp3_widget(stub: bytes, base: int, widget: int) -> None:
    """The header's wgt_reg entry: inside the stub, id WP3_WGT_ID, a size class the stock size table has (0..4), and
    the tap action and the five callbacks Thumb functions inside the stub (card.rs WgtReg)."""
    if not (base <= widget and widget - base + 0x24 <= len(stub)) or widget % 4:
        raise ValueError("bad stub header: widget entry outside the stub")
    wid, size_class, _state, _scene, tap, *callbacks = struct.unpack_from("<BBHII5I", stub, widget - base)
    if wid != WP3_WGT_ID or size_class > 4:
        raise ValueError(f"bad stub header: widget id {wid:#x} class {size_class}")
    if not all(p & 1 and base <= p & ~1 < base + len(stub) for p in [tap, *callbacks]):
        raise ValueError("bad stub header: widget callback outside the stub")


def add_label(out: bytearray, stock: bytes, name: str) -> str:
    """Settings > About shows "<version>-<name>" (aboutlabel, docs/recon.md "About page label"); every machine-readable
    version (AT GETVERSION, the BLE replies, the OTA version code) stays stock. Sites are located in the `stock`
    image; the new bytes are appended to `out` (4-aligned), so call it after the stub and fix the ACTH after it.
    WP3 shape: the page's format pool word points at "%s-<name>" + the rest of the stock format (data only). Otherwise
    the page's `add.w rD, sp, #..` becomes `bl thunk`, thunk = `ldr rD, [pc, #0]; bx lr; .word label`: the page
    already called the info getter, so its lr is saved. Returns the label."""
    sites = aboutlabel.locate(stock)
    label = aboutlabel.label(sites.version, name)
    out += bytes(-len(out) % 4)
    at = APP_VBASE + len(out)
    if sites.fmt_pool_off is not None:
        word = sites.fmt_pool_off
        old = struct.unpack_from("<I", stock, word)[0]
        put(out, APP_VBASE + word, struct.pack("<I", old), struct.pack("<I", at))
        out += sites.fmt.replace(b"%s", f"%s-{name}".encode(), 1) + b"\0"
    else:
        if sites.page_rd > 7:
            raise ValueError(f"About page site uses r{sites.page_rd}; the thunk needs r0..r7")
        add = sites.page_add
        old = stock[add - APP_VBASE:add - APP_VBASE + 4]
        out += struct.pack("<HHI", 0x4800 | sites.page_rd << 8, 0x4770, at + 8) + label.encode() + b"\0"
        put(out, add, old, thumb_bl(add, at))
    out += bytes(-len(out) % 4)
    return label


def changed_ranges(old: bytes, new: bytes, gap: int = 16) -> list[tuple[int, int]]:
    """[start, end) offsets where new differs from old; runs closer than `gap` bytes are merged."""
    if len(old) != len(new):
        raise ValueError("ranges need equal lengths")
    out: list[list[int]] = []
    for i in (i for i in range(len(old)) if old[i] != new[i]):  # ponytail: byte scan, 2.5 MB takes ~0.3 s
        if out and i - out[-1][1] < gap:
            out[-1][1] = i + 1
        else:
            out.append([i, i + 1])
    return [(a, b) for a, b in out]


def stage_nor(nor: bytes, app: bytes) -> bytes:
    if len(app) > NOR_APP_SIZE:
        raise ValueError(f"app is {len(app)} bytes; the partition holds {NOR_APP_SIZE}")
    out = bytearray(nor)
    out[NOR_APP_OFFSET:NOR_APP_OFFSET + NOR_APP_SIZE] = app + b"\xff" * (NOR_APP_SIZE - len(app))
    return bytes(out)


def xz_chunks(data: bytes, chunk: int = 0x200000) -> bytes:
    """AOTA partition blob: per chunk b"LZMA", u32 16, u32 packed size, u32 size, then an XZ stream (stock: preset 6)."""
    out = bytearray()
    for i in range(0, len(data), chunk):
        piece = lzma.compress(data[i:i + chunk], format=lzma.FORMAT_XZ, preset=6)
        out += b"LZMA" + struct.pack("<III", 16, len(piece), len(data[i:i + chunk])) + piece
    return bytes(out)


def ota_xml_set(xml: str, file_name: str | None = None, **fields: int) -> str:
    """Sets `<tag>0x..</tag>` fields of one partition (by file_name) or, with no file_name, of the whole manifest."""
    if file_name is not None:
        blocks = [m for m in re.finditer(r"<partition>.*?</partition>", xml, re.S)
                  if f"<file_name>{file_name}</file_name>" in m.group()]
        if len(blocks) != 1:
            raise ValueError(f"ota.xml has {len(blocks)} partition(s) {file_name}")
        a, b = blocks[0].span()
        return xml[:a] + ota_xml_set(xml[a:b], **fields) + xml[b:]
    for tag, value in fields.items():
        xml, n = re.subn(rf"<{tag}>[^<]*</{tag}>", f"<{tag}>{value:#x}</{tag}>", xml)
        if n != 1:
            raise ValueError(f"ota.xml has {n} <{tag}>")
    return xml


def fix_aota_crc(image: bytes) -> bytes:
    """AOTA header: data CRC32 at +0x18 over [u16 +0x12, u32 +0x14), header CRC32 at +0x04 over +0x08..0x400.
    `fwkit pack` and `edit-app` leave the data CRC stale; the stock OTA client in the emulator checks it."""
    out = bytearray(image)
    start, end = struct.unpack_from("<H", out, 0x12)[0], struct.unpack_from("<I", out, 0x14)[0]
    if not (out[:4] == b"AOTA" and 0x400 <= start <= end <= len(out)):
        raise ValueError("not an AOTA image")
    struct.pack_into("<I", out, 0x18, zlib.crc32(out[start:end]))
    struct.pack_into("<I", out, 0x04, zlib.crc32(out[0x08:0x400]))
    return bytes(out)


def ota_xml_only(xml: str, file_name: str) -> str:
    """The manifest with every partition but `file_name` dropped."""
    blocks = list(re.finditer(r"\s*<partition>.*?</partition>", xml, re.S))
    keep = [m for m in blocks if f"<file_name>{file_name}</file_name>" in m.group()]
    if len(keep) != 1:
        raise ValueError(f"ota.xml has {len(keep)} partition(s) {file_name}")
    xml = xml[:blocks[0].start()] + keep[0].group() + xml[blocks[-1].end():]
    return re.sub(r"<partitionsNum>\d+</partitionsNum>", "<partitionsNum>1</partitionsNum>", xml)
