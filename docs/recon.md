# Stock app.bin reconnaissance for the app loader

Firmware: JX402 `1.0.0.73`, `app.bin` sha256 prefix `30e7978c39d8fb79` (2,465,920 B, base
`0x10000000`). All addresses are virtual. Tools: Ghidra 12.1.2 headless (`scripts/recon/decomp`,
`scripts/recon/ghidra/Dump.java`), capstone, and the emulator probe `scripts/recon/psram_probe.py`.
Extract the image with `uv run python scripts/recon/extract.py` (writes `runs/recon/`, not tracked).

Confidence: **high** = read from code and consistent with a second source; **medium** = read from
code only; **low** = inferred.

## Values the plan depends on

| Item | Value | Confidence | How |
|---|---|---|---|
| Core | Cortex-M33 (ARMv8-M MPU RBAR/RLAR format at `FUN_100f6708`), FPU present (S-registers in QEMU state) | high | decompile + emulator registers |
| MPU | enabled with `PRIVDEFENA` (`MPU_CTRL = 5`) at boot with three fixed regions, none on `ResFbHeap`; default map keeps `0x2000_0000–0x3FFF_FFFF` executable (see "Hardware: caches and MPU") | high | `FUN_100f6708`, `FUN_100f67cc` |
| PSRAM | 8 MiB at `0x38000000` (aliases `0x18000000`, `0x34000000` write-through, `0x3C000000` uncached) | high | emulator machine model + literal survey |
| Resource heap | `ResFbHeap` (JHeap): base `0x380A9340`, size `0x676B80`, end `0x3871FEC0`; init `FUN_101884e4` → `FUN_10146aa4`. The size literal occurs **three times**: `0x10188508` (init), `0x10188588` (getter `FUN_10188584`, `ldr r0,=0x676B80; bx lr`, no direct callers — likely reached through an ops table) and `0x101885F4` (second getter at `0x101885F0`) | high | decompile + literal search |
| `APP_BASE` | `0x386FF000` | **superseded**: no fixed app or loader address; both run from `ui_mem` RES blocks (plan 2 memory map) | — |
| `APP_SIZE` | `0x20000` (128 KiB) | decision | see below |
| Reservation | plan 2's stub patches **all three** `ResFbHeap` size literals `0x676B80` → `0x655CC0`, so the heap ends at `0x386FF000` and `[APP_BASE, APP_BASE + APP_SIZE)` is never handed out. Not yet applied or verified: plan 2 patches, fills the region with a marker and walks the UI with a heavy face first | decision, unverified; **superseded by plan 2 revision: 4 KiB stub RAM only** | — |
| Display | 466×466 round AMOLED; UI is LVGL (`lv_obj_set_width(…, 0x1D2)` in `FUN_100bb954`) on the Actions view manager (`ui_view`, `view_create`) | high | decompile + emulator frame size |
| Motor drive | PWM device `"PWM"` (`0x101DF1C0`), registers `0x40060000 + 0x100·ch` (`+0x00` ctrl, `+0x14` period, `+0x18` duty), clock-divider `0x40001068 + 4·ch`, 4 channels; motor uses channel 0 | high | device struct + driver decompile |
| PWM clock for the motor | driver init `FUN_10121504` writes `0x303` to every channel's clock register. Actions SDK `pwm_acts.c` (pinned commit `26f51e58`): bits 9–10 select the source (0 = 32 kHz RC, 1 = HOSC 32 MHz, 2 = 64 MHz), divider field `0..255` = n+1, `256..260` = /512, /1024, /2048, /4096, /8192. `0x303` = HOSC /4096 = **7812.5 Hz**, which is the SDK's `PWM_PIN_CYCLES_PER_SEC` 8000 rounded to a power-of-two divider; `get_cycles_per_sec` (`FUN_10121468`) reports that 8000 | high | decompile + SDK source |
| Motor call | `FUN_100fb4b4(_, ch=0, period=0xFF, pulse=strength, flags=1)` → PWM `api[0]` `pin_set_cycles` (`FUN_1012197c`); `pulse = 0` → `api[4]` channel off (`FUN_101214ac`) | high | disassembly |
| Stock PWM frequency | 7812.5 / 255 ≈ **30.6 Hz**; duty = `strength / 255`. Not measured on hardware | high (code), unmeasured | arithmetic + emulator `motor.log` (decoder per SDK) |
| Motor type | **ERM** (single-ended unipolar PWM at ~31 Hz, strength by duty, patterns by on/off timing, no resonance tuning) | medium | driver shape; no datasheet |
| Vibration levels | table `0x101F4A00` = `[255, 250, 0]`; level 0 is forced to 255 with pattern 2 (700 ms), level 1 = **250/255 = 98 %** with pattern 0 (300 ms), level 2 = 0 (off) | high | `FUN_100e17cc` (property `0x25`) |
| Why "minimum is too strong" | the weaker stock level is 98 % duty; the levels differ mainly by duration | high | follows from the table |
| Vibration settings screen | `setvib_view` (id `0x56`, scene `0xEA8D7813`) is one LVGL roller. Its options are `snprintf("%s\n%s\n%s")` of the scene's texts Strong / Standard / Off (format literal at `0x100BBADC`, again at `0x100BBBD0` for a language refresh); the roller index is the level (property `0x24`, no range check in the setter `0x100E1739`). The crown handler `0x100BB858` steps up while the index is `<= 1` (`cmp r1, #1` at `0x100BB892`). Readers of the level that bound it: `0x100E17CC` (preview, property `0x25`) and `0x100E17F4` (play by level), both `cmp r3, #2`. `wp2apps firmware --weak 350` points both table literals at a 4-entry copy `[255, 250, 0, 89]` at `0x10259E80`, the format at `"%s\n%s\nWeak\n%s"` at `0x10259E90`, and raises the three bounds by one. Weak is roller index 2 but level 3 (Off stays level 2): hooks at `0x10259EA0` swap 2 and 3 on the five calls that cross between index and level: preview `0x100BB730` from `0x100BB8AE` and `0x100BB938`, set level `0x100BB6F4` from `0x100BBC00`, get level `0x100BB6B8` from `0x100BB966` and `0x100BBA3E`. The event `0x71` path (`0x100BBB18`, `0x100BBB40`) reads and writes the level itself and is left alone. The Settings list (`setlist_view` `0x44`, row 7 at `0x100B548C`) shows the level's name as the Haptic subtitle from `view + 0x1AC + level * 8` (the three scene texts `{char *, u32}`); level 3 read past them and showed nothing, so `0x100B54B2` calls a hook that returns a static `{"Weak", 0}` for level 3 (`0x10259EE0`, text at `0x10259EF0`) and `0x100B54B8` becomes `nop.w`. The selected row uses `font48m.font` (LVGL binfont in `res`), whose Cyrillic is only `БИРСавгдзийклнрстуъыь`: "Слабый" rendered as "Сла ый", so the label is Latin. Row texts are scene text nodes holding an index into `bt_watch.<lang>` (24 string tables in `res`); fonts are subset to the glyphs their strings use | high (emulator) |
| Motor switch-on | `FUN_100fb4b4` is called from three places: `0x100FB168` and `0x100FB2A8` pass pulse 0 (off), `0x100FB398` (pattern player) passes the strength. `wp2apps firmware --motor 350` redirects that one `bl` to a 14-byte hook at `0x10259F00` (the zero gap before the ksdfs tail; stock reads only 32 bytes at `0x10259E3B`) that scales the pulse by 350/1000: emulator `motor.log` shows boot `349 30`, level 1 preview and charge popup `341 30` | high (emulator) |
| "Custom" in Haptic (stub 54, header 26) | `firmware.haptic_custom`, `fw/wp2-stub/src/vibration.rs`: the roller's rows come from the stub (`%s\n%s\nWeak\nCustom\n%s`), the crown's bound is 3, and the stub's functions take the calls that cross between row and level: get `0x100BB966`, `0x100BBA3E`; preview `0x100BB8AE`, `0x100BB938`; the check button's `bl` at `0x100BBC00` is a `nop.w` and the jump that pops the view, `0x100BBC08`, goes to the stub with the row still in r0. "Custom" keeps the level (Strong when it was Off) and opens the loader's screen (`LAUNCH_VIBRATION`); any other row turns it off. The settings are in `/NAND:/wp2apps/vib.cfg`. `wp2_motor` replaces the `bl` at `0x100FB398`: strength and frequency of every stock vibration, the pattern and pulse only of a message. A preview tells itself apart by a strength no stock level has (253 = ours, a level's minus one = the stock's). Each step of the crown also plays the stock's own tick, 980 ‰ for 6 ms. The Watch 3 Pro has another haptic chip and none of this | high (emulator) |
| Motor driver API | Zephyr device API at `0x101F5E7C`: `+0x0C` vibrate(dev, strength, pattern) = `FUN_100fb330`, `+0x10` set pattern table = `FUN_100fb0ec`, `+0x14` init = `FUN_100fb1fc`; driver handle at `*0x3801B164`; manager init `FUN_100e0cd8` | high | decompile |
| Pattern table | `0x101F4A0C`, 10 entries × 12 B: `u16 on_ms, u16 off_ms, u32 repeat, u32 total_ms`; count `u16` at `+0x78` (10). Entries: 300; 500; 700; 300/1700 for 60 s (×2, calls); 1000; 60; 150/850 for 2 s; 20; empty | high | dump |
| Properties | `ux2sys` table `0x101F4274`, 12 B each `{set, get, u16 size}`: `0x24` stored level (`+0x2C` of `0x380077F8`), `0x25` level preview → vibrate, `0x2A` (`SETMOTOR`) → vibrate 255 with pattern 5 (1000 ms); set `FUN_100e08b8`/`FUN_100e07b8`, get `FUN_100e082c` | high | decompile |

### Why `APP_BASE` / `APP_SIZE`

`psram_probe.py` filled PSRAM with a marker, reset the guest, walked the UI for 4 minutes (app list,
apps, swipes in all directions) and dumped PSRAM. The largest untouched block was
`0x38275000–0x383CF000` (1384 KiB), but it lies inside `ResFbHeap`, which serves resources and
frame buffers on demand, so "untouched during a walk" is not "free". No literal in the image points
into that range except ASCII coincidences. Taking the top 128 KiB of `ResFbHeap` and shrinking the
heap by the same amount is a guaranteed reservation at a cost of 2 % of the resource heap. Apps
link at `0x386FF000`, code and data in one image, executed directly from the `0x38…` mapping
(executable under the default map). The emulator does not model the MPU or caches; plan 2 verifies
execution there and repeats it on hardware only with approval.

### Consequences for plan 1

- Task 4 frequency knob: the motor is ERM, but at the stock ~31 Hz a low duty is likely felt as
  chopping rather than a softer buzz, so the lab keeps the knob: `[31, 62, 125, 250, 500, 1000,
  4000, 16000]` Hz, default 31 (stock).
- `motor(duty, freq)` in the loader maps to `pin_set_cycles` on channel 0 with
  `period = 7812 / freq` while the clock register holds the stock `0x303` (≥ 2 cycles, so up to
  ~3.9 kHz with coarse duty). Other frequencies need the divider changed (frequency API
  `api[6]` = `FUN_10121680`); the loader must write `0x303` back before handing the motor to stock.

## Emulator check of the motor path

`scripts/recon/motor_check.py` boots stock in a QEMU built with the motor log (cmf-watch-utils
branch `emu-motor-log`, divider decoded per the SDK table above) and calls the property handlers
through gdb with a manual call frame; it fails unless `(980, 30)` and `(1000, 30)` appear.
The log confirms the register values and timings the firmware writes; the frequency column is only
as good as the decoder, which now follows the SDK. `motor.log` (virtual ms, duty in ‰, Hz):

| Trigger | Log | Matches |
|---|---|---|
| boot | `… 1000 30` → `… 0 0` | pattern 6 (60 ms) at 255 |
| `0x25` level 1 preview | `… 980 30` for 300 ms | 250/255, pattern 0 (300 ms) |
| `0x25` level 0 preview | `… 1000 30` for 700 ms | 255, pattern 2 (700 ms) |
| `0x2A` `SETMOTOR 1` | `1000 30` in 1000 ms blocks until switched off | 255, pattern 5 (`total_ms` = 86,400,000, i.e. 24 h) |

## Items for plan 2 (located, not yet worked out)

| Item | Where to start | Confidence |
|---|---|---|
| App list | `applist_view` / `applist_list_view` / `applist_grid_view` / `applist_waterfall_view` strings at `0x10203A4B…`; launcher `launcher_app.c` (`0x1020364D`), `_launcher_key_event_handle` | medium |
| App launch | `system_app_launch` (`0x10054CF4`, from cmf-watch-utils docs), `system_app_launch_init` | medium |
| Overlay for notifications/calls | msgbox popups: `msgbox_cache popup …` (`0x101DF7BC`), `set_popup_msgbox` (`0x101DFAB4`), `notify_view` (`0x101DFC98…`), `btcall_view` (`0x1021B155`) | medium |
| Input | crown: `_knob_event_handler` (`0x1021B3E0`), keys: `*_key_event_handler`, touch: LVGL pointer indev (`INPUT_DEV_TYPE_POINTER`, `0x101FE090`) | low |
| Drawing | LVGL objects/canvas on the Actions view manager; colour depth and canvas API not yet read | low |
| Cyrillic | no Cyrillic UI strings in `app.bin`; fonts live in `/NAND:A/*.font` and are not inspected. The lab uses ASCII labels | medium |
| Storage | Zephyr FS mounts `/NAND:A` (UI), `/NAND:B`, `/NAND:C` (user dials, fonts), `/NAND:E` (animations), `/NAND:K` (boot) at `0x1020185B…`; these are read-only, so packages go to `/NAND:/wp2apps` on the writable FAT (plan 2, task 4) | medium |
| BLE command dispatch | handler table and AT group dispatcher `0x101F4D70` are documented in cmf-watch-utils `protocol/ble.md`; a free opcode is chosen in plan 2 | low |
| Stub location | NOR app partition `0x24000`, size `0x34B000`; `app.bin` uses `0x25A080`, leaving ≈ 964 KiB to append the stub. ACTH payload and header `sum32` must be recomputed (the emulator checks them, `emu/image.py`) | high |
| Zero runs inside `app.bin` | `0x101E5BB2` (10,830 B) etc. are initialised-data images, not free space | medium |

## Plan 2 findings

### Находки разведки

| Что | Адрес / значение | Увер. |
|---|---|---|
| ACTH | `+0x18` размер полезной нагрузки (сток `0x259C3C`), `+0x1C` = `0xFFFFFFFF − sum32(app[0x200:0x200+size])`, `+0x20` выравнивает `sum32(app[0:0x200]) = 0xFFFFFFFF`; пересчёт на стоке воспроизводит `0xDCF84B50`/`0x7929C5D6` | high |
| ACTH = `image_head_t` Actions SDK | `bootloader/soc/arm/actions/leopard/soc_boot.h` (lvgl/lv_port_actions_technology `26f51e5`): `+0x08` load_addr, `+0x0C` `ih_name[8]` (`0x62` = `"b"`), `+0x14` entry, `+0x18` img_size, `+0x1C` img_chksum, `+0x20` hdr_chksum, `+0x24` hdr_size `0x200`, `+0x2C` flags (сток 0, без подписи). `app_image_check()` (`boot/soc_boot_priv.c`) проверяет magic, вектор сброса по `+0x204` (нечётный, в пределах `code_max_len`), `img_size ≤ code_max_len`, обе суммы. Хвост `0x25A000..0x25A080` — `ksdfs.bin`, дописанный `build_firmware.py` после расчёта заголовка (сток не покрывает его размером, `0x1C4` нулей перед ним); прошивка ищет ksdfs по `0x10259E3B` (`FUN_100f5d2a`, «koff»), там нули, так что хвост не используется ни стоком, ни патчем. Установщик OTA проверяет только CRC32 файлов AOTA. Патчер: без заглушки размер стоковый, с заглушкой `len − 0x200`, итог сверяется `check_acth()` | high (SDK), medium (что бинарный загрузчик часов = SDK) |
| XIP | эмулятор отображает NOR `0x24000..+0x3DC000` на `0x10000000`, так что дописанные байты видны сразу | high |
| Инициализация кучи | `FUN_101884e4`: `bl 0x10146aa4` по `0x101884FA` (8 аргументов, 4 из них на стеке); литералы размера `0x10188508` (init), `0x10188588`, `0x101885F4` (геттеры) | high |
| BLE-диспетчер | `FUN_100d343c(frame)`, поля уже в host order; `c1 == 0xFFFF && c2 > 0x908B` → `default` по `0x100D34EA`: `ldrh r1,[r5,#1]` → `bl 0x100cc284` по **`0x100D34F0`** (`f8f7c8fe`), то есть чтение payload в `0x3804B0E6`, потом лог; `r5` — указатель на кадр | high |
| BLE-хелперы | `FUN_100cc284(buf, len)` — прочитать payload (0 = ok); `FUN_101b608c(&u16 out_len, buf, len, cmd)` → указатель на открытый текст или 0 (AES-CBC ключом сессии, CRC32); `FUN_101b605a(&u16 out_len, data, len, cmd)` → указатель на шифротекст; `FUN_101ddb66(dst, src, n, max)` = memcpy_s; `FUN_100cc2d4(frame, total)` — отправить; стоковый кадр ответа `0x3804B0DB` | medium |
| Ключ по команде | `FUN_100ccab4`: особый ключ только у `0x804B` и `(cmd & 0x7FFF) == 0x49`, остальные команды шифруются ключом сессии | high |
| Файлы (Zephyr fs, `struct fs_file_t` 0x2C Б) | open `0x10107030(file, path, flags)` (`READ 1`, `WRITE 2`, `CREATE 0x10`); read `0x10107238`; write `0x10107294`; seek `0x101072F0`; tell `0x10107350`; sync `0x101073A4`; close `0x101071E0`; unlink `0x1010764C(path)`; rename `0x10107704(from, to)`; поиск точки монтирования `0x10106FA0(&mp, path, 0)`; vtable `*(mp+0x1C)`: `+0x34` unlink, `+0x38` rename, `+0x3C` mkdir (обёртки `fs_mkdir` в образе нет) | high / mkdir medium |
| Таблица view | 162 записи по 0x18 Б, `0x100004B8..0x100013E8`: `{name, proc, presenter, 0, u16 id, u16 order, u16 w, u16 h}`; поиск `FUN_1018bc04(id)`; литералы начала: `0x101461AC`, `0x1018BC24`, `0x1018DF3C`; конца: `0x10055458`, `0x1018BC28`, `0x1018DF40`; открыть view: `FUN_101898bc(id, arg)`; id `0xF0` свободен | high |
| Сообщения view (стиль `proc`, как `goodbye_view` `0x10060A54`) | `proc(view_id, msg, data)`: 2 preload, 3 layout (`*(void**)data` — дисплей), 4 delete, 7 focus, 8 defocus, 0xB update, 0xD key (`data[0]` — код клавиши, байт `data+4 = 1` — «обработано») | medium |
| Коды клавиш (UART `view_key:`) | нажатие коронки `0x20000001` → `0x04000001`; поворот в списке `0xFFFF006F` / `0xFFFF006E` | medium |
| LVGL 8.3 | `lv_disp_get_scr_act 0x101255E0`, `lv_img_create 0x1013ED38`, `lv_img_set_src 0x1013ED50`, `lv_obj_set_pos 0x1012926C`, `lv_obj_set_size 0x101294C8`, `lv_obj_invalidate 0x10129FD8`, `lv_obj_del 0x1012C774`, `lv_obj_add_event_cb 0x10125A94`, `lv_timer_create 0x1013B10C`, `lv_timer_del 0x1013B1A4` (medium), `lv_event_get_indev 0x10125BD4` (low); события: `PRESSED 1`, `SHORT_CLICKED 4`, `RELEASED 8`, `SCROLL 0xB` | high, если не указано иное |
| Память UI | `ui_mem_aligned_alloc(type, align, size, caller) 0x101882C4` (типы 0..2); малые выделения `0x10146A3C(size, tag)` / free `0x101CE04A` | medium |
| ОС | `os_thread_create(buf, size, entry, p1, p2, p3, prio, opts, delay) 0x101BE1A2` (в начале `buf` лежит `k_thread` на 0x118 Б); `os_sleep(ms) 0x101BE1EC`; `k_thread_abort` — `0x10105C90` или `0x1019B2D8` | high / abort low |
| Всплывающие окна | `msgbox_cache_popup(id, udata) 0x100D5E34`; `set_popup_msgbox 0x100D6EB0` / `set_close_msgbox 0x100D6FB4` ведут флаги `*(u8*)0x3800FAF4` (бит 0 и бит 1 = окно открыто), id в `0x3800FAF6`/`0x3800FAF8` | high |
| PWM | `struct device` "PWM" `0x101DF1C0`, api `0x101FB190`: `[0] pin_set_cycles(dev, ch, period, pulse, flags) 0x1012197D`, `[4] off(dev, ch) 0x101214AD`, `[6] set(dev, ch, hz, duty%, pol) 0x10121681`; период — 16 бит | high |
| Список приложений | иконки из ресурсов сцены, построитель `FUN_1005e9d8` (число по `data+8`, записи по 3 слова с `data+0xC`, клик `0x1005EBA1`, событие 4); процедуры list `0x1005EEC9`, grid `0x1005EBC5`, waterfall `0x1005F101` | low, разбирает задача 9 |
| Эмулятор | ввод `input.txt`: `t down x y`, `c down` (коронка/питание), `r delta`, `p mV charger percent`; без стокового профиля `STOCK_AWAKE` не включается, поэтому харнес пишет `0xFFFFFFFF` в `**0x38037D14` (таймаут автосна, `system_set_auto_sleep_time`); NAND живёт в памяти QEMU и переживает сброс гостя | high |

`ResFbHeap`: литерал размера `0x676B80` встречается трижды (`0x10188508`, `0x10188588`, `0x101885F4`); патчер меняет **все три** на `0x675B80`: куча кончается на `0x3871EEC0`, выше лежит только RAM заглушки (`0x1000`). Загрузчик и приложения получают блоки кучи на время работы.

Stock 1.0.0.73 crashes (`MllcFailedHook`, 651,548-byte block, then a reboot) when the face carousel is scrolled with face `hvk9m1hmpyuheyd`; reproduced on unpatched stock, so the e2e walk does not scroll the carousel.

## Plan 2 revision: memory while running

Read-only recon for the owner's 2026-11-10 memory decision (loader and app allocated from the stock heap
only while running). Sources: `scripts/recon/decomp` on `0x10188200–0x10188700`, `0x10147124`,
`MllcFailedHook`; table dump of `0x101FD7F0`; a scratch build of `sdk/` with `ORIGIN = 0`.

| Item | Value | Confidence |
|---|---|---|
| `ui_mem` type table | `*0x1018837C = 0x101FD7F0`, 3 entries × 0x24 B: `{name, init, alloc, aligned_alloc, realloc, free, +0x18 dump, +0x1C, +0x20 total}`. Type 0 `FB`, 1 `GUI` (LVGL heap, 0x18000 B), 2 `RES`. `uimem dump [0\|1\|2], where 0-FB, 1-LVGL, 2-RES` | high |
| `ui_mem` API | `ui_mem_alloc(type, size, caller)` `0x10188234`; `ui_mem_aligned_alloc(type, align, size, caller)` `0x101882C4` (align must be a power of two, asserts otherwise); `ui_mem_realloc` `0x101883C4`; `ui_mem_free(type, ptr)` `0x10188380`. `caller` is a C string used only in the failure log | high |
| `FB` and `RES` share `ResFbHeap` | RES: init `0x101884E4` (the `ResFbHeap` init), alloc `0x10188518`, aligned_alloc `0x1018854C`, free `0x10188578`, `+0x18` `0x1018858C` (not a dump: the failure path, see below), total `0x10188584`. FB: aligned_alloc `0x101D78DC` (align ≤ 0x40, else returns 0) → `0x101885A8` (align 0x40, retries 15× with `os_sleep(2)`), free `0x101D78EA` → `0x10188578`, total `0x101885F0`. Both end in JHeap alloc `0x10147124` on the heap struct `0x38043824` | high |
| JHeap struct `ResFbHeap` (`0x38043824`) | `+0` name, `+4` total, `+8` free bytes (alloc subtracts, free adds), `+0xC` minimum free ever, `+0x14` flags/alignment bits, `+0x60` free-list head, `+0x68` end marker. Free block: `{next: u32, size: u32 & 0xFFFFFF}` (size includes the header) | medium |
| JHeap allocation policy | first fit from `+0x60`; a request of exactly `0x6A088` B (466·466·2, a full RGB565 frame) takes the last fitting block instead (best-from-end) | medium |
| **JHeap never returns NULL** | when `free < need` or no free block fits, `0x10147124` calls `MllcFailedHook` `0x101470C0`, which prints the heap dump, calls `0x100F6D84(0)` and spins forever → the watch resets. This is the `MllcFailedHook at line: 353` reboot seen with the heavy face. So loader, app and framebuffer allocations must be checked against the free list **before** calling `ui_mem_*` | high |
| Allocation size overhead | `need = size + hdr(type) + (flags & 0x3F) [+ 4 debug guard] [+ align − heap_align]`, rounded up to the heap alignment (4). Plan 2 uses the conservative bound `size + align + 0x100`; plan 2 task 1 measures the real overhead in the emulator | medium |
| Lock | JHeap alloc/free raise `BASEPRI` to `0x20` around list updates (no mutex). Walking the free list and allocating under the same `BASEPRI` makes check-then-alloc atomic against other threads | medium |
| Heap statistics | dump `FUN_10146BA4(heap, 1, 0)` prints `Total:%u, Free:%u (%u%%), Water:%u (%u%%), UsedMax:%u (%u%%), MaxBlock:%u`. Do not call RES `+0x18` (`0x1018858C`) for it: that one dumps, saves and panics (the watch reboots) | high |
| Rust codegen for relocatable images | with `ORIGIN = 0` and `-C link-arg=--emit-relocs`, rustc 1.97 emits `R_ARM_THM_MOVW_ABS_NC`/`R_ARM_THM_MOVT_ABS` pairs for addresses (hello: 4 + 4, vibration-lab: 20 + 20, plus 6 `R_ARM_ABS32`). With `-C target-feature=+no-movt` addresses go to literal pools: only `R_ARM_ABS32` remain (hello 3, vibration-lab 28), plus PC-relative `R_ARM_THM_CALL`/`R_ARM_THM_JUMP24` that need no fix-up. `e_entry = 0x1`. rustc warns that `no-movt` is an unknown/unstable feature, but honours it | high |
| Cache maintenance for code in PSRAM | `0x101BEE52 (addr, size)`: SPI1 (PSRAM) cache write-buffer flush + write back and invalidate of the range; `wp2_core::load::load` calls it. See "Hardware: caches and MPU" | high |

Heap probes (emulator, patched image): `ui_mem_aligned_alloc(2, 8, 0x10000, 0)` costs 0x10018 bytes of `free` (`u32(0x38043824 + 8)`), i.e. a JHeap overhead of `0x18`, within the plan's `SLACK`. `FUN_1018858D` is not a dump helper but the stock failure path (prints `Dump:ResFbHeap … MaxBlock:0`, then `save_all_data` and panics), so the tests never call it and check the free list (`u32(0x38043824 + 0x60)` chain) instead.

Heavy-face selection for the e2e walk (candidates in `emu faces --sort downloads` order, first whose stock control walk of 240 s has one boot, no `MllcFailedHook`, no fatal):

| Face | Control on unpatched stock | Verdict |
|---|---|---|
| `hvk9m1hmpyuheyd` (NMS 176, 1267 downloads) | 2 boots, 1 `MllcFailedHook` (651,548 B) | rejected |
| `kcumc43wn4cb8e9` (Wavy Seconds, 534) | `emu run --fmc-face` fails: QEMU stops on an unimplemented write at `0x40070504` during boot | rejected |
| `w23jrco8sqew3nv` (Concentric Hal, 476) | 1 boot, no `MllcFailedHook`, no fatal | chosen |

## Plan 2, task 4: view table bounds

Disassembly of every PC-relative load of the six literals listed under "Таблица view" (`scripts/recon` + `llvm-objdump`):

| Literal | Reader | Meaning |
|---|---|---|
| `0x1018BC24` / `0x1018BC28` | `FUN_1018bc04(id)`: `for (e = start; e < end; e += 0x18) if (e->id == id) return e;` | view table start / end |
| `0x1018DF3C` / `0x1018DF40` | `FUN_1018dc9c` (view create), the same inline loop with step `0x18` | view table start / end |
| `0x101461AC` | `FUN_10146060`: loop `0x100003A0 .. 0x100004B8`, step `0x1C`, entries go to `os_thread_create` | **end of the preceding table**, not the view table start |
| `0x10055458` | `FUN_10055420`: `0x100013E8 .. 0x100015E8`, count `(end − start) >> 4` passed to `0x100D5D64` | **start of the following table**, not the view table end |

The view table sits between two linker-generated tables, so their bounds share values with it. The patcher
therefore rewrites only the four view literals; `0x101461AC` and `0x10055458` stay stock (rewriting them would
walk the thread table over the new view table and drop the following table). No other code reads the
table: no aligned word in the image points into `0x100004B8..0x100013E8` except two bit-mask constants
(`0x10000800` at `0x1017324C`, `0x10000808` in data at `0x101EC848`), no `movw` of `0x04B8`/`0x13E8`/`0xF30`,
and the count `0xA2` is never used — both readers are bounded by the end pointer. The view manager
`0x10187000..0x10190000` has no `cmp rN, #0xEE..0xF0`; ids are stored as `u16`; the highest stock id is
`0xED`. Byte `+0x13` of an entry (high byte of the `0x0102` field) indexes a 3-entry display table at
`0x38043A78` (`FUN_1018e580`, must be ≤ 2).

Preload result (`FUN_1018dc9c`, `0x1018DE08`): the view is created and its scene prepared
(`FUN_1018e580`, `FUN_1018e6e4`), then `proc(id, 2, view+0x1C)` (or `presenter(id, view+0x1C, 2, …)` when
`+8` is set). A non-zero result logs, calls the scene cleanup `FUN_1018e6bc`, frees the view and returns the
code to `FUN_101898bc`, so the previous view stays on screen. The stub returns `-2` there when the loader
is missing, corrupt or does not fit.

### Mounts and `mkdir` (emulator probe, `fs_get_mnt_point` + mount list walk)

| Mount | Type | API (`mp+0x1C`) | Writable |
|---|---|---|---|
| `/NAND:` | 0 (FAT) | `0x101F6AC0`: all 20 entries set, `mkdir` (`+0x3C`) = `0x101079F1` | yes |
| `/NAND:A`, `B`, `C`, `E`, `K` | 2 | `0x101F5CD8`: open, read, lseek, tell, close, mount, unmount, stat, statvfs only; `write`, `truncate`, `sync`, `opendir…closedir`, `unlink`, `rename`, `mkdir` are 0 | no |

`fs_get_mnt_point` takes the longest prefix, so `/NAND:C/…` reaches the read-only type 2 fs. Stock writes go to
`/NAND:/…` (`/NAND:/epo.bin`, `/NAND:/record.pcm`). The plan's `/NAND:C/wp2apps` (and its fallback, files in
the root of `/NAND:C`) cannot be written; `wp2_core::layout::DIR` is `/NAND:/wp2apps` instead, on the FAT,
which has `mkdir`.

### Calling stock code from gdb

A plain QMP/gdb stop can land in an ISR or the idle thread. Calling a function that takes a mutex there
(`fs_get_mnt_point`, `FUN_101898bc` → `os_mutex_lock 0x101BE218`) panics with `Fault during interrupt
handling`. The harness therefore breaks on the entry of `os_mutex_lock` (only threads call it) and runs the
call from that thread. `os_sleep` is not a usable hook: nothing calls it while the watch idles.

## Plan 2, task 6: LVGL colour format and touch input

Ghidra (`scripts/recon/decomp`) on `0x1013E9AC`, `0x1013E52C`, `0x1012F38C`, `0x10125BD4`, `0x101C4C80..0x101C5000`,
`0x1012EE94`; view delete path disassembled at `0x1018D7FC..0x1018D8AA`.

| Item | Value | Confidence |
|---|---|---|
| `LV_COLOR_DEPTH` | **16**: `lv_canvas_fill_bg` (`0x1013E9AC`) clears a `TRUE_COLOR` buffer with `memset(data, 0, w·h·2)`; stock icons are `TRUE_COLOR_ALPHA` 96×96 in 27648 B (3 B/px) | high |
| `LV_COLOR_16_SWAP` | **0**: the built-in decoder (`0x1012F38C`) turns palette entries into `b>>3 \| (g>>2)<<5 \| (r>>3)<<11`, plain RGB565 | high |
| Framebuffer | `FB_BYTES = 466·466·2 = 0x6A088`, type `FB` (0), align `0x40`; `lv_img_dsc_t.header = 4 \| 466<<10 \| 466<<21` | high |
| `lv_coord_t` | **32 bit** (`LV_USE_LARGE_COORD`): `lv_indev_get_point` copies two words; `lv_point_t` = `{i32 x, i32 y}` | high |
| `lv_obj_add_flag(obj, flags)` | `0x10128D39` (`obj+0x24 \|= flags`); stock calls it with `2` (`LV_OBJ_FLAG_CLICKABLE`) next to `lv_obj_add_event_cb` (`0x10125A95`) | high |
| `0x10125BD4` | **not** `lv_event_get_indev`: it is `lv_obj_remove_event_cb(obj, cb)` (walks `spec_attr` event list, returns bool) | high |
| `lv_event_get_target / current_target / code / param / user_data` | `0x101C4C93` (`e+0`) / `0x101C4C97` (`+4`) / `0x101C4C9B` (`+8 & 0x7F`) / `0x101C4CA3` (`+0x10`) / `0x101C4CA7` (`+0xC`) | high |
| Event parameter of `PRESSED`/`RELEASED` | the active indev (`*0x3802AED4`), as in LVGL 8.3 (`lv_event_send(obj, 1/8, indev_act)` in the indev proc) | high |
| `lv_indev_get_point(indev, &point)` | `0x101C4F57`: pointer/button type → `act_point` (`indev+8`, `+0xC`), else `-1,-1` | high |
| Image cache | `LV_IMG_CACHE_DEF_SIZE = 0`: `_lv_img_cache_open` (`0x1012EE94`) reopens a single static entry per draw and `lv_draw_img` closes it, so no cache entry keeps `&DSC` or the framebuffer | medium |
| View delete order (`FUN_1018DC9C` area) | display op `+0x10` → `proc(id, 4, view+0x1C)` → … → scene cleanup `FUN_1018E6BC` (display op `+4`). The view's own `lv_obj_del` in msg 4 runs before the scene is torn down | medium |
| Layout after preload | the view manager sends msg 3 only after a `{9, 3, id}` message: `ui_view_layout(id)` `0x101D72FF` (`0x10182060(id, 3, 0, 0)`). Stock preload handlers (`goodbye_view`) end with `return ui_view_layout(id)`; a preload that just returns 0 leaves the view created and focused but never laid out (e2e: no `view 240 layout started`) | high |

## Plan 2, task 10: "Custom Apps" row in the stock app list

Ghidra (`scripts/recon/decomp`) on `0x1005E790..0x1005F300`, emulator probes on stock and patched NOR.

### Stock app list

| Item | Value | Confidence |
|---|---|---|
| Entries | `0x101EAF40`, flash, **25 × 12 B** `{u32 icon_res_id, u32 label_res_id, u32 target}`; the ops table follows at `0x101EB06C`, no room. Literals: `0x1005E7E4` (click), `0x1005E9C4` (grid), `0x1005EC40` (list text), `0x1005ED58` (list preload), `0x1005F170` (waterfall preload) | high |
| `target` | `≤ 0xF4` → `FUN_101898bc(target, 0)`, else a Thumb function. Views: 0 `0x6A` sportlist, 3 `0x73`, 10 `0xDC`, 11 `0xC5`, 12 `0x90`, 13 `0x88`, 15 `0x8C`, 16 `0xCF`, 17 `0x1C`, 18 `0x61`, 19 `0x81`, 20 `0xCD`, 21 `0xCE`, 22 `0x86`, 23 `0x43`, 24 `0x44` setlist; functions at 1, 2, 4–9, 14 | high |
| Icons, labels | hash ids into the scene resources `/NAND:A/bt_watch.sty`/`.res` and `/NAND:A/bt_watch.<lang>`; loaded by `FUN_101848d4(scene, ids, out_img_dsc, 0, n)` / `FUN_10184a5c(scene, ids, out_text, n)`. There is no "Apps" string | high |
| Count | 25 is an immediate everywhere (`0x1005ECB8`, `0x1005ED02`, `0x1005F134`, `0x1005F218`, `0x1005F230`, `0x1005F2CE`, click `0x1005E7B0` `cmp r4,#0x18`); `data+8` only stores it | high |
| View data (list) | `applist_view` id `0x12`, desc `0x101EB07C` (`+4` size `0x230`). `data = *(view+0x14)`: `+0` screen, `+4` scroll container (rows 0..24 in order), `+8` u8 count, `+0xC` 25 × `lv_img_dsc_t`, `+0x138` 25 × `TextRec {const char *text; u32 0}`, `+0x200` label `lv_style_t`, `+0x20C` font `/NAND:A/font32M.font`, `+0x214` label height (39). Arrays are packed, so a table entry cannot be added without moving ≈ 20 offsets | high |
| Styles | preload `0x1005E848` reads property `0x2C`; `*(0x101EB0AC + 4·style)`: 0 list desc `0x101EB154` (**default**), 1 waterfall `0x101EB184`. Grid (`0x101EB0B4`) is dead in 1.0.0.73: `applist_grid_view` shares id `0x12` and the lookup returns the first entry | high |
| Style desc | `{u8 flags, u8, u16 view_id, u16 data_size, …, +0xC layout, +0x14 focus, +0x1C preload, +0x20 unload, +0x24 res reload, +0x28 key, +0x2C misc}`; the layout is called only through the RAM pointer to the selected desc (`0x1005E8A4`) | medium |
| Click | event 4 (SHORT_CLICKED) on a row → `0x1005ED75` → `FUN_1005e790(row->user_data)`: `index < 25`, `table[index].target`. Emulator: tap on row 0 → `view:106` (sportlist) | high |
| Row (layout `0x1005EEE4`) | `row = lv_obj_create(cont)`, `user_data = i`, size `0x18A × icon.h`, cb `0x1005ED75` on 4, first row `lv_obj_align(1, 0x10, 0x50)`, then `lv_obj_align_to(row, prev, 0xD, 0, 8)`; vendor image create `0x1005A015` + flag `0x4000` + set_src `0x1005A02D`; vendor label create `0x1005B579`, size `(0x172 − icon.w) × data[+0x214]`, style `data+0x200`, long mode `0x101ACBA5(3)`, set_text `0x1005B70D(&TextRec)`, flag `0x4000`, `lv_obj_align_to(lab, img, 0x14, 0x18, 0)`. After the loop: restore scroll, fisheye once, vendor scrollbar, return 0 | high |
| Unload `0x1005EC51` | save scroll → `lv_obj_clean(scr)` (all rows) → `lv_style_reset(+0x200)` → free 25 images and 25 texts by `data[8]` → close font. `data[8]` must never change | high |

LVGL addresses (Thumb): `lv_obj_create 0x10127CFD`, `lv_obj_get_child(obj, i) 0x1012C3DD` (negative from the end),
`lv_obj_get_child_cnt 0x1012C4AD`, `lv_obj_clean 0x1012C881`, `lv_obj_set_size 0x101294C9`, `lv_obj_set_x 0x101290CD`,
`lv_obj_align 0x101C5DE5`, `lv_obj_align_to 0x1012A87D` (5th argument on the stack), `lv_obj_add_flag 0x10128D39`,
`lv_obj_add_event_cb 0x10125A95`, `lv_obj_add_style 0x1012BB15`, `lv_obj_get_scroll_y 0x101C6515`,
vendor image `set_zoom 0x1005A2D1`.

### The patch (P5, option D)

The rodata word `0x101EB160` (list desc `+0xC`, stock `0x1005EEE5`) points to the stub's `wp2_applist_layout`. It
calls the stock layout and, when that returns 0 with `data[8] == 25` and 25 children in the container, adds a
"Custom Apps" row built exactly like the stock rows and shows it first. Its own cb on event 4 calls
`FUN_101898bc(0xF0, 0)`. The table, the count, the indices and the view data stay stock; the row dies with the screen
in the stock unload. The waterfall style (Grid View) is covered since stub 14, next section.

- Order: the row stays the **last child** (index 25), because the stock fisheye `0x1005ED98` (cont event 11, user
  data `data`) walks `children[0 .. data[8]]`. The row is placed with `lv_obj_align(row, 1, 0x10, 0x50)` (stock row 0's
  spot), then each stock row is re-chained with `lv_obj_align_to(row_i, prev, 0xD, 0, 8)`. A stub cb on cont event 11
  applies the stock fisheye to our row, then `lv_event_send(cont, 11, NULL)` (`0x101259C5`) re-runs both. No child-move
  API is needed; clicks use `row->user_data`, so stock rows keep their indices.
- Fisheye (`0x1005ED98`): `mid = (FUN_101298b8(row) + FUN_10129b04(row)) >> 1` (top and bottom y in the content),
  `d = |mid − 233 − lv_obj_get_scroll_y(cont)|`; `d < 104`: zoom 256, opacity 255, `x = d / 3.25 + 16`;
  `d < 281`: zoom `256 − (90d − 9360) / 177`, opacity `255 − (180d − 18720) / 177`, `x = (d − 104) / 1.92 + 48`
  (floats at `0x1005EEC0/C4`); else untouched. Zoom goes to `simple_img_set_zoom 0x1005A2D1` (row child 0), opacity
  to `0x101C74C5(label, opa, 0)` (row child 1), x to `lv_obj_set_x`. The stub's integer version matches the float
  one for every `d < 281`.
- Icon: stock format `TRUE_COLOR_ALPHA` 96×96 (`header 0x0C018005`, RGB565 LE + A8, 27648 B), own artwork (circle
  `0x2966` with 2×2 rounded squares `0xF79E`, the stock circle and glyph colours, glyph box 40 px like the stock one),
  drawn at layout time into one RES block `[64 B][pixels][lv_img_dsc_t]` (≈ 27.7 KiB), freed by a cb on the image's
  `LV_EVENT_DELETE` (33). Unaligned pixel data (block + 12) stops QEMU on the Display Engine write `0x4006C020`; the
  stock icons are 64-byte aligned and so is ours. The emulator's VG-Lite model reads 3-byte pixels only behind the
  stock resource-cache header (`cmf-watch-utils` `acts_vg_resource_packed`: `+8` size `align64(64 + w·h·3)`, `+16/+20`
  w/h, `+24` 3, `+32` pixel address) and otherwise assumes ARGB8888 (garbage). The firmware programs the GPU the same
  way for stock icons and ours, so the 64 B mimic that header; the hardware does not read it.
- Label: `TextRec {"Custom Apps", 0}` in stub flash. The vendor label keeps the pointer (static flag) and re-reads
  `rec->text` on every refresh (language change), so both must live as long as the label.
- RES heap: the label canvas (A4, 280×39) takes ≈ 5.5 KiB while the list is open and is freed by its destructor
  (`0x101ACB9F`); the icon block is freed on delete. `ResFbHeap` free bytes are equal after each list open/close
  cycle (emulator).
- The saved scroll position is restored by the stock layout before the rows move; positions are the same, only the
  end of the list may come up one row short.
- Harness: list scrolled to the top: "Custom Apps" at `y ≈ 128`, Exercise (row 0) at `y ≈ 232`; scrolled to the end
  (16 swipes `(233,400)→(233,120)`): Settings (row 24) at `y ≈ 340`, row 23 at `y ≈ 236`.
  The stock view manager logs `view <id> focused` for every view (including `0xF0`); `_view_focus:1` is logged
  only by stock procs. The crown scrolls the list as in stock (same frame deltas).

Rejected alternatives: a settings entry (`sysmenulist_view` `0x4C`, same static table shape), a long crown press in
the list (desc `+0x28` key handler; the long-press code and whether the system swallows it are unknown), own
resources (labels and icons come from vendor `/NAND:A` resources).

### BLE install channel (task 5)

- The stock decrypt `0x101B608D` logs `check_extra_data fault` and drops frames with an empty plaintext, so END
  carries one dummy byte.
- `uart0.log` logs every incoming frame as `head_id/ability_id/cmd_id/length_id` and every reply as
  `wewear send ability:… cmd:…`; handy for probes.
- `0x804D` shows the "ble_connect" popup and sets `set_autosleep_time:5000`.
- With the clock off by more than 2 minutes, `0x8004` time sync makes the stock app log `TIMESTAMP OVER 2min
  RECOVERED` and reboot through a factory recovery; the host handshake skips `0x8004`.

### Bind popup, authkey and session key (early-review fixes)

- Stock key buffers: authkey `0x38048E08` (16 B; `0x804B` and `0x8049`/`0x0049` frames, `0x100CCAB4`), session
  key `0x380029A6` (16 B; every other system frame). At boot `0x100CC348` copies the authkey from `0x38007804`
  (all zero, `key1 init: 0x0 …` in `uart0.log`) and loads the session key from the NVRAM key `APP_SESSION_KEY`
  (absent in the fixture: `g_session_key_save err:-2`, buffer stays zero). `SESSION_KEY init` (`0x100CCFDC`,
  from the `0x804B` handler) sets `session = sha256(nonce ‖ authkey)[:16]` and saves it to NVRAM.
- The `0x804B` handler does not check its request: it answers any frame with a fresh nonce encrypted under the
  current authkey. Right after boot the authkey is zero, so a client that never paired gets the nonce, derives
  the session key and is answered by the stub (probe `runs/e2e/fixprobe-old.log`: `INFO` with the derived key got
  status OK). A frame encrypted with an all-zero session key alone is not answered.
- The stub therefore answers `0x90A0..0x90A4` only while both the authkey and the session key are non-zero. A
  non-zero authkey comes only from a passed `0x8047` challenge (needs the pairing secret). There is no cleaner
  stock signal: `0x8047` sets its flags `0x380498AA/AB` before it checks the signature.
- **Threat model: the gate only closes the zero-key path.** The pairing secret is not secret to a BLE client.
  Any connected client reads it with `AT GETSECRET` on the shell characteristic, and the second `0x8049` binds
  without a tap on the watch. This holds in the emulator (the CLI and the e2e "attacker" in
  `test_unpaired_session_refused` both do it) and on the real watch: the owner's read-only check (2026-11-10)
  got the 32-hex secret on an unbonded Mac with no confirmation on the watch (macOS MTU 247, all expected UUIDs
  present). **Anyone in BLE range can complete the stock handshake and install a package silently.** That is
  the same exposure as stock OTA, and the owner accepted it as is; there is no code change for it.
- `0x8047` sets `*0x380498AB = 1`; the next `0x8049` (`0x100CDCAC`) then opens the bind popup
  (`ble_pair_request_msgbox`, sets the flag to 2) and does not answer. Any later `0x8049` sees 2 and answers at
  once with the authkey; `0x804D` closes the popup when the flag is 2.
- Confirming the popup (`bind_pick_receive`, `0x100D09E6`) calls `0x100CD2CC`, which zeroes the authkey (and
  `0x38007804`), and sends the `0x0049` reply encrypted with that zero key. The host decrypted it with its
  authkey and failed with `bad padding`: the demo install flake (owner taps on the popup,
  `runs/e2e/demo-215315`). The host now sends `0x8049` twice and, on a zero-key reply, restarts from `0x8047`.


### Grid View (stub 14)

Settings > App view > "Grid View" sets property `0x2C` to 1: the waterfall desc `0x101EB184` (data size `0x15C`),
layout `0x1005F180`, preload `0x1005F11C`, unload `0x1005F098`; its other handlers are stock no-ops. Ghidra and
capstone on those plus the scroll cb `0x1004ABB0`.

| Item | Value | Confidence |
|---|---|---|
| View data | `+0` screen, `+4` 25 × `lv_img_dsc_t` (the list's icons, 96 px), `+0x130` icon array (25 × `lv_obj_t *`, `0x10146A3D(size)`: zeroed `k_heap` block, freed by unload through `0x101CE04B`), `+0x134` container (`0x1D2` square, pad 80, scroll cb `0x1004ABB1` on event 11 with user data `data`), `+0x138` u8 25 (preload; unload frees the images by it), `+0x13C` u32 count (the scroll cb's), `+0x148` left x, `+0x14C` column gap (`0x3C` for 96 px icons), `+0x144/0x150/0x154/0x158` pitch × 9, 2, 4, ½ | high |
| Positions | `pitch = icon.h + 0x28`; icon `i` in row `i / 3`: `i % 3 == 0` middle (`x0 + w + gap`, `y`), `1` left (`x0`, `y + pitch/2`), `2` right (`x0 + 2(w + gap)`, `y + pitch/2`); `lv_obj_set_pos 0x1012926D` | high |
| Icon | vendor image `0x1005A015(cont)`, set_src `0x1005A02D`, pivot `0x1005A119(img, w/2, h/2)`, `user_data = i`, cb `0x1005F0DD` on event 4 (`table[user_data].target`), flag CLICKABLE (2) | high |
| Scroll cb | zoom by distance from the centre for `objs[0 .. count]` (side columns capped at `0x119`); with a gap > 0 it bends the side columns: for every `i % 3 == 1` it sets x of `objs[i]` **and `objs[i + 1]`**, so a last left icon needs a neighbour in the array | high |
| After the icons | `lv_obj_update_layout 0x1012A849`, saved scroll (negative: rows wrapped by `pitch·2`), `lv_obj_scroll_to_y 0x1012B381`, vendor scrollbar `0x100D93CC` | medium |

The patch: the rodata word `0x101EB190` (waterfall desc `+0xC`, stock `0x1005F181`) points to the stub's layout
(header field 20). It calls the stock layout, adds its own icons on the container (FMC: Custom Apps, a tap opens
`0xF0`; Cinder: one per installed app plus the kept stock ones), puts them first in a new array from `0x10146A3D`
(the old one goes back through `0x101CE04B`, the unload frees the new one the same way), places every icon in the
array again by the formula above, hides the stock icons it leaves out, sets `+0x13C`, and adds a hidden object after
a last left icon. Then it updates the layout, scrolls to the restored position (clamped by LVGL) and sends event
11 once for the zoom. `+0x138` and the 25 image descriptors stay stock.

### Watch 3 Pro (1.0.1.77): a row per app (stub 21)

Capstone on the stock app.bin (sha256 `815a21fc…`) from the List style's layout and update, matched to the WP2 code
above; the same shape with other addresses, more entries and three optional ones. `model::WP3` holds every value the
stub uses.

| Item | Value | Confidence |
|---|---|---|
| Entries | `0x10215788`, flash, **30 × 12 B** `{u32 icon_res_id, u32 label_res_id, u32 target}` (literal `0x1004673C`) | high |
| `target` | `< 0x118` → `view_open(target, 0)` (`0x1019DEB1`), else a Thumb function; 0 does nothing. Views: 0 `0x6A`, 3 `0xF1`, 10 `0xFB`, 11 `0xED`, 14 `0xDC`, 15 `0xC5`, 16 `0x90`, 17 `0x88`, 19 `0x8C`, 20 `0xCF`, 21 `0x1C`, 22 `0x61`, 23 `0x81`, 24 `0xCD`, 25 `0xCE`, 26 `0x86`, 27 `0x43`, 28 `0x44`, 29 `0x4D`; functions at the others | high |
| Count | `data+8` = 30; entries 11, 9 and 10 are shown only while flag bits 0, 1, 2 of `data+0x290` are set (layout `0x1004725C`), so 27 to 30 rows; the update `0x10047350` reads two of the flags from properties `0xA6`/`0xCF` and rebuilds (`lv_obj_clean(screen)`, then the layout) only when they changed | high |
| View data (list) | `*(view+0x14)`: `+0` screen, `+4` scroll container (rows in entry order, hidden entries skipped), `+8` u8 count, `+0xC` 30 × `lv_img_dsc_t` (12 B), `+0x174` 30 × `TextRec`, `+0x264` label `lv_style_t`, `+0x26C` font, `+0x274` line height (47), `+0x290` flags | high |
| Styles | List: ops `0x10215A60` (layout `0x10047165` at `+4`, update `0x10047351` at `+8` = the hook slot `0x10215A68`). Grid: ops `0x10215940`, layout `0x10046B6D`, update `0x10046D99` at `0x10215948`; 160 px icons, three per row | high |
| Row (layout `0x10047164`) | `row = lv_obj_create(cont)` (`0x10138B49`), `user_data(+0x10) = i`, size `0x18A × icon.h`, click cb on event 4, first row `lv_obj_align(1, 0x10, 0x50)`, then `lv_obj_align_to(row, prev, 0xD, 0, 8)` (`0x10139C45`); image `0x10041959` + flag `0x4000` + set_src `0x101C675D`; label `0x1014BB49`, size `(0x172 − icon.w) × data[+0x274]`, style `data+0x264`, long mode `0x1014C611(3)`, `0x1014C5D1(&TextRec)`, scroll setup `0x101ECE0B(0, −1, 0)`, flag `0x4000`, `lv_obj_align_to(lab, img, 0x14, 0x18, 0)` | high |
| Click | event 4 → `0x10046FE4`: `user_data` of the event's object (u16) → ops `0x102158F0` `+0xC` = `0x100466E4(index)`: `index ≤ 0x1D`, `table[index].target` | high |
| Fisheye | container event 11 → `0x10047008` (user data `data`): walks **every** child of the container (`spec_attr->children`, count at `+4`), child 0 is the image (zoom `0x101C6801`), child 1 the label (opacity `0x101E664F`), x by `0x101E4D55`; only children with `y1 < 0x1D2` and `y2 ≥ 0`. No user data read. Run once by the layout with code 10 | high |
| Back | the view-stack pop `0x1019DC28` (`model.view_pop`): stack count at `+0xA0`, `≤ 1` returns −61, else pops; the same shape as WP2 `0x101897FC` (`tests/test_model_stock.py` checks both); called after the world clock's `wcd view_stack_pop` log (`0x1007D4DA`) | high (static), emulator below |

The hook: the update slot `0x10215A68` points to the stub's `wp3_applist_list`, which runs the stock update and
then puts our rows after the stock ones as more children of the container: a row per installed app (its package
icon, 96 px like the stock icons, and its name as a title), then "Apps". The rows are chained from the top (ours
first, at the stock first row's spot), then every stock row in its order, and one event 11 runs the fisheye on all of
them. Each of our rows carries a mark in its user data (`0xA5 << 24 | slot << 16 | header CRC & 0xFFFF`, Apps
`0xA5FF0000`; stock rows hold 0..0x1D, the click path reads only those). The stock update runs at every open of the
list without rebuilding, so the hook compares the marks with the apps on NAND (headers, then the phone's order from
the loader package's `WP2ORDER` table, docs/app-order.md) and replaces our rows only when they differ: an install, a
remove, an update or a new order shows at the next open of the list. A child after the stock rows without our mark
leaves the list stock.

Stub 71 (up to 128 apps): a row per app no longer means an object per app. The hook makes at most 8 app rows
(`applist::POOL`) and the "Apps" row, places "Apps" and the stock rows below where the last app's row would be, and
moves each app row to the row the list scrolls to, with that app's icon read into the row's own image block, its title
and its mark (`applist::bind`, from a callback on the container's event 11; after a move it sends event 11 once more so
the fisheye sizes the moved row). The "Apps" row owns the state (the apps in list order, the rows, a RES block freed
with the row); its image's user data holds the block's address. A tap reads the app from the row's mark at the time
of the tap. With a row per app, 128 apps filled the 128 KiB LVGL heap: the list opened, but scrolling it to the end
failed an LVGL draw buffer (`UI-GUI realloc 466 failed (caller lv_mem_buf_get)`, then an LVGL assert and a reset), and
the icons (27.7 KiB of RES each) ran RES down to 1.34 MiB.

A tap on an app row sets `StubRam.launch = (slot + 1) | LAUNCH_BACK` and opens view `0x147`; the loader starts the
app at LAYOUT and, when it ends with code 0, pops the view stack through `model.view_pop` from a one-shot LVGL timer
(as on WP2), so the list comes back where it was. An app that ends with an error leaves the loader's menu on screen
with `Error <code>`. A loader before this change has no pop on the Watch 3 Pro: the app's last frame stays until a
right swipe.

Emulator (`wp3-stock` profile, stub 21, loader with `view_pop`, four apps: three with icons, one without): the rows
come first with their icons and titles; a tap on each of the first three rows starts that slot (`StubRam.running_slot`)
and a crown press ends it with `view_stack: jump 327 -> 18`, the list where it was; the crown (`r -80` = key 0x1E)
scrolls from our rows into the stock ones with the stock fisheye; "Apps" opens the loader menu and a right swipe comes
back; a remove, a new install and an ordered loader each show at the next open; the list opens 8 ms after the jump
with four apps (guest clock, order table read included); five guest minutes on the list and the face, no fault.

Grid style: unchanged, the "Apps" icon only. The grid's 30-pointer object array (`+0x16C`) is followed by the
container pointer, and both its place function `0x101C70EB` and its scroll handler read one pointer per child, so
more icons than free array slots (30 minus the entries shown, at most 3) cannot be added without replacing both.

### Watch 3 Pro (1.0.1.77): 24 app slots (stub 26)

The slot count is per model from stub 26 (`Model::app_slots`, `layout::StubRam::slots`, `docs/abi-1.4.md` "24 app
slots on the Watch 3 Pro"): 24 here, 16 on the Watch Pro 2. Measured against the rows build (stub 21, `f7de05c`):

| Budget | Stub 21 | Stub 26 | Limit | Confidence |
|---|---|---|---|---|
| WP3 stub (`wp3-stub.bin`) | `0x40C5` | `0x411D` (+88 B) | | high (build) |
| WP3 stub + view table in `app-wp3.bin` (from `0x102BD280`) | `0x4F4C` | `0x4FA4` | `0x5000` (`WP3_STUB_MAX`): `0x5C` B left | high (build) |
| WP2 stub (`wp2-stub.bin`) | 25 415 B | 25 439 B (+24) | `STUB_MAX` `0x9000` | high (build) |
| WP3 loader image | 57 500 B | 58 668 B (+1 168: 24 menu rows, the 24-name table and `ORDEREND`) | `LOADER_SIZE` 128 KiB | high (build) |
| WP2 loader image | 72 924 B | 72 924 B | 128 KiB | high (build) |
| `StubRam` | unchanged | unchanged: no per-slot array grows on this model (`push_at` stays the Watch Pro 2's 16, PUSH is NoApp here) | `0x1000` | high (layout tests) |
| Files per slot | `<d>.pkg`, `.dat`/`.new`, `.wgt`, `.psh`, `.tmp` | `G`..`K`, `N`..`P` for 16..23 (`layout::slot_name`; `L`, `M`, `S` are the loader, emoji and figOS's shell) | | high (tests) |
| /NAND: (`udisk`, FAT16, 2 KiB clusters, 32 243 712 data bytes per cmf.arnv.dev) | | worst case per slot ~340 KiB (64 + 128 KiB image + 128 KiB relocations + 16 trailer icons + `.dat` 4 KiB), 24 slots ~8 MiB; 24 real apps 1.1 MiB | 30.75 MiB | medium (arithmetic; the real watch's free space not measured) |

Stack: the WP3 stub's list hook keeps the installed apps (24 × 29 B) and the 24-name order (576 B) on the UI thread's
stack while it sorts; the order table is read in a RES block (`Scan<24>`, 600 B + 512 B chunk). The list holds 24 app
rows + Apps + the 27..30 stock rows, each app row a 96 px icon block (27.7 KiB of `ResFbHeap`), 0.66 MiB for 24.

The order: a 24-field `WP2ORDER` table followed by `ORDEREND`; the stub takes fields 16..23 only with that marker, so
an older loader's 16 fields (followed by code) stay 16 (`wp2_core::order::Scan`). The `/NAND2:` voice recording
volume (`res_f`) is not used.

Emulator (stock 1.0.1.77 with this stub, loader v6, 24 real apps, 1 160 505 B of packages), all 18 checks passed and
no fault in the UART log: the stub reports version 22, model 2, 24 slots; 24 distinct apps in slots 0..23 (the
automatic pick filled 16..23); the 17th and 24th rows of the stock list and of the Apps menu each opened slot 16 and
slot 23 and came back; the Apps row follows the 24th app; removing slot 20 left 23 and the 21st row then opened slot
21; a reboot kept the 23; a reversed 23-name order put slot 23 first and slot 6 on the 17th row (a 16-name reading
would put slot 0 there); after a second reboot the order held (first row slot 23, last row slot 0). The Watch Pro 2
e2e (then `tests/test_slots16_e2e.py`) still passed on stub 26: 16 slots, an upload to slot 16 is refused. Stub 29
gives the Watch Pro 2 24 slots too (`docs/abi-1.4.md`, "24 app slots on the Watch Pro 2"; `tests/test_slots24_e2e.py`).

Emulator hazard (not FMC code): after ~550..800 guest s with no BLE link the stock stack sends vendor HCI `0xFC8B`;
Netsim's rootcanal decodes it as Intel "DDC Config Write", fails its length check (`len >= 2 && offset + len + 1 <=
parameters.size()`) and netsimd aborts; the guest then logs `opcode 0xfc8b err: -11`, resets BT and asserts in
`zephyr/kernel/work.c:545` (kernel panic in `main`). Long UI-only runs keep a BLE query at least once a host minute.

### Watch 3 Pro (1.0.1.77): 128 app slots (stub 71, loader 15)

From stub 71 the Watch 3 Pro takes app slots `0..127` (`layout::SLOTS_MAX`, `docs/abi-1.4.md` "128 app slots on the
Watch 3 Pro"). The Watch Pro 2 stays at 24.

What sets 128: the slot masks. `menu::scan` and `owner::sweep` in the loader keep one bit per slot in a `u128`. 128 is
also where the file names stop fitting: `/NAND2:/wp2apps/127.pkg` is 23 bytes plus the NUL, the size of the 24-byte
path buffers. A fourth digit would need longer buffers and a wider mask.

What broke first at 128 was the LVGL heap. LVGL objects come from `ui_mem` type 1 ("UI-GUI"), a Zephyr `sys_heap` of
128 KiB on this watch (init `0x1019C7D4`: `sys_heap_init(0x380BF180, 0x3809F180, 0x20000)`; the Watch Pro 2's is
0x18000 B). It is separate from the RES heap that `HEAP_FREE` reports. When it runs out, LVGL gets NULL and stock code
faults or asserts, and the watch resets. Two lists made one object set per app:

- The loader's Apps menu (as first built) made every row at each start, even to launch one app from the
  stock list, so with 128 apps every tap on a stock-list row reset the watch (`UI-GUI alloc 108 failed (caller
  lv_obj_class_create_obj)`, then an MPU fault in `ui_service`). It also read every icon into RES at each start.
  Now it keeps 7 row objects (`menu::POOL`) and binds them to the rows in view as the list scrolls (`menu::window`,
  `menu::lv::scroll` from the loader's tick); a spacer at the last row's place keeps the scroll height. Icons are read
  from the package (`Ui.icon_at`) only for rows in view and freed when the row leaves. The test
  `window_holds_every_row_on_the_screen` checks that 7 rows cover every scroll position for 0 to 128 apps.
- The stub's rows in the stock list ("Watch 3 Pro (1.0.1.77): a row per app") made three objects and a 27.7 KiB icon
  per app. The list opened, but scrolling it to the end failed an LVGL draw buffer (`UI-GUI realloc 466 failed (caller
  lv_mem_buf_get)`, an LVGL assert, a reset), and the icons ran RES down to 1.34 MiB. Now it keeps 8 app rows
  (`applist::POOL`) and moves them the same way.

The Recorder: FMC hides the stock voice recorder (`FMC_KEEP = !(1 << 12)`), its row in the List and its icon in the
Grid. It holds RAM only while it records, so hiding it frees no heap at rest, and its `/NAND2:` voice volume (`res_f`)
was already unused. Its Grid place is what lets "Apps" stay the 30th icon with all three optional stock entries shown.

| Budget | 24 slots (stub 70) | 128 slots (stub 71) | Limit | Confidence |
|---|---|---|---|---|
| WP3 loader image (`loader-wp3.wp2app`) | | 97 528 B (7 pooled menu rows, 128-name order table, `ORDEREND`) | `LOADER_SIZE` 128 KiB | high (build) |
| WP3 stub (`wp3-stub.bin`) | | 43 940 B (8 pooled list rows) | `WP3_STUB_MAX` `0x20000` | high (build) |
| Order table | 24 fields, 576 B | 128 fields, 3 072 B, then `ORDEREND`; a 24-field table is still read whole | | high (tests) |
| Page views | `0x151..0x168` | `0x151..0x1D0` (`wp2apps firmware` adds 129 entries, 20 B each) | `WP3_STUB_AREA` (the stub and its copied tables); Ember's larger stub went 0x3C0 past `0x20000` | high (build) |
| `StubRam` | full | unchanged: `PUSH` clocks for slots 24..127 sit in a RES block (`Wp3Ram::push_top`, `PUSH_TOP_BYTES`) | `0x1000` | high (layout tests) |
| Files per slot | one character for 0..23 | two digits for 24..99, three for 100..127 (`layout::slot_name`) | 24-byte paths | high (tests) |
| Stock-list app rows | one per app | 8, whatever the number of apps | LVGL heap | high (emulator) |
| Apps-menu rows | one per app | 7, whatever the number of apps | LVGL heap | high (emulator, host test) |

Free memory, emulator, stock 1.0.1.77 with stub 71 and loader 15 (RES: `HEAP_FREE` at `0x3805CCE8`; LVGL: a walk of
the `sys_heap` chunks at `0x380BF180`, free bytes):

| Screen | 4 small apps (run 218): RES / LVGL | 128 small apps (run 219): RES / LVGL |
|---|---|---|
| Watch face | 2 473 148 / 90 828 | 2 472 836 / 90 868 |
| Stock list open | 4 850 628 / 104 324 | 4 739 124 / 101 152 |
| Stock list at its end | 4 850 628 / 104 288 | 4 739 124 / 101 252 |
| Apps menu open | 4 814 340 / 122 328 | 4 814 340 / 118 332 |
| Stock list after reboot 2 | 4 878 520 / 105 092 | 4 739 140 / 101 144 |
| Watch face at the end | 2 473 028 / 90 872 | 2 473 060 / 90 872 |

Small apps are `hello` packages (1 988 B, no icon; the list draws one). Before the pooled stock list, 128 apps left
1 402 524 B of RES with the list open (runs 183 and 184, small and real apps alike: the stub fell back to its small
drawn icon once RES ran short). The LVGL heap does not grow with the number of apps any more: its free space on the
stock list is within 3.2 KiB of the 4-app figure at 128. A 128-app run with real icons on stub 71 was not finished
(the emulator box was shared and slow); with the pooled rows only the 8 rows in view hold an icon, whatever the apps.

Emulator proof, 128 apps (run 219, `slots64.py`, 20 of 20 checks): the stub reports 71, the Watch 3 Pro and 128 slots; all 128 apps
install to slots 0..127, all distinct; rows 1, 65 and 128 of the stock list open their apps and come back; the Apps
row opens the loader menu; Apps-menu rows 1, 65 and 128 open their apps; slot 40 is removed and row 41 then opens slot 41; a reorder written into
the loader's order table (last slot first) puts slot 127 first and row 31 on name 31; two reboots keep the 127 apps and
their order; no fault in the UART log. The 4-app run (218) passes the same checks. The Apps menu's last row rests
under the title at the end of the crown (`PAD_BOTTOM`), where the driver taps it.

## Plan 2, task 7: app thread, time, crown and touch

Ghidra (`scripts/recon/decomp`) on `0x101BE1A2`, `0x10146060`, `0x10105C90`, `0x1019B2D8`, `0x1018B234`, the knob
functions below; disassembly of `0x101842A4`, `0x101BA1C8`, `0x101DB2A6`, `0x1019B7E0`, `0x100D5C90`. Probes:
`runs/e2e/task7-probe{1,2,3}.log`.

| Item | Value | Confidence |
|---|---|---|
| `os_thread_create(buf, size, entry, p1, p2, p3, prio, options, delay_ms)` | `0x101BE1A3` → `k_thread_create(buf, buf + 0x118, size − 0x118, …)`, delay `-1` = never, returns the thread; entry gets `(p1, p2, p3)` | high |
| `k_thread_abort(tid)` | **`0x10105C91`**: `z_thread_entry` (`0x101BA1C8`) calls it with `k_current_get()` (`0x1019B2CD`) after the entry returns; it unpends, aborts the timeout and unlinks the thread. `0x1019B2D8` is a bool "current thread is preemptible" check, not abort | high |
| Thread priorities | stock thread table `0x100003A0` (0x1C B: name, stack, `u16` size, `u8` prio at `+0xA`, p1..p3, entry): created at `-16`, then `k_thread_priority_set(+0xA)`. `ui_service` **3** (its loop `0x1018B234` runs the view messages, so view procs, LVGL timers and event callbacks), `lvglworkq` 2 (`k_work_queue_start` at `0x101842BC`), `bluetooth` 2, `media` 1, `gps_service` 4, `sensor_service` 5, `logsrv` 0xB, `vendor`/`ble_fate`/`wewear`/`wewear_ftp` 0xD. Apps ran at 4 here; task 9 moved them to 14 (below) | high |
| Time | `sys_clock_tick_get()` `0x1019B7E1` returns `u64` ticks; 1 tick = 1 ms (`os_sleep(ms)` hands ms to `k_sleep` unscaled; the shell `uptime` prints the same value as ms via `0x101DB2A6`) | high |
| Crown rotation | `view_key 0xFFFF006F/6E` reaches only list views. Any other view gets rotation only through an LVGL object registered as the display's knob object: `lv_obj_add_event_cb(obj, cb, 0x2D, …)` registers it (`0x10125A94` → `lv_disp_add_knob_obj` `0x10128C50`; also `lv_obj_add_flag` bit 30), and the object then gets event `0x2D` whose param points to the `i32` step. `lv_obj_del` unregisters it (`0x1012C644` → `0x10127D14`). The loader maps step > 0 to `+1`; `r 80` → `0x6F` (+1) in a list view, the sign of `0x2D` itself is not observed | high / sign low |
| Event callback filter | filter 0 (`LV_EVENT_ALL`) also delivers every draw event (`0x12`–`0x2C`) each frame and does not register the knob; the loader registers one callback per code (1 `PRESSED`, 8 `RELEASED`, `0x2D`) | high |
| Short tap | `PRESSED` at `(200, 140)` but `RELEASED` reports y = 103 for a 125 ms tap (correct after a 0.5 s hold): the menu starts the row that was pressed. Apps see `TOUCH_UP` with that point | high (emulator) |
| Button | unhandled `0x20000001` is ignored; unhandled `0x04000001` makes the stock jump back to the clock (`view_stack: jump 240 -> 16`). The loader handles `0x04000001` only while an app runs | high |
| `OPEN_VIEW(0x10, 0)` | jumps the view stack to the clock and deletes view 0xF0 (msg 4) | high |
| Block placement | opening 0xF0 deletes the face, and the loader (`0x380A9A38`) and app (`0x380A9678`) take the freed face region every time; a block allocated from outside while the face shows cannot move the loader. A block of `app_size` allocated with the menu open moves the app (`0x380A9758`) | high (emulator) |
| Screen-off after BLE | the panel blanks ~5.7 s after `Ble wake lock 0` (the install connection closing) although `keep_awake` set the timeout to `0xFFFFFFFF`; with the screen off no thread enters `os_mutex_lock` and `emu.call` hangs. `HelloTest.ready` waits for it and wakes the watch with the button | medium |

## Plan 2, task 9: stock popups, pause and thread priorities

Disassembly (capstone) of `k_thread_foreach` `0x10199430`, the shell `kernel threads` handler `0x100F137D`, the
thread switch-out hook `0x1004D6F0` and `set_autosleep_time` `0x10149420`; emulator probes
`runs/e2e/task9-probe{,2,3}.log`, `task9-hog-prio{4,14}.log`.

| Item | Value | Confidence |
|---|---|---|
| Thread list | `_kernel` `0x380445B0`, list head `+0x2C`, `k_thread`: next `+0x74`, name `+0x78`, `s8` prio `+0xE`, state `+0xD`, stack start and size `+0x9C`, `u64` run time `+0xC0`. The switch-out hook prints `Thread %p %s run time %d ms` for a run over 10 ms at prio ≤ 14 | high |
| Priority map (emulator, after boot) | cooperative: `displayworkq` −12, `BT HCI RX` −10, `BT TX` −9, `BT RX` −8, `prd_tsk_workq` −2, `dspworkq` −2, `sysworkq` −1. Preemptive: `main` 0, `media` 1, `BT MONITOR` 1, `bluetooth` 2, `lvglworkq` 2, a work queue 2, `ui_service` 3, `gps_service` 4, `diskio_cache` 4, `sensor_service` 5, `res_preload` 5, work queues 6, 7, 8, `userworkq` 8, `launcher` 10, `logsrv` 11, `wewear_read` 12, `tcomp_workq` 12, `vendor`, `vendor_read`, `ble_fate`, `fate_read`, `wewear`, `wewear_ftp`, `wewear_ftp_read` and a work queue 13, `standby` 14, `actlog` 14, `shell_uart` 14, `idle 00` 15 | high |
| App priority | `idle` is 15, so `CONFIG_NUM_PREEMPT_PRIORITIES` = 15 and 14 is the lowest priority `k_thread_create` accepts for another thread. Apps run at **14**, equal to `standby`, `actlog` and `shell_uart`. With `motor-hog` spinning: at 4, `wp2apps list` failed after 7.3 s (the vendor/wewear threads at 13 starve); at 14 it answered in 1.5 s, and `standby` still ran (the panel blanked after the BLE disconnect and closed the view, which it did not at 4) | high (emulator) |
| Charge popup | `p 4000 1 60` (charger in) → `msgbox_cache popup … mid:262` → `set_popup_msgbox id:0 - 262, flag:1`: `*(u8*)0x3800FAF4 = 1`, `*(u16*)0x3800FAF6 = 262`; `set_autosleep_time:10000`; the stock buzzes the motor itself (`980 ‰`, 30 Hz, 300 ms). No table lookup or `call` needed | high |
| View under the popup | `view 240 focus 0` → popup view 62 created and painted → `view 240 defocused`, `pause draw`; `view 62 focused`. The `----->view:N ev:[…]` lines come from stock procs, so they do not show what the stub proc receives; the loader treats msg 8/7 and the flag byte the same (`overlay()`). Over the face the popup's `view_cache: shrink` deleted cached views 209/210; over view 240 it deleted nothing (`call shrink 0) ret:0, -3`). The stub proc does get msg 8 on open and msg 7 on close (`StubRam.trace` `0x800F0`, `0x700F0`; fix-final probe, PauseTest) | high |
| Knob sign | `r 80` gives a negative `0x2D` step: the loader sends `CROWN` −1 (vibration-lab Pattern Tick → Long), the opposite of `view_key 0x6F` (+1) in list views | high (emulator) |
| Closing | the button: view 62 gets `0x20000001` and `0x04000001`, `msgbox_cache close` → `set_close_msgbox … flag:0` (byte back to 0) → view 62 deleted → `view 240 focus 1`, `resume draw` (~30 ms). Unplugging (`p 4000 0 60`) also closes it, but sets `set_autosleep_time:5000`; the panel blanks 5 s later and the watch enters S1…S3BT, which stops the emulator (unimplemented read `0x40010000`). `set_autosleep_time` only stores the value (`*ptr = s · 1000`), the armed timer keeps it, so `keep_awake` after the close does not help. The harness closes with the button and leaves the charger in (`dc5v in, wake lock!`) | high |

## Plan 2, final fixes: overlays, swipe back, PWM driver

Probes `runs/e2e/fixfinal-probe{,2}.log`; Ghidra on `0x1012197C`, `0x101214AC`, `0x1012163C`, `0x1014C818`; a
`BL` scan for callers of `0x100D5E34` and `0x100D6460`.

| Item | Value | Confidence |
|---|---|---|
| Msgbox calls | `msgbox_cache_popup(mid, udata)` **`0x100D5E35`**; `0x100D6461 (mid, bsync)` is **close** (`msgbox_cache close … mid:%u, bsync:%u`), not popup. Both are safe to call from any thread through `emu.call` | high |
| Notifications and calls | every stock overlay is a msgbox in `notify_view` (view 62) and sets `0x3800FAF4`: message notifications are mid **252** (`todo_list_msgbox_handler`), the incoming call is mid **246** (`btcall`, `BTCALL_MSGBOX_ID`). Mid 252 without stock message data fails its layout (`ev:25 err:-5`) and closes within 3 ms, so the e2e uses the call box: it opens without data, ignores the button (`btcall_msgbox_key`) and is closed with `0x100D6461(246, 0)`. A real phone notification (ANCS or the wewear app protocol) is not reproduced: its BLE opcode and payload were not found in the time box | high / BLE path not found |
| Swipe back | a right swipe in view 240 arrives as key `0xFFFF0071`; unhandled, the stock pops the view stack (see "Back navigation" below): opened with `OPEN_VIEW` from the clock that is `jump 240 -> 16`. A btcall/msgbox close holds `gesture lock` for a few seconds |
| PWM driver | `pin_set_cycles` `0x1012197D` logs through the Zephyr log core (`0x1014C818`) and selects the pin (`0x1012163C`) before it raises `BASEPRI` to `0x20` for the register writes; `off` `0x101214AD` writes the control word and logs. No `k_mutex`/`k_sem` seen in these, but the log path is not proven non-blocking, so the loader does not call the driver under `BASEPRI`. Each `pin_set_cycles` first writes control `0` and then enables: `motor.log` shows a `0` line before every re-set in the same ms | medium / log path |
| Tap vs drag | LVGL 8.3 sends `CLICKED` only when no object scrolled during the press. The loader menu (LVGL objects since the menu rebuild) keeps its list always scrollable (bottom padding lets the last row rise to the title), so a drag over a row scrolls and launches nothing; a short tap whose release point is off (y 140 → 103) still clicks the pressed row (`PRESS_LOCK`) | high (emulator probe `runs/menu-lvgl/probe.log`) |

ABI 2 note (final review M7): `wp2_core::events::Queue::clear` moves `head` to `tail` with a plain store while `pop`
CASes `head`; a consumer preempted for ≥ 2 clears plus 14 pushes can see `head` back at its old value and pass the
CAS (ABA). Unreachable in ABI 1 (`clear` only on launch and pause); an ABI 2 queue should carry a generation
counter in `head`.

## Back navigation: view stack and the back swipe

Ghidra (`scripts/recon/decomp`) on `range:0x10189140-0x10189A00`, `callers:0x101897fc`, `callers:0x101896b8`;
emulator probe with gdb breakpoints on the five stack functions (`runs/back/probe1.log`).

| Item | Value | Confidence |
|---|---|---|
| View stack | array of 10 entries × 0x10 B `{u32 presenter, u32 group, u32 arg, u16 view_id, u16}` at the literal in `0x10189444`, `u8` count at `+0xA0`, bit 0 of `+0xA1` = initialised; mutex `0x101BE218`/`0x10189148`; `0x101891F8 (from, to)` does the transition (deletes/defocuses `from`, opens `to`) and logs `view_stack: jump <from> -> <to> (res=…)` for every kind of move | high |
| Calls | push **`0x101898BC (id, arg)`** (`OPEN_VIEW`, `0x10189398(entry, 1)`), **pop `0x101897FC ()`** (count ≥ 2: top → top − 1), jump-to `0x101896B8 (id, presenter, arg)` (pops to `id` if it is in the stack, else pushes), reset `0x101895A0 (presenter, id, …)` (stack = one entry), remove `0x10189638 (n)`, depth `0x1018949C`, top id `0x101894A8` | high |
| Launcher key handler | **`0x1005DB08 (view_id, key)`** gets every key no view handled (byte `+4` of the view's key message left 0). Right swipe: `(key & 0xFFFF) == 0x71` and view not in `100..105` → `0x101D7358()`, **pop**. Button `0x04000001`: depth 1 → clock or app list (`0x1005E834` from the clock); deeper → `0x1005DAAC`, reset to the clock (`jump N -> 16`). Crown rotation `0x1E/0x1F` keys and two configurable side-key shortcuts are handled here too | high |
| Stock apps | no own back code: a stock app opened from the app list is `[16, 18, app]`; its swipe falls through to the launcher and pops to 18 (`jump 106 -> 18`, Exercise, from `0x1005DD83`); the crown press resets to the clock (`jump 106 -> 16`, via `0x101AD159`) | high (emulator) |
| View 0xF0 | the "Custom Apps" row pushes 240 the same way (`[16, 18, 240]`), so the stock already treats the menu like a stock app: swipe → `jump 240 -> 18`, the list is rebuilt with its saved scroll ("Custom Apps" back at the top, `runs/back/probe-menu-swipe.ppm`); button → `jump 240 -> 16` | high (emulator) |
| Running app (before the fix) | the loader left `0x71` unhandled, so a swipe in an app popped 240 straight to the app list: the app thread was aborted by the view delete (no `BUTTON`, no save) and the menu was skipped | high (emulator) |
| Fix (loader only) | `map_key` maps any key with low half `0x71` to `BUTTON` while an app runs and marks it handled, so the launcher never sees it: the app gets `BUTTON`, the 1 s escape stops it if it does not return, the menu shows. In the menu the key stays unhandled (stock pop to the list). The stub is unchanged | high (emulator) |

## Hardware: caches and MPU

Ghidra (`scripts/recon/decomp`) on `0x10142C80`, `0x100F0084`, `0x101BEE00`, `0x101BEE52`, `0x10199CC8`,
`0x100F6708`, `0x100F67CC` and callers; capstone on `0x100F0072…0x100F00F4`, `0x100F6804`, `0x101053C0`,
`0x10105534…0x10105C88`; a literal scan for `0xE000EF50…0xE000EF7C`, `0xE000ED14`, `0xE000ED9x`; a scan for
`BL` to the functions below and for `MSR CONTROL`.

| Item | Value | Confidence |
|---|---|---|
| Core caches | none used. No literal in `0xE000EF50…0xE000EF7C` (ICIALLU, DCIMVAC, DCISW, DCCMVAC, DCCIMVAC), and the one `0xE000ED14` literal (`0x10105418`) is the `SHPR` base of `NVIC_SetPriority` (`0x101053E4`, `[0xE000ED14 + (irq & 0xF)]` for irq < 0), not a CCR write. The Cortex-M33 has no architectural L1 cache; Zephyr is built without cache support | high |
| PSRAM cache | the vendor SPI1 cache in front of PSRAM. Ops register `0x40018004` (bit 0 start/busy, bit 1 range, bit 3 invalidate, bit 4 write back; `0x1F` with bit 2 is the write-buffer flush), range `0x40018008` start / `0x4001800C` last byte, both CPU addresses. Driver `0x100F0084 (op, addr, size)`, no-op for `addr` outside `0x34000000…0x3FFFFFFF`: op 1 write back range (`0x13`), 2 invalidate range (`0x0B`), 3 write-buffer flush (`0x1F`), 4 write back all (`0x11`), 5 invalidate all (`0x09`), 6 write back + invalidate range (`0x1B`), 7 same for all (`0x19`); range ops and 3, 5 busy-wait on bit 0 (`0x100F0074`) | high (code), bit names medium |
| Mappings | `0x38…` is write-back cached: `0x101BEE00 (addr, size)` does op 3 + op 1 for `0x38000000…0x3BFFFFFF` and only op 3 for `0x34…`/`0x3C…` (write-through and uncached). This matches the alias table above | high |
| Stock routine used | **`0x101BEE52 (addr, size)`**: under the k_mutex `0x380040D0` (`0x10101BDC` → `k_mutex_lock` `0x10199CC8`, asserts when called from an ISR) it runs op 3 then op 6 for `0x34000000…0x3BFFFFFF`, op 3 alone for `0x3C…`, returns 0. Stock calls it from UI and GPU paths on PSRAM buffers before DMA (`0x100FFA70`, `0x10142574`, `0x1018898C`, `0x101CD670`) | high |
| `lv_gpu_acts_flush_dcache` (`0x10142C80`) | only widens a dirty-range record and forwards; no cache operation | high |
| Loader/app load | `wp2_core::load::load` calls `0x101BEE52(block, image_size)` after relocation and CRC, with `dsb` before and `dsb; isb` after. The stub loads the loader through it, the loader loads apps through it. Callers run in the UI thread, never in an ISR or under `BASEPRI` | decision |
| MPU setup | boot `0x100F6804` (prints `arm mpu init`) and PM resume `0x101BAC78` call `0x100F67CC`, which sets three regions through `0x100F6708 (idx, base, size, type)`. The first region enables the MPU: `MAIR0 = 0x44444444`, `MPU_CTRL = 5` (ENABLE + PRIVDEFENA). `RBAR = base | attr`, `RLAR = (base + size − 0x20) | 1`; attr `0x1F` type 0 (RO, XN), `0x1A` type 1 (RW), `0x1E` type 2 (RO, executable) | high |
| MPU regions | 0: `0x00000000…0x0000FFFF` RO exec; 1: `0x10000000…0x10FFFFFF` RO exec (NOR XIP); 2: `0x38000000…0x38000A77` RO exec. None is XN and none covers `ResFbHeap` `0x380A9340…0x3871EEC0`; that range falls to the privileged default map (SRAM region, executable). Other regions come only from the debug shell `mpu_set` (`0x100F3F7E`) | high |
| Thread privilege | all threads privileged: the only `MSR CONTROL` writes (`0x10105544`, `0x101055E0`, `0x10105C80`, `0x10253642`) clear FPCA or set SPSEL, never nPRIV; no userspace syscall strings | high |

Unverified on hardware: whether the SPI1 cache serves instruction fetches from `0x38…` through the same lines as
data (if it does, the write back alone would be enough; the invalidate costs only refills). The emulator does
not model the controller (stock calls it during normal drawing, so its writes are accepted there).

## ABI 1.1: host channel, time, battery, wake lock, sensors

Ghidra (`scripts/recon/decomp`) on the functions below, capstone on `0x100CBF84`, `0x100D343C`, `0x10147748`; the
ux2sys property table `0x101F4274` dumped (0x91 entries `{set, get, u16 size}`); emulator probes
`runs/api/probe{1,2,3}.py` and `tests/test_api_e2e.py`. Design and API: `docs/abi-1.1.md`.

| Item | Value | Confidence |
|---|---|---|
| BLE dispatch thread | `wewear_read` (prio 12, 12 KiB stack, created by `wewear` `0x100CC150`): loop `0x100CBF84` reads an 11 B header with the stream read `0x10147748` and calls `0x100D343C`; it calls `os_sleep(10)` (`0x100CBFC8`) only while the stream is not connected. Context `*0x3801A658`: `+0` the thread, byte `+4` bit 0 connected, `+0x18` the stream | high |
| Stream read | `0x10147748` blocks while connected: the stream's own read (`+0x50` ops `+8`) waits; its 50 ms semaphore loop (`0x10147786`) is not reached in the emulator. A hook in either place ran about once per 5 s | high (emulator) |
| Stream write | send `0x100CC2D4` → `0x10147890`: waits up to 21 × 50 ms for room, writes all or nothing; free space `0x101CE411(stream)`, negative when closed | high |
| Crypto buffers | encrypt `0x100CCB34` / decrypt `0x100CCC0C` use static buffers and the AES engine, so all stub frames go out from `wewear_read` | high |
| Opcodes | `c1 == 0xFFFF`, `c2 > 0x908B` → `default` (`0x100D34AC bhi`): `0x90A0..0x90A7` reach only the stub | high |
| "Paired" popup | every bind (`0x8047` + `0x8049`) opens msgbox 270, then 267 ("Paired", `reset_work dur:1 sec`) which stays until a key closes it; its delete handler runs `launcher ui_enter clock view` (jump to the clock, view 0xF0 deleted). Reusing the session key without a bind shows nothing | high (emulator) |
| Charge popup | on the charger, msgbox 262 opens again at every screen wake | high (emulator) |
| RTC | `0x100C14B4(struct rtc_time *)` calls the RTC driver (`*0x2FFB44A0`, api `+8` → `+8`), then year + 1900, month + 1: `{u8 sec, min, hour, mday, mon, wday, u16 year, u16 ms}`; holds local time (log `rtc_time_d/_t`). `0x100C1488` = RTC as epoch minus zone | high |
| Zone | `0x100C1458` → `s8 h · 3600 + s8 m · 60` from `0x2FFB449C` (`gSysTimeZone`); set by the phone time sync (`0x100D2A0C`). Emulator fixture: 86,400 (24 h, never synced) | high |
| Battery | power supply props through `0x101CE6FC` (prop 3 capacity), `0x101CE702` (prop 0 status: 3 charging, 4 full, 2 discharging), `0x101CE70E` (prop 4 DC5V); ux2sys `0x0A` (3 B: percent, status code, low flag) adds low-battery bookkeeping, `0x0B` = DC5V > 0 | high |
| Wake locks | `0x101B59A8(id)` sets bit `id` in the words at `0x38007708 + 0x40 + 4 · (id / 32)` and takes the full wake lock on the first one; `0x100C1858(id)` clears it, the last one calls `sys_wake_unlock` (restarts the auto-sleep time). `0x100C1738` (AT `SETWAKELOCK 0`) then blanks at once when the timeout ran out. Ids are view ids (`0x1C`, `0x43`, `0x63`, `0x6B`, `0xF6` …) plus `0x113`, `0x11F` (AT), `0x123`; `0xF0` is unused | high |
| ux2sys properties | get `0x100E082C(prop, out)` and set `0x100E08B8(prop, in, size)` assert (and reset) on an id > `0x9E` or a NULL handler. `0x06`/`0x07` screen-on and active time (`0x07` → `set_autosleep_time`), `0x08` temporary active time, `0x0C` BT connected, `0x2B` g-sensor sample, `0x62` GPS info, `0x63` GPS mode, `0x02` HR mode | medium |
| Accelerometer | property `0x2B` copies 24 B from `0x3800C9C8`; it runs from boot on ("Motion" below) | high (emulator) |

## Screen-off and the app view

Ghidra and capstone on the launcher's message handler (`0x1005DE00…0x1005E290`, literals at `0x1005E4D8…`),
`0x100677C0`, `0x10067828`, `0x100E082C`; emulator probes with a BLE session holding the guest in S1
(`tests/test_back_e2e.py`, `ScreenOffTest`).

| Item | Value | Confidence |
|---|---|---|
| Early-suspend | the launcher sends message `0x82` to the top view (`0x101D72CE(top, 0x82, 0)`, top from `0x101894A8`), then reads ux2sys property `0x6E`; non-zero → "AOD enter" `0x100677C0`: opens overlay `0x113` (`0x100D5E34`) over the current view. No view is deleted | high (static) |
| AOD overlay = msgbox | AOD enter calls `0x101B9EEE(0x113, 0)` → `0x100D5E34` = `msgbox_cache_popup`, the same path as the charge popup (mid 262): the AOD overlay is stock msgbox `0x113` and sets the popup flags `0x3800FAF4` (bit 0 → id at `+2`, bit 1 → id at `+4`, `set_popup_msgbox` `0x100D6EB0`, base `0x3800FAC0`). AOD exit is `0x101B9EF6(0x113, 0)` → `0x100D6460` (close msgbox). A loader that pauses on any popup flag pauses the app on every AOD | high (static); calling AOD enter in the emulator was not reached (the ui thread takes no lock while dark) |
| Late-resume | "AOD exit" `0x10067828` closes overlay `0x113`; if the view stack is empty (`0x1018949C` = 0) it resets to the clock (`0x1005DAAC`), else it sends `0x83` to the top view. The stack `[16, 18, 240]` stays | high (static) |
| Suspend / resume | only set the launcher's state bits (`+0x1E` bits 0–1) and log | high (static) |
| Wake key | the press that wakes the panel is dropped by the stock (`drop key workup`), the app gets no `BUTTON` | high (emulator, S1) |
| App across blank | with a BLE session (S1): `display blanking on` → `Exit S1` → `blanking off`; the app keeps running, view 240 focused, an LVGL app's screen is back (`runs/wake-probe/lv-demo-woken.png`); a motor buzz started while dark fires | high (emulator) |
| Not modelled | deep sleep (S2/S3BT) stops the emulator ("Guest hit a fatal or unsupported path"); forcing the AOD branch (`r4 = 1` at `0x1005E120`) does too. Both need a hardware check | — |
| Earlier note | "the stock closes the app view on auto-sleep" (`docs/herdr-agents.md`, `docs/app-guide.md`, 2026-11-11) came from emulator runs; no stock path that deletes view 240 on blank was found | medium |

## Music tile (sport1_view)

Ghidra on `0x10076F00..0x1007A400` (`sport1_view`, id `0x64`, desc `0x101ED554`: data `0x504` B, scene
`0x6880AE34`, layout `0x10079148`, paint `0x10078B2C`, preload `0x10078044`).

| Item | Value | Confidence |
|---|---|---|
| Tiles | `lv_tileview` with tiles (0,0) dir 2, (1,0) dir 3, (2,0) dir 1; it opens on (1,0). Music is (2,0) | high |
| Scene resources | `SCENE_OPEN 0x10184804(scene id, &{id, node, res}, "/NAND:A/bt_watch.sty" 0x10203EA6, "/NAND:A/bt_watch.res" 0x10203E91, lang 0x100DFB88())` (refcounted, as popups open theirs); close `0x101D7714(&scene)`; images `0x101848D4(&scene, ids, lv_img_dsc_t[n], 0, n)`, free `0x101D775A(dsc, n)`; texts `0x10184A5C(&scene, ids, {char *, u32}[n], n)`, free `0x101D777A(texts, n)` | high (emulator) |
| Ids | 22 images at `0x101ED460` (6 pause, 7 previous, 8 next, 9 volume, 10 play, 12 grey play), 3 page dots at `0x101ED4F0`, 22 texts at `0x101ED4FC` (14 "No music") | high (emulator) |
| Objects | `simple_img` (`0x1005A014`/`0x1005A02C`) play `TOP_MID 0,173`; previous `align_to(play, OUT_LEFT_MID, -32, 0)`; next `OUT_RIGHT_MID, 32, 0`; volume `BOTTOM_MID 0,-44`, all clickable; labels 266 px × one line, `SCROLL_CIRCULAR`, title `TOP_MID 0,44` sans32 anim speed 20, artist `align_to(title, OUT_BOTTOM_MID, 0, 12)` sans32 colour `0x9492`, "No music" `TOP_MID 0,44` font32M; page dots image `TOP_MID 0,440` | high |
| Fonts | opened by `0x100DF9A0(lv_font_t *, path)`: `lvgl_bitmap_font_open` plus per file: font32M and font28M line height +6, font32R and font24M +4, `/NAND:C/sans32.font` gets the emoji28 fallback; `LVGL_BITMAP_FONT_CLOSE` frees the fallback | high |
| Paint (`0x101AF03C`) | `0x4C` set: title/artist from `0x4F`, play image pause (`0x4D` set) or play, "No music" hidden; else title/artist hidden, "No music" shown, grey play | high |
| Taps | previous/next send `0x4E` 3/4, play `0x4E` 1 or 2 by its own flag, only with `0x31` and `0x4C` set; else a "connect the phone" popup; volume opens a volume popup (`0x50`) | high (static) |
| Volume popup (`0x100786DC`) | once, on the view's root: `lv_obj` 466 × 466, bg black opa 255, `CENTER`, no `GESTURE_BUBBLE`; `lv_img` images 15 (volume 0) / 16 at `TOP_LEFT 173,45` (the whole pill with its + and − icons); `lv_slider` 12 × 148 `CENTER`, `BG_IMG_SRC` (`0x28`) image 17, indicator (`0x20000`) image 18, range 0..max, value current, not clickable; two `lv_btn` 120 × 96 (flag `CHECKABLE`) `TOP_MID 0,45` / `BOTTOM_MID 0,-45`, CLICKED → `0x100772EC(5 / 6)` = `0x4E` volume up / down; on the overlay `0x2D` (knob) and `0x0C` (gesture) callbacks, clickable, no `SCROLLABLE`; then `0x10182238(0)`, `0x1E` on close. Shown again if hidden | high (static, emulator frame) |
| Volume (`0x50`, 2 B) | `{max, current}`; the popup shows current (0 when max is 0) | high (static) |
| Popup crown (`0x10078FE4`) | counts knob events per direction, six make one `0x4E` 5 (step > 0) or 6, with `0x26 {8}` (vibrate) first while current < max (up) or > 0 (down) | high (static) |
| Popup close (`0x101AEFF8`) | gesture dir 2 (right): hide the overlay, `lv_indev_wait_release`, `0x10182238(0x1E)`. The paint refreshes icon and slider once a second while it shows | high (static) |
| Emulator | images 17/18 are `TRUE_COLOR_ALPHA` (cf 5); drawing them stops the emulator ("fatal or unsupported path") for the stock popup too. With cf 4 in their descriptors both draw | high (emulator) |
| Centred text | the labels draw centred, inherited (no `text_align` on them); the loader sets it on its container | high (emulator) |

## Return to watch face

Capstone on `0x1005D968`, `0x100C27CC…0x100C28D0`, the launcher message handler (`0x1005DEDE`, `0x1005E128`,
`0x1005E1B0`) and the settings view `return_watch_view` (`0x100BF66C`); emulator: `tests/test_back_e2e.py`,
`ScreenOffTest.test_app_survives_return_to_face`.

| Item | Value | Confidence |
|---|---|---|
| Setting | ux2sys **`0x9C`**, seconds: 30, 120 or 1800 (the three rows of `return_watch_view`) | high (static) |
| State | `jx_return` struct **`0x38019B10`**: `+0` callback, `+4` mutex, `+0x18` timeout ms, `+0x1C` suspend time. Launcher init `0x100C27CC(0x1005D969)` sets the callback | high (static, emulator) |
| Early-suspend | after `0x82` to the top view: `0x100C2808` logs `suspend`, stores the time (`0x100F96C0`, ms, the log clock) and `0x9C` × 1000 | high (emulator) |
| Late-resume | first `0x100C286C` (`resume, <t> - <elapsed>`): elapsed ≥ timeout and callback ≠ 0 → callback; then AOD exit and `0x83` | high (emulator) |
| Callback | `0x1005D968` (`jx_return_user_handle`): stays for 16 top views (table `0x101EAED8`: the sport views `0x64…0x69`, `0x6B`, and `3`, `0xF`, `0x63`, `0x88`, `0x1C`, `0x51`, `0x52`, `0x9F`, `0xA9`), for music `0x90` while it plays, or under a message box; else `return clock, stack_num:%u` and a jump to the clock (`0x101AD140(…, 0x10, 1)`), which deletes view 240 | high (emulator) |
| Why only with heart rate | in deep sleep the time of `0x100F96C0` does not advance (assumed: a counter that stops with the main clock), so before heart rate the elapsed time stayed below 30 s and apps survived long waits. The measurement takes a system wake lock (`wake_lock: 0 3`), the watch stays in light sleep, the elapsed time counts and the next wake closes the app. With the screen held on (rest) there is no suspend at all | medium (hardware symptom, not measured) |
| Loader | while an app runs the loader writes 0 to the callback and `0x1005D969` back otherwise and on view delete; the menu (view 240 without an app) returns as before | high (emulator) |

Emulator: with the panel dark under a BLE session (S1) the earlier 90 s probe did not return (the paired NOR's
`0x9C` value was not read; 120 or 1800 s would explain it); with `+0x18` set to 1000 ms after the blank the old loader went `return clock, stack_num:3`,
`jump 240 -> 16`; the new loader keeps view 240 and the app.

## Screen wake

Capstone on the launcher's message handler (jump table `ldr.w pc, [r2, r3, lsl #2]` at `0x1005DF9E`, entries from
`0x1005DFA4` for messages 4..0x29), `0x10067828`, `0x100678D0…0x10067910` and `0x100C286C`; a whole-image scan for
`bl` to each candidate. For stub 13 (a type 5 face widget that opts in plays its first clip again on every wake,
`wfproc.rs`).

| Item | Value | Confidence |
|---|---|---|
| Messages | entry `0x27` → `0x1005E0F7` is early-suspend (state bits, `0x82` to the top view, AOD enter `0x100677C0` when `0x6E` ≠ 0, then the suspend time `0x100C2808`); entry `0x28` → `0x1005E1B1` is late-resume. Both on the UI thread (the launcher's own handler, which sends view messages) | high (static) |
| Late-resume body | `0x1005E1B0 bl 0x100C286C` (return-to-face check), `0x1005E1B4 bl 0x10067828` (AOD exit: closes `0x113` only if launcher bit `+0x1D` bit 0 is set), `0x1018949C` stack count (0 → clock `0x1005DAAC`), then `0x83` to the top view. No branch before the first two calls: every wake runs them, with AOD or without | high (static); the order `0x100C286C` then AOD exit was seen in the emulator ("Return to watch face") |
| **Hook: `bl 0x100C286C` at `0x1005E1B0`** | the only `bl` to `0x100C286C` in app.bin, and the first thing late-resume does. `0x100C286C` takes no argument (its `push {r0, r1, r2, …}` only makes stack room) and the next call reads no register, so a hook that calls it and returns keeps the stock path. Stub header version 4, `wp2_wake`: calls the stock, counts `StubRam::wakes`, no LVGL | high (static, emulator: `tests/test_wakeclip_e2e.py`) |
| Rejected: `bl 0x10067828` at `0x1005E1B4` | AOD exit has a second caller, `0x1006790C`, in the AOD overlay's own code (after a `0x113` wait loop): a hook there could count an AOD close that is not a wake | high (static) |
| Rejected: `0x83` to the top view | sent with the shared `0x101D72CE(view, msg, arg)`; the face view's own proc would have to be hooked for it, and a face under a message box (charge popup) is not the top view | medium |
| Return to the clock | when the return-to-face callback runs from `0x100C286C` the face is laid out again, so its widgets start at clip 0 anyway; the count changes too, which is harmless | high (static) |
| Face flag | the parser `0x100DB1B4` copies the `0x5C` payload's u16 +0 (type), u16 +2, the i16s +4..+0x13 and the u8 +0x14 into the item (+0x14 lands at the widget record's +0x18); +0x15..+0x18 are not kept. +0x14 is DataPulse's panel and 0 in the stock Briqbot; the parser itself only treats 0x41 specially (an image group by language). Stub 13 takes +0x14 = 1 as the type 5 opt-in. The face's header word 0 is the CRC32 (init `0xFFFFFFFF`, no final xor) of header bytes 4..36 and the tag section, so a changed byte needs it again (head and tail copy) | high (static); the opt-in: emulator |
| Not modelled | the emulator has no AOD (see "Screen-off and the app view"); the AOD branch of late-resume (`+0x1D` bit 0 set) needs the watch. Without AOD the emulator runs the same `0x28` path under a BLE session (S1) | — |

## Project 2: the stub's own channel key K

- `AT GETSECRET` is handled by `0x100E9DD0`: `0x1010E215("APP_SECRET", buf, 32)` reads the pairing secret from NVRAM
  (32 ASCII hex chars) and prints it with `GETSECRET:%s,OK`. `0x1010E215(name, buf, len)` is the NVRAM read; it
  takes the NVRAM lock (`0x1010D81C(-1, -1)`, released by `0x1010D810`) and tries two stores (`0x38001B50`, then
  `0x38001B18`). Returns the bytes read or < 0. Safe from any thread.
- The stub's `K` is that secret as 16 bytes. Frames under `K` are tried only after the stock decrypt rejects them
  (the stock logs `check_extra_data fault`, harmless). Proof: `tests/test_chan_key_e2e.py` (a `K` host with no
  bind, a stock host and a `K` host on one link, install under `K`; no popup).
- The loader 1.3 on the watch lets an app `send` only while `session_word() == host_key` (`fw/wp2-loader/src/svc.rs`).
  So under `K` the stub also stores the stock session word in `host_key`: a `K` host counts as listening while
  the stock session next to it stays the same. A watch that was never bound since its last factory reset has a
  zero session word and app messages to a `K` host fail with `-107` (any watch paired with Nothing X is bound).
- On a shared link every host sees every notification: a host must skip frames and `EVENT`s its key cannot open
  (`link.Session.request`, `channel.recv`).

## Heart rate

Ghidra (`scripts/recon/decomp`) and capstone on the functions below, the ux2sys table `0x101F4274` and the view
table; emulator probe `scripts/recon/hr_probe.py` (frames in `runs/hr/`, not tracked). The emulator has no PPG
model, so every reading here is a synthetic value written with gdb. API built on this: `docs/abi-1.4.md`, "Heart
rate". Heart-rate values are personal data: never log, commit or report a real one.
Background periods, day records, stress, SpO2, sleep and activity: `docs/recon-health.md`.

| Item | Value | Confidence |
|---|---|---|
| Reading | **u8 `0x3804B310`**, bpm, 0 = none. Getter `0x100E2364`, setter `0x100E2358`. The only non-zero writer is `hr_callback` `0x100E2EE8` (pointer at `0x100E233C`), type 5 at `0x100E3308`: `bpm = *(u32 *)(data + 4)`, a zero is skipped, else `strb` at `0x100E337A`; the same branch updates the day statistics (`0x380077F8 + 0x43B8…`, per-30-min array) and the HR alarm check. Zero writers: heart view layout `0x100704D4`, breath view `0x1008AC54`, `0x1006F20C` ("heart senor mode set") | high (emulator) |
| On the wrist | **u8 `0x3804B30C`**, non-zero = worn (ux2sys `0x13`, getter `0x100E2C30` logs on every call). 1 in the emulator. Not worn: the heart view's 2 s timer `0x10070984` opens `heart_warn_view` (`0x15`), the workout screen shows `--` | high (code), not-worn path not run |
| Owner | **u8 `0x3804B30F`**: 1 = property 2 (heart view, now apps), 2 = a stock workout (`0x100E2340(2)` in `0x100C9434`), 0 = none. `hr_callback` branches on 2 (`0x100E331C`) | high (emulator) |
| On / off | ux2sys property **`0x02`** "change_hr_mode" (u32), setter `0x100E2370`; the stock heart view calls it through the synchronous `0x100E07B8(prop, *in)`. 1: owner 1, `0x101964C8(5, 0)` (log `jxen_algo_req id:5`) → `0x10196460(4, 5, 0, 0)` posts message `0x23`; 0: owner 0, `0x10196510(5, 0)` → `(5, 5, …)`. It also sets the u16s `0x3800263A`, `0x3800263C` to `0xFFFF` (purpose unknown) | high (emulator) |
| Request count | the message handler counts requests per algorithm: enable `0x100CB160`, disable `0x100CB2A8`, **i8 `0x38048D16 + id`** (id 5 = HEARTRATE) plus per-consumer counters (table `0x101F33B4`, 19 × 28 B, entry 8 for id 5). The sensor runs while the count is above 0. Every start needs exactly one stop: a first loader draft that asked again every 10 s left the count at 1 after the app's exit and the driver kept measuring (UART `jxdis_algo_ret 5) 1 -> 0`, no `VC9202 Stop`) | high (emulator) |
| Driver | VC9202: start `0x10104E66`, stop `0x10104F5C`, one flag per work mode, printed `m<mode> h s a t`. HR is mode 0 (flag `h`); the stop of a mode drops its flag and picks the next one still set. Mode 3 (`a`) is on from boot in the paired NOR (purpose not checked) | high (emulator) |
| Background measurement | `heart_period_enable` `0x100E6078`, manager tick `0x100E61BC` starts mode 5 under its own flag (`0x3801B1B8 + 1`) and stops it through `hr_manager_disable` `0x100E6120` after 60 or 120 tries. It goes through the same request count, so a balanced app and the background do not cut each other | medium (code; the background run was not caught in the emulator) |
| Heart view | `heart_view` id **`0x14`** (handler `0x100701AD`): layout clears the reading, sets property 2 to 1 (log `heart senor mode set 1`), repaints every second (`0x101AE99A` → paint `0x100702BC`, reads `0x100E2364`; 0 shows "Measuring"); delete `0x101AE876` sets it to 0 if the view had set it. `app_heart_view` is `0xB2`, `heart_warn_view` `0x15` | high (emulator) |
| Heart view: screen | focus (`0x101AE8DC`, view table `0x101ED050`): `0x100C16F0(25, 1, 0x14)` (auto-sleep 25 s while id `0x14` holds it, `set_autosleep_time:25000`), then property 2 = 1; defocus and delete: `0x100C1858(0x14)` (default auto-sleep back) and property 2 = 0. `0x100C16F0(s, keep, id)` stores `s` and calls `0x100C1634(0, keep, id)`: a soft hold (bit `id` in `0x38007748…`, `keep` marks it as not blocking the auto-sleep check `0x100C1738`) that still counts in `+0x3C` of `0x38007708`; a hard lock (`WAKE_LOCK`, type 1) taken meanwhile is dropped only when that count reaches 0 (`0x100C1858`), so a soft hold kept for minutes keeps the panel on after any `screen_on` (workout e2e `test_1c`, 2026-11-14). The loader does not take it. Messages `0x82` (early-suspend) set property 2 to 0 and `0x83` (late-resume) to 1 (`0x101AE7AE`): the stock never measures with the panel dark through property 2 | high (code, emulator) |
| Start path compared | emulator UART, loader start vs heart view: the same lines (`change_hr_mode :1`, `jxen_algo_req id:5`, `jxen_pref 8) 1`, `os_hr_set_work_mode_handler mode=0`, `jxen_algo_ret 5) 1 -> 1`, `VC9202 Start Later---m0 h1`). The heart view adds only the 25 s hold and the restart per wake. `hr_callback` is registered once at boot (`0x100E01F0` → `0x100E2308`, message `0x23`/2), with no gate on the view or a subscriber; the wear and HR getters are plain reads | high (emulator, code) |
| HR watchdog | the 1-min task (`0x100E7748`, `_1min_task_proess`) posts `0x23`/9 (`0x101DA9E0`) while view 16 exists (u32 `0x3801969C` = its view data; 0 under an app in the emulator); `check_hb_is_exceptional` `0x100CB470`: per check with the HR consumer count (`0x3801A5BC`) above 0, u32 **`0x3801A5D4`** + 1; at 5: `jxclose 5` (every request dropped) and `only_reserve_wearing_detection` `0x10105090` (VC9202 to mode 3). The owner byte stays 1, the reading is never written again. Proven by calling `0x101DA9E0` five times under an app (emulator) | high (emulator), not a cause under an app |
| Strength training: prepare | `sportlist_view` `0x6A` → `sport_prepartion_view` `0x6B`, the GO screen with "❤ bpm" under the clock: property 2 = 1 (owner 1), shows the **raw reading** | high (emulator) |
| Strength training: run | GO: the GO screen sets property 2 to 0, sport start `0x100C9434(1, type)` sets owner 2, `0x101964C8(5, 0)` and a 1 s sport timer; sport end: owner 0, `0x10196510(5, 0)`. `sport1_view` `0x64` (paint `0x10078B2C`) shows the HR from the sport snapshot `0x380197FC + 0xC` (ux2sys `0x34`, a copy of `0x3800CAB0`; byte `0x3800CABC`), written at `0x100C86C8` from the sport algorithm's float output, not from the raw reading. `--` while the wrist byte or the value is 0 | high (code), emulator in part |
| Screen | property 2 does not hold the screen: with an app's measurement on, auto-sleep (1.5 s) blanks the panel and no wake-lock id is set (`0x38007748…`, emulator). The HR enable takes only a system lock, `wake_lock: 0 3` from `0x100CB0C5` (type 0; type 1 is the screen lock that `0x101B59A8(id)` takes). The stock Strength training run screen also went dark during the workout (emulator) | high (emulator) |
| CPU | with the measurement on and no PPG model, 28 of 30 gdb samples of the current thread were `idle 00`, kernel uptime kept pace with guest time | high (emulator) |
| Emulator RTC | the RTC (`0x100C1488`, `api.time()`) advances about **0.43 s per guest second**, the same with the measurement on or off (4 windows of 60 s: 25–27 RTC s); kernel uptime matches guest time. The model does not tick the calendar registers (`0xC014…0xC01C`), the stock driver keeps them. Anything timed in RTC seconds runs about 2× long in emulator tests (workout now reads the RTC once per launch and counts on with `now()`); a real RTC runs on its crystal | high (emulator) |
| Battery | the PPG LED runs while the count is above 0. The stock holds it only while its heart or GO screen is open or a workout runs. An app's measurement also feeds the day statistics, as the heart view's does | medium |

Emulator proof (`scripts/recon/hr_probe.py heart`, stock unpaired NOR with the stub): opening `0x14` logs
`change_hr_mode :1`, `VC9202 Start Later---m0 h1`, owner 1, reading 0 ("Measuring"). A poke of `0x3804B310 = 67`
draws "67 BPM" (`runs/hr/2-heart-67.png`); calling `hr_callback(5, {0, 72})` (on `ui_service`) draws "72 BPM" and min/max 72
(`3-heart-72.png`). The button closes the view: `change_hr_mode :0`, `VC9202 Stop Later---m0 h0`, owner 0.
`scripts/recon/hr_probe.py strength`: the GO screen of Strength training draws the poked 67 under the clock
(`runs/hr/s3-4.png`); after GO owner is 2, the run screen shows `--` with the raw reading at 68, and a poke of
`0x3800CABC` is overwritten within a tick.

Hardware (2026-11-14, owner): the stock heart view shows a reading after a few seconds; an app's measurement
(loader start as above, panel on its 5 s auto-sleep, measuring on with the panel dark) never wrote one (owner 1,
wrist 1, reading 0 for tens of seconds). The loader now stops on `0x82` and starts anew on `0x83` as the heart
view does (`fw/wp2-loader/src/hr.rs`); the heart view's 25 s hold was tried and dropped (it kept the panel on,
above). Not proven on hardware; the leading guess is that a measurement left running across a dark panel does not
deliver, and that 5 s of lit panel may be short for a first reading.

Not proven: real PPG readings and their rate (the stock heart view repaints once a second), the not-worn path
and whether the reading drops to 0 off the wrist, the sport algorithm's input (`hr_callback` calls `0x100CA284`
with the bpm), the stock workout's pause, the battery cost. Calling `hr_callback` on whatever thread enters
`os_mutex_lock` first stopped the emulator twice ("Guest hit a fatal or unsupported path"); the probe calls it on
`ui_service`.

## Steps

| Item | Value | Confidence |
|---|---|---|
| Today's totals | ux2sys `0x15`, getter `0x100E2C6C`: refreshes, then copies 500 B from `0x3800ACDC` (user block 0 + `0x34E4`). `+0` steps, `+0x1A4` kcal, `+0x18` 24 hourly step counts | high (code, emulator) |
| Refresh | `0x100C7204`: steps = the algorithm's count (`0x101DA9D2`) + the base u32 `0x3800CB1C`, with floats for distance and kcal; also the week's sums. The stock tile (`0x100A803C`, widgets 1-6) calls the getter on the UI thread | high (code) |
| Goals | ux2sys `0x33`, getter `0x100E1F08`: 28 B from `0x38007904`, `+0` steps (10000 when 0), `+8` kcal | high (code) |

## GPS

Ghidra (`scripts/recon/decomp`) on the functions below, the ux2sys table `0x101F4274` and the AT table
(`0x101F4E30…`); emulator probe `scripts/recon/gps_probe.py` (`modes`, `workout`; frames in `runs/gps/`, not
tracked) with the emulator's GPS model (UART1 NMEA: `$GPRMC` and `$GPGGA` for the position given by
`g 1 lat_e6 lon_e6`, fix 1, 8 satellites, HDOP 0.9, altitude 0.0, speed 0.0; one GGA per ~1 s). Every position
here is synthetic. API built on this: `docs/abi-1.4.md`, "GPS". GPS positions are personal data: never log, commit
or report a real one.

| Item | Value | Confidence |
|---|---|---|
| Receiver | Airoha **AG3352** (`gps_3352` log tag) on UART1 (`0x4003C000`, IRQ 23), power pin on GPIOB (`ag3352_poweron` `0x100FC900`, 1 on, 0 off), commands in Airoha `$PAIR…` NMEA (`0x101978FC` writes them). Zephyr device `"gps"`: ops `+4` enable (`gps_enable ok`, `0x101975E4`), `+8` disable (`gps_disable ok`, `0x101976C4`), `+0x28` set mode, `+0x2C` host download (firmware) | high (strings, emulator UART) |
| Thread | `gps_service` (prio 4, stack `0x800` at `0x38016D08`, entry **`0x10198178`**, thread table entry `0x1000049C`): message `0x23` with sub-op 0 = enable (mode in the payload), 1 = disable, 2 = an NMEA line from the UART, 5 = EPO download done; messages 3 (init), 5 (`GPS SUSPEND_APP`: disable), 6 (`GPS RESUME_APP`) | high (code) |
| Mode, property **`0x63`** | ux2sys setter **`0x101B9B4E`** (u32): 0 → `0x101DAABA` (message `0x23`/1, disable), else `0x101DAAAE(mode)` (`0x23`/0). No getter. `AT SETGPSSWITCH n` (`0x100EA254`) accepts 0..5 and calls the setter through `0x100E08B8` | high (code, emulator) |
| Mode state | **u8 `0x380443F4`** `[0]` EPO counter, **`[1]` mode in force (0 = off)**, `[2]` applied mode, `[3]` special mode (2 = EPO download, 3 = host download: a disable is refused while set, `…do not disable !!!`), `[4]` recovery mode (restored after EPO). Enable with `[2]` = 0 powers the AG3352 on (`ag3352_enable_poweron`, `gps_enable ok`); disable powers it off (`ag3352_disable`, ~1.5 s later `power pin false`) and zeroes the info block | high (emulator) |
| Modes | **0** off. **1** normal: the stock workouts' mode; at enable also `set_rtc_time_location` (sends `$PAIR590` time and `$PAIR600` last location to the receiver as aiding data) and `auxiliary_gps_request` (asks the phone for EPO/aiding, `0x100D28DC` sends `0xA06A`); at the first NMEA `$PAIR064,200` (`0x10197D40`). **2** EPO download, **3** firmware host download (special modes, not for apps). **4** `$PAIR512` + `$PAIR130,0,FFFFFFFE` …, **5** `$PAIR512` + `$PAIR130,0,8FF7DFDF` … (PAIR130 = per-constellation satellite masks; which constellation set 4 and 5 pick, or whether 4/5 trade accuracy for power, is not known). In the emulator 1, 4 and 5 give the same fix | high (code) for 0–3, low for what 4 and 5 mean |
| Ownership | **no request count**: one mode, last writer wins. `sportlist_view` `0x6A` sets 1 at layout (`0x1007EF3C`, log `sport_view_set_gps_enable 463 1`), `sport_prepartion_view` `0x6B` sets 1 again for a GPS sport (`sel_sport_type = 2 need_close_gps_flag = 0`, `_display_gps_propartion_view`); leaving them sets 0 (`0x1007B1FC`, `0x1007EC00` if the view had set it). The factory GPS test view (`GPS(%d)`, `0x10091244`) sets 0 at close. Whoever sets 0 turns the receiver off for everyone | high (emulator, code) |
| Info block | **`0x38016C40`**, 0x68 B, filled by the NMEA parser **`0x10197D40`** (minmea formats at `0x10198C64` …): at each **GGA** (format `tTfdfdiiffcfcf_`) it is cleared, then **f64 latitude `+0x38`**, **f64 longitude `+0x40`** (degrees, signed), **f32 altitude `+0x48`** (m, GGA field 9), **u32 fix quality `+0x4C`**, **u32 satellites in use `+0x50`**, **u32 time to first fix `+0x54`** (s from the enable, set at the first fix, kept while the fix holds). **GSV**: SNRs as bytes from `+0`, count `0x380542C8` (≤ 0x31). `$PAIRM…` (type 10): f32 at `+0x5C` (meaning unknown). **RMC and ZDA are classified but not parsed**: no speed, course or HDOP anywhere in it | high (code, emulator: lat/lon/quality/sats/ttff matched the fed position; altitude only seen at 0) |
| Property `0x62` | getter `0x100E37D0` writes the pointer `0x3800CD80`, not the info block; `AT GETGPSSNR` (`0x100EA1D4`) prints `sats, lon, lat, alt, (snr0)…(snr5)` from the block it gets (`GETGPSSNR:%d,%.3f,%.3f,%.1f,…`). The loader reads `0x38016C40` directly | medium (the two addresses were not reconciled; the emulator filled `0x38016C40`) |
| Rate | one GGA per second in the emulator (the model's cadence; `$PAIR064,200` at mode 1 is assumed to set the receiver's own rate, Airoha docs not checked) | medium |
| Consumer path | each GGA with a fix: sensor callback `0x10101BEC` (copies lat/lon, posts sensor `0x18`), `gps_sensor_handler` `0x10197468` → sport `input_gps_data` (`0x1004C6F8`, the workout's track and distance) | high (emulator UART) |
| Stock track store | while the GPS has a fix, **with or without a workout**, `record_gps_data` stores `{time, lon, lat}` every ~5 s (`gps_data_write` `0x100C4BCC`: 12 B records in a RAM buffer, flushed to flash when full, `erase_gps_data_storage_newone` at boot); `sport_gps_data_sync` sends stored points to the phone. So an app's GPS session leaves points in the stock store; whether Nothing X shows or uploads points outside a workout's time window is **not known** | high (emulator) for the writes, unknown for the sync |
| Boot | at boot gps_service enables briefly to read the firmware version (`$PAIR025`), then disables (`not get gps version` in the emulator) | high (emulator) |
| Power | the AG3352 is powered only between enable and disable; a disable powers it down even when another consumer still wants it (no count) | high (code); current draw not measured |

Emulator proof (`scripts/recon/gps_probe.py modes`, stub NOR): mode 1, 4, 5 each log `_gps_service_proc enable[n]`,
`ag3352_enable_poweron`, `gps_enable ok`, `$xxGGA: position time ok: 1` and fill the block (fix 1, 8 sats, ttff 1 s,
the fed position); 0 logs `disable[0]`, `gps_disable ok`, `ag3352_disable gps_work power pin false` and zeroes the
block. `workout`: opening the sport list turned the GPS on (mode 1), the GPS sport's GO screen set 1 again, the button
back to the face set 0. The run screen itself was not reached (the panel had gone dark in the probe), so the stock
workout's own start, pause and end path were read from code only.

Not proven: real fixes, time to first fix and the fix rate on hardware; what modes 4 and 5 change; the battery
cost; whether the stock track store's points reach Nothing X outside a workout; whether `$PAIR600` aiding with a
stale location slows a first fix.

### Watch 3 Pro (`1.0.1.77`)

Read from the disassembly and proven in the emulator with `gps-probe` and a synthetic position.

| Item | Value |
|---|---|
| Mode property | `0x6A` (setter `0x101D6AD2`, u32): 0 disables, else enables in that mode. `0x101FC7DC` accepts 0, 1 and 4 to 7; a workout sets 1 or 5 (`0x100864FC`, `0x1008651A`). Property `0x63` is not the GPS here |
| State | u8 `0x38084D49`: 2 after an enable (`0x101AF2B0`), then 3 while it runs, 0 after a disable (`0x101AF660`). u8 `0x38084D4B` = mode last asked for, reapplied when the running mode ends |
| Info block | the parser (`0x100316C0`) fills `0x38020C68`, `0xA8` B; a delayed work item (`0x101AF6B4`) started at each GGA copies it to `0x380113D0`, which the getter of property `0x69` (`0x100DDAEC`) returns. A disable clears both |
| Layout | f64 latitude `+0x68`, f64 longitude `+0x70`, f32 altitude `+0x78`, u32 fix quality `+0x7C`, u32 satellites `+0x80`, u32 time to first fix `+0x84`: the Watch Pro 2's cells, `0x30` later. The loader's `gps_info` is therefore `0x380113D0 + 0x30` |

## Motion

Static (capstone on both stock `app.bin`s) and the emulator with `QEMU_WP2_LIVE_SENSORS=1`: without that switch the
emulator's accelerometer answers zeros whatever `a x y z` says, which an earlier note here read as "no stock consumer".
API built on this: `docs/abi-1.4.md`, "Motion".

| Item | Watch Pro 2 `1.0.0.73` | Watch 3 Pro `1.0.1.77` |
|---|---|---|
| Who runs it | the boot code `0x100545E4` requests the step and raise-to-wake algorithms; accelerometer request count `0x3801A5D0` is 1 from then on | same idea (algorithms 61, 51), count `0x3802612C` |
| Batch descriptor | `0x380110E8`, filled by the driver's handler `0x10101EBC` | `0x38017C48`, handler `0x101070FC` |
| Descriptor | u32 `0x00280100`, u16 bytes per sample, u16 samples, u32 pointer, u32 0, u32 ms | same |
| A batch | 5 samples of 6 B (i16 × 3), half of the DMA ring; about 4.8 batches a second in the emulator | 5 samples of 12 B (gyroscope i16 × 3, accelerometer i16 × 3), same rate |
| Stock conversion | `0x10102EF0`: X = raw Y, Y = raw X, Z = −raw Z; 12 bits left-aligned, 4096 per g | `0x10108120`: X = −raw Y, Y = raw X, Z = raw Z, after subtracting the stored zeros; 0.244 mg and 0.07 °/s per step |
| Stored zeros | none | i16 × 6 at `0x2FF9C16C` (accelerometer, gyroscope), used by the RAM code `0x2FF998DC` and `0x2FF99934` |
| Latest sample | `0x3800C9C8`, f32 × 3 in g (property `0x2B`) | `0x38010FD8`, f32 × 6 in g and °/s (property `0x2E`) |
| Gyroscope | none | ux2sys property **`0x6E`** (setter `0x101D6E5F`, u32): on `0x101AD2E8`, off `0x101AD300`; u8 `0x38084D3F` = runs. One flag, no request count |
| Stock owner of the gyroscope | | the wrist gestures: `check_running_drive` (`0x101AD9D0`) switches it while u8 `0x3800A3A7` is 1 |

The emulator's `a` and `w` are the chip's axes on the Watch 3 Pro and the stock's on the Watch Pro 2, so `a 100 -200 1000`
reads `200 100 1000` on the former.

While the gyroscope switches, the accelerometer's range changes too, and the batch around it reads as a jolt of up to 2 g.

## Widget cards (face swipe left)

Static (capstone on the stock `app.bin` with the stub, 2026-11-14); what the emulator proved is under "Emulator
results" below.
The pages left of the face are the clock plus up to 7 cards. A card is either a grid of system widgets or a whole
stock view. The phone sets the list over BLE; the firmware keeps it as one property.

| Item | Finding | Confidence |
|---|---|---|
| Page list | launcher (`launcher_app.c`) at `0x1005D8BE`: double-buffered list (`0x380014D4` / `0x38001500`), entry 0 = `0x10` (clock), then `CardList(out + 1, 7)` `0x1009B7EC` (logs `CardList cnt:%u`) | high (static) |
| Card config | ux2sys property **`0x2F`**, 98 B (`0x62`), read into RAM **`0x38045CA0`** (`0x100E096C(0x2F, buf, 0x62)`): 8 entries × 12 B, byte `0x60` = `cycle_scrolling_sw` (pages wrap), byte `0x61` not traced | medium |
| Entry, byte 0 = type | **1** = widget card: `+2` u8 widget count (≤ 4), `+3` four `{u8 widget_id, u8 param_id}` pairs; shown by the next free slot view `0xD0 + n`. **2** = view card: `+2` u16 `view_id`, the page is that stock view itself. Type 1 with count 0 is skipped | medium |
| Slot views | `card_widget_view`, `card_widget2_view` … `card_widget8_view`, ids **`0xD0`…`0xD7`** in the stock view table (`0x10000D88` … `0x10000CE0`). Each proc is a 0x1C-byte wrapper calling the style-desc proc `0x100D587C` with its own desc (`0x101EFF64` for `0xD0` … `0x101EFF34` for `0xD7`, stride 0x30) | high |
| Slot desc | `{u8 0, u8 2, u16 view_id, u32 0x94 data size, u32 scene 0xE6EB202D, +0xC layout 0x1009B9E9, +0x10 0x101B1AD3, +0x14 0x101B1A09, +0x18 0x1009B8F9, +0x1C… defaults 0x101B1A05/7B/3D/73}`; identical for all 8 apart from the id | high |
| Slot layout | `0x1009B9E9` (`_card_widget_view_layout`): config of the n-th widget card `0x1009B7B0(view_id − 0xD0)` (logs `card widget_info == NULL` without one); per widget: `wgt_reg` lookup `0x1009B79C(id)` (`wgt_reg not found, wgt_id:%u`), a container `lv_obj_create(screen)` sized by class, radius by class, bg opa 255, `user_data` = `param_id`, a `SHORT_CLICKED` callback `0x101B1B15` with the entry's tap action, position; the state (`lv_mem_alloc` of the entry's size, zeroed; `wge out of memory, id:%u, size:%u`); then `create(ctx)` and `update(ctx)`. Finally a 1000 ms `lv_timer` (`0x101B1B07`, kept at data `+0x90`) | high (static) |
| Grid | sizes by class (`0x101DF780`): 0 = 166×166 circle (radius `0x7FFF`), 1 = 166×166, 2 = 166×344, 3 = 344×166, 4 = 344×344 (radius 38 for 1–4). Origin (61, 61), gap 12, area to 344: a 2×2 grid of 166 px cells | high (static) |
| View data (`0x94` B) | `+0` screen, `+4` the card's config copy (count first), `+0x10` four 0x1C-byte widget contexts, `+0x80` four `wgt_reg` pointers, `+0x90` the timer | high (static) |
| Widget context (`ctx`) | `+0` a copy of the presenter's first 16 bytes, `+0x10` the container, `+0x14` the state (NULL when the size is 0), `+0x18` u16 widget id | high (static) |
| Callbacks | create `+0x10 (ctx)` and update `+0x14 (ctx)` once at layout; update every second from the timer while the slot view is on top (`0x1018C020(view_id)`); focus `+0x18 (ctx, arg)` from desc `+0x14`; reload `+0x1C (ctx, arg)` from desc `+0x24`; delete `+0xC (ctx)` from desc `+0x20` (unload), which then frees the state and deletes the screen. All but create and the first update are skipped while the state is NULL. Return values are ignored (stock no-ops return 0) | high (static) |
| Tap | `0x101B1B14`: the action `0` does nothing, `≤ 0xF4` is `OPEN_VIEW(action, 0)` (`0x6B` first sets the sport type from the container's `user_data`), above that a function tail-called with r0 = the container (current target), not the event | high (emulator) |
| Widget registry `wgt_reg` | flash table **`0x101EFC88`**: 99 pointers, ids `0x00`…`0x62` (lookup returns NULL above `0x62`). **Id `0x40` is NULL** (free). Entry: `{u8 id, u8 size class (0, 1, 3; the first style of a family is 3), u16 state size, u32 resource scene, u32 tap action (a view id, or a function that opens an app), 5 callbacks}`; callbacks `+0xC` delete, `+0x10` create, `+0x14` update, `+0x18` focus, `+0x1C` reload (row "Callbacks") | high (static) |
| BLE command | **`0x906D`**: case 27 of the `0x9052…0x908B` jump table at `0x100D351C`, handler **`0x100D0594`** (tag `view_card_setting`). Get and set; set clamps to 8 cards and 4 widgets per card, copies the 98 B to the settings store `0x38007880` and calls `0x100E05EC(0xE4, 0)` (save/refresh, assumed). The same frame carries `cycle_scrolling_sw` (pages wrap). Plaintext (session key, as every stock command): request `00` = get, `01 <wrap> <count ≤ 8> <cards>` = set, a card being `02 <u16 LE view_id>` or `01 <n ≤ 4> n × <widget_id, param_id>`; set replaces all 98 B (zeroed first). Reply **`0xA06D`**: `01 <wrap> <count> <cards>` to a get, `00` to a set. `src/wp2apps/cards.py` | high (static) |

Widget families by tap action (ids are `wgt_reg` indices):

| Ids | Opens | Family |
|---|---|---|
| 1–6 | `0x7E` `activity_record_steps_view` | steps |
| 7–12 | `0x7B` `activity_record_calories_view` | calories |
| 13–18 | `0x7D` `activity_record_stands_view` | stand |
| 19–24 | `0x7C` `activity_record_strenght_view` | exercise / strength |
| 25–30 | `0xB2` `app_heart_view` (function `0x1006F1E5`) | heart rate (`wgtN hr curr`) |
| 31–36 | `0x73` `bloodoxygen` | SpO2 |
| 37–42 | `0x9B` `pressure_detecting_view` (`0x101B30C9`) | stress (`wgt_stress_style*`) |
| 43–48 | `0xE9` `sleep_data_view` (`0x10074739`) | sleep |
| 49–53, 97, 98 | `0x5A` `weather_main_view` (`0x1007F699`) | weather |
| 54–58 | `0x63` `timer_running_view` | timer |
| 59–62 | `0x8C` `breath_view` | breathing |
| 63, 65–67 | `0x1C` `stopwatch_view` | stopwatch |
| 68–71 | none | not identified |
| 72–76 / 77–81 / 0, 82–86 | `0x95` / `0x94` / `0xA8` | call log / contacts / dialer |
| 87–91 | `0x6B` `sport_prepartion_view` | sport (`widget_sport sport_type`) |
| 92 / 93 / 94 / 95–96 | `0x90` music / `0x79` `appactivity_record_view` / vitality (`0x100872F9`) / `0xDA` `female_main_view` | music / activity / vitality / cycle |

The stub's widget (`fw/wp2-stub/src/card.rs`): the stub header's last word (reserved, 0 before) points at a
`wgt_reg` entry for id `0x40`, and `wp2apps firmware` writes it into the free slot `0x101EFD88` (the stock word is
checked to be 0). "Apps": class 3 (344×166), tap action `0xF0` (the loader menu, opened by the stock tap handler),
the Custom Apps icon and "Apps" in `font32M` on the stock card grey (RGB565 `0x2966`; the emulator frame reads it as
`#1A1C1F`, white as `#A0A0A0`); the state holds the font and the icon block, delete
frees them. The callbacks live in the stub because the loader is in memory only while view `0xF0` is open. The
host puts the widget on a card with `wp2apps cards add-apps` (or `cards set widgets:0x40`). Nothing X does not
know id `0x40`; how it shows or rewrites such a list is untested.

### Emulator results (2026-11-15, stub version 4)

Proven with gdb breakpoints on the stub's callbacks (probe scripts and logs in `runs/app-widgets/`, not committed) and
`tests/test_app_widgets_e2e.py` / `tests/test_cards_e2e.py`:

| Item | Finding | Confidence |
|---|---|---|
| `param_id` → `user_data` | card `widgets:0x40/3,0x40/0`: create gets `ctx.obj` with `*(u32 *)(obj + 0x10)` = `3` and `0` (gdb `CREATE obj=0x3806a594 user_data=0x3`, `CREATE obj=0x3806a85c user_data=0`). Set by the layout (`str r3, [r7, #0x10]` at `0x1009BB70`) before create | high (emulator) |
| Tap action > `0xF4` | the stock handler tail-calls it (`bx r3` at `0x101B1B48`) with **r0 = the container** (`lv_event_get_current_target`), not the event: gdb `TAP obj=0x3806a594 user_data=0x3`, then UART `view_stack: jump 208 -> 240` from the stub's `OPEN_VIEW(0xF0)` | high (emulator) |
| Card lifecycle | the card view is laid out (delete + create of every widget) when the face shows, not per swipe: face → card → face → card ran create once; a tap into view `0xF0` deleted the widgets, and crown back to the face created them again. So a record read in create is fresh after every app run | high (emulator) |
| Tile size, grid | two wide (class 3) widgets per card at (61, 61) and (61, 239), 344×166 each | high (emulator frames) |
| Mixed cards | the stock lays a card out in two rows in list order: a wide (class 3) widget takes a row, class 1 and class 0 share one (left, right). The app widget mixes with stock ones in either order: `0x40/1,0x5d` (app on top of a stock wide), `0x5d,0x40/1`, `0x40/1,0x2e,0x23` (app, then class 1 + 0 below, as the stock `0x19,0x2e,0x23`), `0x2e,0x23,0x40/1`, `0x40/1,0x04` (class 1 alone bottom left). More than two rows (`0x40/1,0x40/2,0x51,0x53`): the third row is not shown, no fault. A tap on the app tile of a mixed card starts the app. Frames `runs/app-widgets/mixed/` (not committed) | high (emulator) |
| Tile colour | the stock tile is RGB565 `0x2966` (the frame reads 26, 28, 31, as the stock Settings row). The stub first used `0x18E3` (`#1A1C1F` from the frame taken literally), which read (15, 18, 15), visibly darker next to a stock widget | high (emulator frames) |

App widgets (`fw/wp2-stub/src/card.rs`): `param_id` 0 is the "Apps" tile (opens the menu). `N` = 1…8 is the app in
slot `N − 1`: create reads its 64-byte record `/NAND:/wp2apps/<slot>.wgt` (title at 0, value at 24, NUL-terminated)
and draws a grey title and a white value in `font32M`; without a record it shows the package name (header `+8`),
without a package "Apps". Update draws the tile again once `StubRam.widget_generation` changed. The tap function
stores `N` in `StubRam.launch` (`+0xB`, was
padding) and opens view `0xF0`; the loader takes it at LAYOUT and launches that slot as a row tap does (an
uninstalled slot leaves the menu; an older loader ignores the byte and shows the menu). A refused loader load
clears it. The app writes the record with an `lv_submit` WIDGET record (op `0x14`, alone in a batch, payload 64 B,
`Api::widget`); the loader writes the file on the app thread. App removal (BLE `DELETE`, the menu's long press,
another app installed into the slot) unlinks it. Stub size: `0x2B5F` → `0x2DB3` bytes; with the view table `0x3D00` of `0x4000`.

### Stock widget 97 and the `columns` card (2026-11-21, stub version 10)

| Item | Finding | Confidence |
|---|---|---|
| Entry 97 | `wgt_reg` `0x101F1310`: class 3, state `0xD8`, tap `0x5A` (weather), delete `0x101B302B`, create `0x100AC7ED`, update `0x100ACB21`, reload `0x100ACA95` | high (static) |
| Layout | create: four columns, x = 20 + 80·i; caption `lv_label` 80×36, `font24L`, white, align top-left (x, 18); image `lv_img` aligned left-mid (x, 0); value label content width × 44, `font24M`, white, top-left (x, 116). Fonts through `0x100DF9A0` (`lvgl_bitmap_font_open`, then `line_height + 4` for `font24M`/`font32R`, `+ 6` for `font32M`/`font28M`, an emoji fallback for `sans32`). It picks these by the path **pointer**, not the text: only the stock strings (`font24M` at `0x10201D85`) get them; with a copy of the path the values sat 4 px high. Glyph rows of a 97 frame and of ours: caption 86..102, value 184..200 (top tile) | high (decompile) |
| Icon size | gdb on `lv_img_set_src` from create: dsc header `0x0500A005`, 4 800 B: **40×40 CF 5** ("No Data", code `0x1B`, in the emulator) | high (emulator) |
| Degree sign | the value is `"%d%s"` with a resource string `C2 BA` (`º`, U+00BA), not `°` (U+00B0): `font24M` has no `°` (an emulator frame with `21°` drew `21`), `º` renders as the stock `0º` | high (emulator) |
| Free `RES` | 16 `columns` tiles of 4 icons each from 16 slots (`runs/res16/`, not committed): low-water mark (`HEAP + 0xC`, reset per window) 1.90 MiB free, the same tiles without icons 2.05 MiB, no app cards 3.53 MiB; 158 592 B = 32 icon blocks live at once; the 8th card is not shown (the stock shows up to 7 cards) | high (emulator) |

### App pages and the Apps menu (2026-11-15, stub version 5)

| Item | Finding | Confidence |
|---|---|---|
| View card with our view | `cards set view:0xF0` makes the loader view a page left of the face: the pager lays it out with the face (PRELOAD + LAYOUT before any swipe), swipes in and out give `focus`/`defocus` + `resume`/`pause draw`, no fault. Frames `runs/app-widgets/view-*.png` (not committed) | high (emulator) |
| Free view ids | the stock view table ends at id 237; `0xF1`…`0xFF` are unused. `wp2apps firmware` adds `0xF8`…`0xFF` (the same proc as `0xF0`, 8 × 24 B) | high (static) |
| App page | view `0xF8 + slot`: the loader starts that app at LAYOUT (`cards.rs page_slot`) when its package declares a page. DEFOCUS pauses it (`APP_PAUSED`), FOCUS resumes or restarts it. A widget tap (`jump 208 -> 240`) PRELOADs `0xF0` while the page still exists: the stub hands the loader to the new view (`StubRam.loader_view`) and ignores the old view's later DELETE. The next face layout creates the page again and it starts the app again | high (emulator, `tests/test_app_pages_e2e.py`) |
| Install under a page (stub 6) | the loader and its app run from RES heap copies (`load.rs`), so the packages may change under them. The stub tracks the loader view's focus (`StubRam.loader_focus`, msg 7/8); with the page out of view `BEGIN` for `0xFF` or the page's slot is taken and `END` sets `StubRam.reload`. At the page's next FOCUS the stub runs a PRELOAD on the same view: the old instance gets DELETE, the new one's preload calls `ui_view_layout`, the view manager sends a fresh LAYOUT and the new loader starts the new app. No fault, the stock keeps the page | high (emulator, `tests/test_page_install_e2e.py`) |
| Face app and a page (stub 35) | the stock PRELOADs the pages after the face got its FOCUS, so the page took the only loader and the face stayed black (stubs 27–34, FMC and Cinder). `cards.rs turn`: a page's PRELOAD while the face app has the loader only asks for a LAYOUT and leaves it empty; without that LAYOUT the pager does not drag the page in (the swipe does nothing). At FOCUS the face or the page loads the loader if another of them has it or it is not loaded. Two app pages on one list follow the same rule (host test only, not tried in the emulator) | high (emulator, `tests/test_face_app_e2e.py`) |
| Card list store | the 0x906D set copies its 98 B to `0x38007880` and calls `0x100E05EC(0xE4, 0)`. The loader does the same from the Apps menu: the store changes at once, the pager uses it from its next layout (CardList re-reads property 0x2F into `0x38045CA0` then) | high (emulator) |
| Declarations | `app_features!` puts `"WP2F", flags, 0, 0, 0` into `.wp2info` after the icon (offset 0 without one); the menu's scan reads it after the icon. Not in the package header: its reserved bytes must be 0 for every stub so far | high |

Still open: `view:0xF0` and an app page on one list, each PRELOAD takes the loader from the other and leaves the other
page blank (`cards set` does not check); what the stock does with the
crown press on a page (the loader leaves it to the stock); an app page's memory while the face shows (its block stays
allocated); a `cards set` while the card is on screen; the package icon on the tile (the stub has no room for an
icon reader; the tile is text only); `param_id` of the stock families; byte `0x61`.

Not proven in the first pass (no emulator on that machine) and settled by the emulator results above: the widget
drawing and tapping. Still unmeasured: what the 1 s update costs (the stub's update returns at once).

### Watch 3 Pro (1.0.1.77): widget cards and app pages (stub 32)

Re-derived on the stock jx402_08 1.0.1.77 `app.bin` (sha256 `815a21fc…`) by disassembly; the WP2 addresses above do
not carry over. Stub 32 adds the app widget and the app pages with the Watch Pro 2's behavior: "Add widget" / "Add
page" in the long-press sheet, a tap that opens the app, PUSH from the phone, and a delete that drops the app's cards.

| Item | Address / value | Confidence |
|---|---|---|
| Card list property (ux2sys) | `0x32`, 0x122 = 290 B: 8 cards of 36 B, then wrap at `+0x120` and one byte | high (disassembly of the 0x906D handler and the layout; emulator: RAM reads of `0x3800A404`) |
| Store and save | `cards_store` `0x3800A404`; save `0x100D9FC8(0xE7, 0)` (the WP2 save takes `0xE4`) | high (0x906D set path) |
| Layout's copy | `CardList` `0x100949DC` reads it into `0x3805E8E2` with `prop_read` `0x100DA35C` | high |
| Card type 1 (widgets) | `+2` count (<= 4, clamped); widget k: an 8 B record at `+4+8k`, its u8 id at `+7+8k`, u16 param at `+10+8k` | high |
| Card type 2 (a view) | `+2` u16 view id | high |
| Card type 3 | `+2` u16 mapped through the 10-pair table at `0x102352D6` (0x18 -> 0x108 ... 0x21 -> 0x112) to a view. The emulator's stock list is five of them (`0x21`, `0x19`, `0x1A`, `0x1B`, `0x1C`), then one type 1 card of four stock widgets (`0x0C`, …); `wp2_core::cards` counts type 3 on this model (`Fmt::mapped`), or a new card would overwrite the first | high (static + emulator) |
| 0x906D wire | get: `01 wrap count` then type 2/3 `t u16`, type 1 `01 n n x (id u8, param u16 LE)`; set: `01 wrap count (<= 8)` then the cards, written to `0x3800A404` and saved with `0xE7`. The set path does not check widget ids | high (disassembly, `ble906d.txt`) |
| Card views | `card_widget_view`..`8`, ids `0xD0`..`0xD7` (records `0x10000D68`..`0x10000CDC`, procs `0x10094B29`..`0x10094BED` -> `0x100CFDB8`) | high |
| `wgt_reg` | `0x1021BEA0`, 24 pointers, ids 0..0x17, all size class 0; the word after it (`0x00D10200`) is data, not a free entry | high |
| `wgt_reg` entry | `{u8 id, u8 class, u16 state, u32 scene, u32 tap, delete +0xC, create +0x10, update +0x14, focus +0x18, reload +0x1C}` (the WP2 shape) | high (layout and lookup disassembly) |
| `wgt_reg` lookup | `0x1009498C`: `cmp r0, #0x17` / `ldrls r3, [pc]` / `ldr r0, [r3, r0, lsl #2]`, literal at `0x1009499C`; its only callers are the card layout (`0x10094CF2`, `0x10094D10`) | high (xref over the whole image) |
| Card layout | `0x10094C08` (`_card_widget_view_layout`): sizes per class from `0x10201E04` (0: 180x180, 1: 180x180, 2: 180x374, 3: 374x180, 4: 374x374), radius table after it; origin (46, 46), gap 14, wraps at 374; per widget `lv_obj_create` `0x10138B48`, `[obj+0x10]` = param (a word), size `0x101E4E22`, radius `0x101E6676`, bg opa `0x101E64C4(obj, 0xFF, 0)`, click cb `0x101CD003` (event 4, user data = the entry's tap), pos `0x101E4DB0`; ctx at `viewdata + 0x28 + 0x20k` (obj +0x10, state +0x14, id +0x18), entries at `viewdata + 0xA8 + 4k`; create then update; 1 s timer `0x101CCFF5` at `+0xB8` | high (disassembly, `layout.txt`) |
| Tap handler | `0x101CD002`: action < 0x118: 0 nothing, 0x6C sport, else `view_open` `0x1019DEB0(action, 0)`; action >= 0x118: called as code with r0 = the target | high |
| `0x10094AB0` (class by id, tables `0x102040EA` / `0x10204114`) | only on a dead path; the layout takes the class from the entry's byte 1 | medium (no live caller found) |
| Fonts | `font_open_stock` `0x100D9151` (adds line spacing by path pointer: font24M +4, font32M +6); paths font24L `0x10263FF1`, font24M `0x10264006`, font32M `0x10238A39`. WP2: `0x102168B3`, `0x10201D85`, `0x10201DC4` | high |
| `fw0_sys` partition | `0x24000..0x36F000` = `0x34B000`, then 400 KiB reserved (cmf.arnv.dev's NOR table, the same as the Watch Pro 2). The stock app is `0x2BD280`, so `0x8DD80` B can follow it; `WP3_STUB_MAX` was an unmeasured `0x5000` and is now `0x10000` | high: an app.bin `0x7080` B past the stock end (this stub with the goal buzz below) installed through the stock OTA and runs on a real Watch 3 Pro (2026-12-20); the reserved area itself is from the third-party table (no ACPT in the OTA image) |

The registry has no free entry, so the patcher (`firmware.py add_stub_wp3`, header version 4) copies the 24 stock
pointers after the stub, appends the stub's entry as id `0x18`, repoints the literal at `0x1009499C` and raises the
lookup's bound at `0x1009498C` from `cmp r0, #0x17` (`0x2817`) to `#0x18` (`0x2818`). Both stock values are checked
before they change. The stub's entry (`firmwares/fmc/wp3-stub/src/card.rs`) is class 3 (374x180), param 0 the Apps
tile, param n app slot n - 1, drawn from the slot's `.wgt` record (`wp2_core::widget::card`: text, `columns`, or the
package name). Pages: 24 view records `0x151..0x168` (name and proc of the menu view 0x147) follow the menu record in
the copied view table; a card of type 2 with view `0x151 + slot` is that app's page.

| Budget | Stub 22 | Stub 32 | Limit | Confidence |
|---|---|---|---|---|
| WP3 stub (`wp3-stub.bin`) | `0x411D` | `0x5DD5` (24 021 B) | | high (build) |
| WP3 stub + view table + registry in `app-wp3.bin` | `0x4FA4` | `0x6EA0` (+ 24 page records, 25 registry words) | `0x10000` (`WP3_STUB_MAX`) | high (build) |
| `StubRam` | | PUSH clocks of slots 16..23 in `push_at_hi` (stub 29); `widget_generation` | `0x1000` | high (layout tests) |

Emulator run (2026-12-19, stock 1.0.1.77 + stub 23 of that branch, now 32, + the loader of this branch, Weather in slot 0; frames not
committed):

| Item | Finding | Confidence |
|---|---|---|
| Add widget | a long press on Weather's row in the stock list opens the sheet; Add widget appends `01 00 01 00 00 00 00 18 00 00 01 00` after the stock cards, and the card is the first one left of the face (view `0xD1`) | high (emulator) |
| PUSH | FMC Companion's golden Weather vector (`push-vectors.json` `weather_cards[0]`, 87 B columns) answers Ok and draws four columns with icons; text records draw; a push while the card is on screen draws within a second | high (emulator) |
| Card view lifetime | the card view stays alive across swipes to the face and back (no DELETE, no create), so a record read only at create went stale. PUSH and the loader's `save_widget` bump `StubRam.widget_generation`; the card's `update` (1 s timer) draws again on a change | high (emulator) |
| Degree sign | font24M and font32M draw neither `°` (C2 B0) nor `º` (C2 BA); U+02DA, U+2218, U+2103 and U+1D52 neither. The card draws a ring object at each mark, as Weather's own screen does | high (emulator frames) |
| Tap | opens the loader view `0x147` with `launch` = slot + 1, and Weather runs | high (emulator) |
| Card order | the pager shows the list from its last entry: the face, then entry 7, 6, …, 0 (with the widget card last, a swipe gave `0xD1`, `0xD0`, the five mapped cards, then entry 0). So `Fmt::near_face_last`: Add page appends `02 00 51 01`, a new app widget card goes before the page, and the page is the first card left of the face as on the Watch Pro 2 | high (emulator) |
| Add page | the loader runs Weather on the page | high (emulator) |
| Page LAYOUT without PRELOAD | after a page view's DELETE the pager may create it again with LAYOUT only (messages `2 3 8 4`, then `3 8 7`), so the stub drew "No loader installed". A LAYOUT with no loader loaded now loads it as a PRELOAD would; the loader's preload posts a fresh LAYOUT (`view_layout`) | high (emulator trace in `StubRam.trace`) |
| Remove widget, Remove page, delete | each drops its card and leaves the stock cards as they were; deleting the app over BLE drops both | high (emulator) |
| Persistence | `0x100D9FC8(0xE7, 0)` only posts the save; the card store sits in the RAM user block that data_storage type 0 holds, and type 0 is written by `save_all_data` (`0x100BA94C`: types 0, 1, 2, …; callers `0x1003C5D4`, `0x100E3B70`, `0x10155222`, `0x101552C4`, `0x101B05B6`) and a few other paths, so a bare `system_reset` lost an edit since the last flush, as it loses a phone 0x906D edit. The loader now writes type 0 itself after Add/Remove widget or page and after a delete (`0x101D0ECD(0, -1)`, the call wfguard makes for type 1) | high (emulator), the callers' names unverified |
| Records on NAND | a widget record closed without `fs_sync` (`0x101162D9`) was not on the NAND after a reset; PUSH and the loader's `save_widget` now sync before closing. A machine reset with nothing saved first keeps the cards, the page and the pushed record byte for byte, also 1, 5 and 30 s after a push (emulator, 2026-12-20) | high (emulator) |
| Weather's own record | Weather writes its own text record ("Weather", or "Open the app" with no data) each time it runs: from the card, the list or its page. A page next to the face is created at boot and runs its app, so with Weather on a page the card shows Weather's record after a reboot until the phone pushes again. PUSH takes one new write per record per 60 s (the same bytes again cost nothing) and answers LATER with the ms left before that | high (emulator) |
| rustc 1.100.1 | written inline in `degree_label`, the build read `lv_obj_create`'s and `label`'s results from r11 and r1 instead of r0, so the ring went to `lv_obj_set_size(NULL)` and the watch faulted at every boot with a columns record. `ring_after` is its own `#[inline(never)]` function now; check the disassembly after changes there | high (disassembly + gdb) |

### Several pages (stub 69, loader 13, Watch 3 Pro)

The stub keeps one loader (one RES block, `StubRam.loader_view`) and hands it to whichever page view gets `FOCUS`
(`firmwares/fmc/wp3-stub/src/menu.rs`, `page_msg`). The old holder's instance gets `DELETE` (its app stops), the new
view's `PRELOAD` loads the loader again, and its `LAYOUT` starts the app, the path the install-under-a-page reload
already used. A page that does not hold the loader shows the last frame its app drew, written into its view's buffer
(rows below), or black when there is none. At the face's layout the page nearest the face keeps the
loader (`takes`, by `pagelist::order` from stub 70).

Emulator runs (2026-12-23, stock 1.0.1.77 + stub 69 + loader 13; apps calendar 0, hello 1, herdr-agents 2, weather 3;
the card list written by 0x906D as `M25 M26 M27 M28 W(12 11 13 21) V340 V339 V338`, one stock screen dropped to fit
8; frames not committed):

| Item | Finding | Confidence |
|---|---|---|
| Order | from the face, right swipes give 338, 339, 340 (slots 1, 2, 3), left swipes 339, 338, the face; each page shows its own app (hello's page, herdr-agents, weather) | high (emulator) |
| One app | `running_slot` (`StubRam +6`) follows the page in view: 1, 2, 3, 2, 1. The page left behind gets DEFOCUS, and its loader instance DELETE when the next page takes it (the stub's message trace, `StubRam.trace`) | high (RAM reads) |
| App start after a swipe | `page_frame_at - page_focus_at` (the app's own first frame): 511 to 674 ms per handover on the final build (loader reload plus the app's start), with or without a kept frame. The kept frame covers that time (next rows) | high (RAM reads, emulator timing) |
| Kept frames | before the stub sends DELETE to the page that gives the loader up, it copies the loader's framebuffer (`page_fb`, once `page_drawn`) into a 434 KB RES block: at most 3 (`PAGE_SNAPS`), and only while 1.5 MiB stays free; the oldest goes first. It writes that frame into the page view's own surface buffer at once and again at each LAYOUT of the view (`snap::paint`), and the loader copies it into its framebuffer at the page's LAYOUT and frees the block. Seen: the table holds slots `[1]`, `[2, 1]`, `[3, 2]`; free RES 2.08 MB with one frame kept | high (RAM reads) |
| What a swipe shows | a frame taken as the finger lifts shows the incoming page already sliding in with its last frame ("hello page"); the app's own first frame comes 531 ms after FOCUS (`page_frame_at`). Without the paint the page slid in black: a view out of focus keeps one surface buffer, the watch gives it a blank one at DEFOCUS, and LVGL does not draw that view again, so a stand-in made with LVGL objects never shows: a name label and an `lv_img` of the frame were tried (pages3, pages4 builds) and both stayed black. Frames taken with the finger held mid-drag come out black in the emulator, the page in view included, so they say nothing about the neighbor | high (emulator frames, buffer dumps) |
| View list (1.0.1.77) | head `*(u32 *)0x3805CFB4` (a literal in the view manager's functions near `0x101A0C3C`); node `+0` next, `+4` view record (id u16 at `+0xC`), `+0x20` LVGL display, `+0x24` surface (= node + `0x38`, as the UART's `view N created (inst, surface)` shows). Surface `+0x10` buffers[2], `+0x18` u8 count (1 out of focus, 2 for the face); buffer `+0` pixels (RGB565), `+4` format `0x20`, `+8` u16 w, h | high (RAM walk; 0x152 and 0x153 found by id) |
| Long press | in the stock app list, a long press on Herdr Agents and "Page" with Hello's page up gives `... V339 V338`: the new page goes after the others, farthest from the face, and both swipe in. On Hello, the sheet's Page row reads "Next to the face"; a tap leaves `... V339` | high (emulator) |
| Phone order | `pages 3,1` over 0x906D with no reboot: the next swipes give 340 then 338, then the widget card 0xD0 | high (emulator) |
| Install under a page | an install while a page shows (`install markets`, slot 4) leaves the pages and their order as they were | high (emulator) |
| Reboot | after `AT REBOOT` the list read back is the one written, and the swipes give the same pages | high (emulator) |
| Card ceiling | 8 entries: property `0x32` is 8 x 36 B plus wrap (290 B, saved as is), the 0x906D set refuses a count over 8, and the layout walks at most 8. On stub 69 pages, widget cards and the stock screens share them. Stub 70 keeps the pages out of it ("Page list" below) | high (disassembly above, 0x906D) |
| Stock bind in the emulator | after `AT SETSECRET` on a running watch the stock's 0x8047 check fails ("check random fail") until a reboot: it keeps the secret it read at boot. The e2e driver reboots once before its first stock command | high (UART) |

### Page list (stub 70, loader 14, Watch 3 Pro)

The pages leave the card list: the stub keeps its own list (`wp2_core::pagelist`, `/NAND:/wp2apps/pages`) and adds the
pages to the pager's ids when the face lays out its neighbours (`firmwares/fmc/wp3-stub/src/pager.rs`). The stored
record stays stock, so stock firmware reads it.

| What | Finding | Confidence |
|---|---|---|
| CardList | `0x100949DC (u16 *ids, u32 max) -> count`: reads property `0x32`, at most `max` and 8 view ids. Called from the two pager builders `0x10044CE0` (bl at `0x10044D20`) and `0x10044F4C` (bl at `0x10044F76`, which flips `0x38003259` between the records) | high (disassembly) |
| Pager records | `0x3800187C` and `0x380018A8`: `{u8 0, u8 3, u8 count, u8, u16 *ids (+4), u8 *flags (+8), u32 *args (+0xC)}`. The builders write the face (0x10) at `ids[0]`, call CardList for `ids + 1`, store count + 1. Stock arrays: ids `0x38002E6C` / `0x38002E7E` (9 u16), flags `0x1023AA0E`, args 0 | high (disassembly, RAM reads) |
| Index to view | `0x1019E04C`: index < count gives `ids[index]`, count and count + 1 two extra ids at record `+0x12`. The view cache's state is at `0x3805CE4C` (`+0` record, `+4` a bit per created index, `+0xA` current index, s8) | high (disassembly) |
| View flags | the view cache's create (`0x1019E2B8`) ORs `flags[index]` and 0x40 into the new view's flags. The stock array is `20 00 00 00 00 00 00 00 00` and then `*** JX APP Firmware Version`: from index 9 the flags read `0x2A`, whose bit 3 makes the view floating, and the second floating view is refused ("view N only 1 floating view allowed", `0x101A2FC2`). Seen with 6 stock entries and 6 pages: index 10 opened as floating (flags `0xEB`), 11 and 12 refused, the swipe stuck. The stub gives each record a flags array of 33 (the stock 9, then 0) | high (disassembly, UART) |

## Stock watch faces over BLE: set active, delete (0xFFFF9055)

For FMC Companion (tap = make active, context menu = delete). Ghidra (`scripts/recon/decomp`) on the BLE dispatcher
`FUN_100D343C`, its `0x9055` handler `FUN_100D3138` and `WFManager.c` (`0x100DC500..0x100DE900`); checked on the
emulator (stock paired NOR over netsim, 2026-11-18): get, set active, drop an id.

One command does both: **`0xFFFF9055`**, the phone side of `0xA055`. Session-encrypted like any stock command (sent
on the command characteristic in the emulator run). Payload, ids **LE**:

| op | payload | effect | reply |
|---|---|---|---|
| get | `00` | `sync_watch_face_info` (`FUN_100D2D5C`) | `0xA055` list, as after auth |
| set | `01 ‖ idx ‖ cnt ‖ 00 ‖ cnt × u32 id` | `WFManager_SetWatchFaceListForBle(idx, cnt, ids)` `0x100DE6FC` → pending opt 2 → `_SetList` in `FUN_100DE10C` | `0xA055` with the single byte `00` |

The `0xA055` list is `01 ‖ idx ‖ cnt ‖ 07 ‖ cnt × u32 id`: byte 1 is the **active index** (`WFM GetList idx:%u cnt:%u`,
`FUN_100DE67C`: `*(u8*)0x3801AE55`), byte 2 the count (at most 10), byte 3 the constant 7 (`FUN_101B91C8`). Every
entry of the watch's list is sent; records are 16 B from `0x3801AE5C`.

`_SetList` walks the sent ids in order and keeps those already in the watch's list, in the new order; the active face
becomes the sent entry at `idx` (index into the **sent** list; 0 if that id is not on the watch). It then saves the
list (`FUN_100DD16C`) and reloads the face. Consequences:

- **Set active**: send the current list unchanged with a new `idx`. Emulator: `idx 0 → 1` gave
  `WFM _SetList … Opt ret:0`, then `WFM Load Idx:1, Id:274` at once, and the next get returned header `01 01 06 07`.
- **Delete**: send the list without the id (and `idx` of the face that should stay active). Emulator: dropping 280
  gave `cnt 5` in the next get. The list entry goes at once; a downloaded face's `.wfc` stays on NAND until
  `WFManager_DelRubbish` (`FUN_100DCFEC`, deletes `/NAND:/*.wfc` whose id is not listed) runs at boot (`0x100E0F2E`)
  or at the next upload init (`0x9063` `0x100EBB4A`, `0x9075` `0x100EBEAC`). Built-ins (`273 274 275 276 277 280`,
  table `0x101F3D54`) are never deleted from NAND, only unlisted.
- Ids not on the watch are ignored: the command cannot add or bring back a face. The reply is `00` even when nothing
  matched (all unknown ids leave the list as it was), so read the list again to confirm.
- `0xFFFFFFFF` in the list is the photo ("album") face, not a separator: `FUN_100DC534` returns kind 1 for `-1`,
  0 for the six built-ins, 2 for downloads. Keep it in a set list like any other id.

Other paths:

- Gadgetbridge's `WATCHFACE` `0x009F/0x0001` does **not** change the face: the dispatcher (`0x100D52AE`) only logs
  `set wf id:%d` with `payload[0] - 1` and answers an empty `0x009F/0x0003`. `0x009F/0x0002` sends the `0xA055` list
  (`FUN_100D2D5C`), like `0x9055 00`.
- Delete through the upload flow (`0x9075` with `new_wf_id = 0`, cmf-watch-utils `protocol/ble.md` §4.1, verified on
  hardware) still needs the data phase; `0x9055` needs none.

| Claim | Confidence |
|---|---|
| `0x9055` layout, set active, unlist | high (static + emulator, built-in faces) |
| `0x9055 00` on hardware | high: 2026-11-18 a real watch answered `01 03 06 07` + six downloaded ids (all > 2³⁰): downloaded faces **are** listed, no `0xFFFFFFFF` when no photo face is installed |
| Set active on hardware | high: same list with `idx 3 → 4` and back, reply `00`, header followed, the face on screen changed (owner) |
| Downloaded face: unlisted, then its file deleted at boot / next upload | medium (static only) |
| `0xFFFFFFFF` = photo face | medium (static) |
| `0x009F/0x0001` is log-only | high (static) |

Not yet tried on hardware: unlist (delete); a set while the watch is in face edit mode (`WFM in EditMode` suggests the
handler waits for it); dropping the active face (the code takes the entry at `idx`, so pick another `idx`).

## Period tasks

The stock's own scheduler for work that must run in deep sleep (alarm clock, step and weather updates). Stub 28 keeps one
entry in it for the apps' alarms (`fw/wp2-stub/src/alarm.rs`). JX402 `1.0.0.73`.

| What | Finding | Confidence |
|---|---|---|
| Table | `0x3800FC08`, 20 entries × `0x28` B: `+0` priv, `+4` process(now lo, now hi, entry), `+8` check(same) → due, `+0xC` timeout(same) → ms to the next run, -1 = none, `+0x10` period, `+0x18` u64 last run, `+0x20` flags (bit 0 used, 1 the counter's base, 2 run once now, 3 due) | high (static) |
| Register | `0x101B9F08(ops *{process, check, timeout}, priv, period)` → `0x100E5EE0`: an entry with the same process is cleared and set again, then the runner is kicked. Any thread (no lock: the runner may look at a half-set entry, as with the stock's own) | high (emulator) |
| Runner | work `0x100E5C58` on a work queue, not the UI thread: takes wake lock type 0, runs the due entries at priority 6, asks each for its timeout, sets the hardware alarm `ALARM8HZ_0` to the nearest (at most 300 s; `period_task_set_timeout_ms alarm_msec N` on UART) | high (static, emulator) |
| Clock | `0x100E5B58()` → u64 ms from the PMU's 8 Hz counter, which runs in deep sleep | high (static) |
| Interrupt | PMU notify 5 → `0x101212F8(dev)`, dev = `**0x100E5DDC` → the runner again. The emulator counts the 8 Hz clock but never raises the alarm (the stock's planned runs do not come either) | high (emulator) |
| From a dark screen | a full wake lock (`0x101B59A8(id)`), then `OPEN_VIEW` from the runner: the view is laid out, `Exit S1`, `display blanking off` | high (emulator, S1); deep sleep not checked |
| Alarms over a reboot | stub 45: `/NAND:/wp2apps/alarm.cfg`, 24 × u32 UTC seconds (`0x100C148C`), read at the first face's load: the RTC runs through the reset and the time zone is loaded by then | high (emulator) |
| Message time | `0x100C148C()` → now as the message record has it (the ANCS parser `0x10052A64` writes it big-endian at `+2`); app type `0xFF` = an app without its own icon | high (static) |

## Battery level over Bluetooth

Stub 45 (`fw/wp2-stub/src/bat.rs`, PR #117). JX402 `1.0.0.73`. The stock always answers 100 %.

| Item | Finding | Confidence |
|---|---|---|
| Service | the static GATT table has the Battery Service at handles 16–19 (entry `0x101DF304`: attributes, count); the stub's has three attributes more (Battery Level Status `0x2BED`), so every later handle moves by 3. A host that kept the old handles over the update has to look again: Service Changed (`0x2A05`) is there; iOS copes, a bonded Android phone is not tried | high (emulator), medium (phones) |
| Report | the battery check calls the stub at `0x1014A4FE`: it notifies a changed level or state, and sends the level over HFP | high (emulator: BLE), HFP not seen here |
| Level | the watch's own percent `0x101CE6FC`, charger state `0x101CE702` (1 discharging, 3 charging, 4 full), plugged `0x101CE70E` | high |

## App crashes

`fw/wp2-loader/src/crash.rs`, loader only (no stub change). Before it, a CPU fault of an app rebooted the watch, and
with that app as the face or a page every boot did it again (emulator: 4 boots in 40 s with `crash-probe` as the face).

| Item | Finding | Confidence |
|---|---|---|
| Vector table | VTOR = `0x2FFB4A00` (SRAM, writable), copied from app.bin `+0x200`. HardFault, MemManage, BusFault and UsageFault all go to `0x10105C2C` (Zephyr `z_arm_fault`: r0 = MSP, r1 = PSP, r2 = EXC_RETURN → `0x10105984`), which flushes the storage, logs and resets the watch | high (static + emulator) |
| Catch | while an app runs the four vectors are the loader's. A fault from thread mode on the process stack, with PSP inside the app's thread buffer and BASEPRI 0, gets its CFSR/HFSR bits and the pending lazy FP save cleared and returns to a fresh frame at the top of the app's stack, which parks the thread with exit code -1000. The UI tick then stops the app as for any exit. Any other fault goes to the stock handler with its registers as they were | high (emulator, both models) |
| Not covered | a fault on another thread (stock LVGL code on something the app gave it), a stock assert or heap panic, memory the app broke before it faulted, a stock lock the app held inside an API call | - |
| Auto-start guard | the face and a page start with the watch. `/NAND:/wp2apps/face.grd` and `page.grd` hold the flag of `wfguard.rs` (the same stages and rules), id = the package's body checksum. Written only for a start in the first 120 s after boot, so later starts cost no NAND write; deleted after 65 s, or when the view goes away. A refused face: `face` is deleted and PRELOAD fails, so the stub shows the stock face. A refused page: PRELOAD fails, the flag stays | high (emulator) |
| Back to the stock face | the stock's `0x1005DAAC` (enter clock, no arguments) from a one-shot `lv_timer`, a jump 16 → 16 | high (emulator) |

Tests: `tests/test_crash_e2e.py`. Not yet on hardware.

## Watch face boot guard (stub 9)

A face that faults the stock while it loads at boot made the watch loop: fault, panic, reboot, the same face again
(the DataPulse port of cmf-watch-utils `runs/bootloop-repro/`: 6 boots and 5 faults in 60 s, HARD FAULT on
ui_service ~0.15 s after `WFManager_Parser enter`; sometimes a hung parser and the 11 s watchdog instead). The
logged pc `0x100EEB46` is not the cause: it is the assert in `0x10199CC8` (a k_mutex taken in an ISR) that the fatal
handler's own storage flush (`0x100C6234`) hits, so the first fault is masked.

| Item | Finding | Confidence |
|---|---|---|
| Boot path | `WFManager_Init` (`0x100DE020`, once; callers `0x100676FE`, `0x1006E3CC`, `0x100B1924`, `0x100B2352`, all UI views on ui_service) → `WfmPara_Load(0x3801AE50)` (`0x100DEB34`, its only call `0x100DE068`) → `WfmCheck_CheckFast` per id (`0x101B92E2`) → active entry → `WFManager_Load_ByIdx(-1)` → `WFManager_Parser` | high (static + UART) |
| WfmPara | 0x80 B: magic `0x3DAFB58D`, u8 count +4, u8 active index +5, u8 att +6, u8 kind +7 (0 built-in, 1 photo, 2 download), u32 active id +8, 16-B entries from +0xC (u32 id, u8 att from the wfc header +0x17), checksum +0x7C. `WfmPara_Load` copies it from the RAM mirror `0x3800BC9D`, `WfmPara_Save` (`0x100DEBC4`) back (asserts on count 0) | high (static + emulator) |
| Persistence | the mirror is inside data_storage type 1 (`0x3800ACD0`, 0x12F8 B, NOR ring at 0x488000, table `0x101F2C78`). `0x101B5A6E(type, -1)` writes a record. Type 1 is written only by `0x100C6234` (power-off `0x10148C60`, menu reboot `0x10148CF4`, `0x101CE678`, the fatal handler) and the factory reset. `AT REBOOT` and a watchdog reset go straight to `0x100EEFF4` and lose a list change: in the emulator a `0x9055` unlist was gone after `AT REBOOT` | high (static + emulator) |

The guard (wp2-core `wfguard.rs`, the same code for both models; stub header version 2, fields 9..13) keeps
`/NAND:/wp2wfgrd`: 12 B `'G', stage, deaths, 0, u32 id, u32 clock` (UTC seconds when it was set; 8 B without it before
stub 45), for the active face only.

| Stage | Set by | A boot that finds it for the active face |
|---|---|---|
| 0 picked | a list save that changed the active id | no death: loading |
| 1 loading | boot, or the parser getting a picked face | falls back at once |
| 2 loaded | `lv_timer` 3 s after "loading" | a death; the 3rd in a row falls back |
| no file | `lv_timer` 65 s after "loading" (covers the first minute tick); power off, menu reboot, OTA reboot | loading |

Since stub 45 a flag that was set 65 s ago or earlier by the RTC counts as no file, whatever its stage: glances of a
few seconds never let the 65 s `lv_timer` run out, so three unrelated restarts in as many days used to cost the face
(issue #123). A clock that was never set or went back, and an older stub's flag, keep the table's rules. The clock is
`0x100C148C()` (Watch 3 Pro `0x100B3CCC()`). A hung face cannot pass as one that ran: the watchdog resets after 11 s.

A flag of another id is stale (the change to that face was lost with the reset) and is replaced. A fallback makes the
next listed built-in after the bad one active, round the list (with none listed the active entry becomes the next of
the model's built-ins), saves and writes data_storage type 1 to NOR. The bad face stays listed and on NAND: the phone
deletes it (`wf-delete`) or unlists it (`0x9055`).

Why two timers and not one: `lv_timer`s stand still while the screen is off, and the screen goes off 5 s after boot by
default. Measured (stub, gdb on `lv_timer_create`): a 2 s timer ran, an 8 s timer had not run by S3BT, 6 s into the
dark. A single 20 s timer therefore left the flag until the next wake, and any reset before it cost the user's face.

Hook sites (`GUARD_WP2`, `GUARD_WP3` in `src/wp2apps/firmware.py`), each a replaced `bl`:

| Hook | WP2 1.0.0.73: site → stock | Watch 3 Pro 1.0.1.77: site → stock |
|---|---|---|
| boot: the list is final (saved or default), the face not loaded | `0x100DE098` → `0x101B93B6` | `0x100D6E20` → `0x101D5A02` |
| saved: face list editor | `0x100B2264` → `0x100DD16C` | `0x100A5D84` → `0x100D577C` |
| saved: `WFManager_Load_ByIdx(idx)` | `0x100DD1F6` → same | `0x100D5804` → same |
| saved: `WFManager_SetCurrIdxForUi` | `0x100DD42E` → same | `0x100D5A5A` → same |
| saved: `WFM PendHandle` (phone's set, list, upload) | `0x100DE1E8` → same | `0x100D6F78` → same |
| parse: `WFManager_Load_ByIdx` loads the active face | `0x100DD2A6` → `0x100DC3C0` | `0x100D58B2` → `0x100D48B4` |
| power off | `0x10148C9E` → `0x1014A8FC` | `0x10155226` → `0x101570C0` |
| menu reboot | `0x10148D32` → same | `0x101552C8` → same |
| OTA forced reboot | `0x101CE678` → `0x100C6234` | `0x1015533A` → `0x100BA94C` |

The boot hook is not at `bl WfmPara_Load` (`0x100DE068`): the default list does not exist there yet. The save inside
`WFManager_Init` (`0x100DE092`) is left alone: it would overwrite the flag before the boot hook reads it.

Cost per boot: two small file writes and one unlink; the same per change of face; one failed open per face parse; one
NOR record (type 1) per fallback.

Emulator (preview.10 QEMU, `tests/test_wfguard_e2e.py`, DataPulse over `local273.wfc`, the default face):

| Run | Boots | Faults | Result |
|---|---|---|---|
| stock app.bin, `--watch-face` (cmf-watch-utils `runs/bg-base/`, 30 s) | 4 | 3 | loop |
| `runs/e2e/wfguard-220617/` | 7 | 2 | boot fault → 274; 273 picked over `0x9055` with the screen off, one fault at the wake → 274; unlist; `AT REBOOT` counts a death; menu and OTA reboots do not |
| `runs/e2e/wfguard-dark-221240/` | 4 | 0 | three resets with the screen off: 273 kept twice, the third boot also lost the saved list, the default one falls back to 274 |

Not covered:

- a face that faults later than 65 s after its load;
- one that hangs the watch before the guard's boot hook (the list check reads the face's header) or in the stock's
  list editor preview;
- the photo face and new content under the id that is already active: picked at run time they are not armed by the
  parser and cost one more fault;
- three hard resets in a row, each within 65 s of the last load, fall back without need, and so does one reset in the
  3 s after a load; a clock set forward in that time spares a bad face one death;
- `AT REBOOT` counts as a death (kept on purpose: it is a way out of a hung face);
- if NAND does not take the flag there is no guard;
- four of the nine sites never ran in the e2e, on either model (checked against the stock bytes only): power off and
  the saves of the list editor, `Load_ByIdx(idx)` and `SetCurrIdxForUi`, so a face picked on the watch itself;
- an already stuck watch: it needs the patched firmware first;
- hardware.

### Watch 3 Pro (jx402_08 1.0.1.77)

Re-derived from the stock app.bin (sha256 `815a21fc…`, as cmf-watch-utils `wp3-stock`) by matching the WP2 functions
and their log strings; the code is the same shape with other addresses. `firmwares/fmc/wp3-stub` (header `WP3S`, version 1,
five hooks) holds only the guard, appended at the end of app.bin (`0x102BD280`); `wp2apps firmware --model wp3`
patches the sites above and fixes ACTH, `wp2apps ota-image --model wp3` (`make fw-ota-wp3`) puts it into the stock
image. The stock data and the calls are in wp2-core `wfguard.rs` (`WP3`).

Header version 2 (loader port milestone M1) adds an "Apps" entry to the stock app
list and the stub's own view: two more hooks for the List and Grid styles' update handlers (rodata `0x10215A68`,
`0x10215948`, stock `0x10047351` / `0x10046D99`; adapted from jimhooker's MIT `wp3-applist.patch`), then the view proc
and the view's name. `add_stub_wp3` copies the view table (20-byte records, `0x1000050C..0x1000136C`) after the stub,
appends `{name, proc, 0, u16 0x147, 0x102, 466, 466}` and repoints `0x101A1304`/`0x101A3194` (start) and
`0x101A1308`/`0x101A3198` (end). View 0x147 is a free wake-lock id (msgbox ids 0x118..0x146 double as wake ids); app
pages will be 0x151 and up, above the wake bound 0x150 (wp2-core `model.rs`, `menu_view`). Every address the stub
uses comes from `model::WP3`.

Apps in the Grid: the grid layout fills a 30-pointer object array (`applist_grid_objs`, data `+0x16C`) directly
followed by the container (`+0x1E4`) and the count, and the place function `0x101C70EB` reads one pointer per child
of the container. The Apps icon takes the slot of a hidden optional entry, so with all three optional entries shown
(27 + 3 = 30) the Grid has no Apps icon; the List keeps its row. The icon blocks (List 96 px ≈ 28 KB, Grid 160 px
≈ 77 KB) and the menu's state come from the ResFbHeap through wp2-core `port::alloc`, which checks the free list
first: the stock allocator never returns NULL (see "JHeap never returns NULL" above), so a direct call on a low heap
resets the watch, while a failed check only leaves the entry out.

Header version 3 adds the install channel: a boot hook at `bl stock_heap_init` (`0x1019C646`; StubRam = the top
4 KiB of the ResFbHeap, whose size literals `0x1019C654`/`0x1019C700`/`0x1019C76C` go from `0x636B00` to `0x635B00`,
StubRam at `0x3871ECC0`) and a hook at `bl read_payload` in the BLE dispatcher's default branch (`0x100C253A`,
frame in r4). The protocol is the WP2 one with two differences: DATA is `0x90A9` (the stock dispatcher sends
`0x90A2` to its Do Not Disturb handler `0x100CD7EC`, never to the default branch), and the StubVersion reply has a
seventh byte, the model (2; a WP2 stub sends 6 bytes, which hosts read as model 1). `wp2apps` picks DATA from that
byte. Until a loader is installed, MSG and PUSH answer NO_APP.

Loader (milestone M2): `wp2-loader --features wp3` builds the same source for the Watch 3 Pro; `src/plat.rs` maps
every stock name to `model::WP3` (fs/heap/load through wp2-core `port.rs`; lv_obj_t 0x30 offsets; suspend 0xCA / wake
0xCB; keys 0x1E / 0x1F / 0x04000001 / 0x71; wake id 0x147; AOD msgbox 0x136; time from the UTC API). The package
records the model in header byte 0x38 (2; reserved and zero for WP2, so a WP2 stub refuses it, and the WP3 stub
refuses a loader without it). The stub's view 0x147 loads slot L as the WP2 stub's view.rs does and shows a
placeholder ("No loader installed") when it cannot. The stock music tile remains unsupported on this model (M3); widget
cards and app pages came with stub 32 ("Watch 3 Pro (1.0.1.77): widget cards and app pages").

| Item | WP2 1.0.0.73 | Watch 3 Pro 1.0.1.77 |
|---|---|---|
| `WFManager_Init` | `0x100DE020` | `0x100D6DAC` |
| `WfmPara_Load` / `WfmPara_Save` / face att | `0x100DEB34` / `0x100DEBC4` / `0x100DC6B0` | `0x100D7990` / `0x100D7A24` / `0x100D4C70` |
| WfmPara | 0x80 B at `0x3801AE50`, 7 entries; mirror `0x3800BC9D` | 0xF0 B at `0x38026CAC` (checksum +0xEC), 14 entries; mirror `0x3800F73A` |
| data_storage type 1 | `0x3800ACD0`, 0x12F8 B; write `0x101B5A6E` | `0x3800E1A0`, 0x2430 B; write `0x101D0ECC` (same veneer to `0x100B6B40`) |
| built-ins | `0x101F3D54`: 273–277, 280 | `0x10220810`: 274, 276, 275, 821–824 (ids −1…−3: photo and other kinds) |
| `lv_timer_create` / `_del` (user_data at +0xC in both) | `0x1013B10C` / `0x1013B1A4` | `0x10148E6C` / `0x10148F04` |
| `fs_open` / `fs_close` | `0x10107030` / `0x101071E0` | `0x10115F18` / `0x101160C8` |
| `fs_read` / `fs_write` / `fs_unlink` | `0x10107238` / `0x10107294` / `0x1010764C` | `0x10116120` / `0x1011617C` / `0x10116638` |

Unlike WP2, the 1.0.1.77 fatal handler's type-1 flush works (the list survives the fault, `cfgOk:1` at the next
boot). The DataPulse port does not fault 1.0.1.77 (it renders as 274), and no other faulting face is known, so the
e2e models one with gdb (`tests/e2e/wp3_badface.gdb`): 276 made active in the default list, a fault once
`WFManager_Init` or the parser gets it. The runs use cmf-watch-utils' `watch_face_preview` on the patched app (skips
the setup screens; boot 1 always reboots out of setup).

| Run | Boots | Faults | Result |
|---|---|---|---|
| stock app.bin + the model (`runs/wp3/stock-1/`, 60 s) | 6 | 5 | loop |
| `runs/e2e/wfguard-wp3-221323/` | 13 | 3 | every stage and hook kind: boot fault → 275; a pick costs one fault; menu and OTA reboots; stale flag; third death on a lost, default list; two bad built-ins in a row end at 275 |

Not covered beyond the list above: a face that really faults 1.0.1.77; OTA of the image (the emulator installs only
WP2's; this one is checked by unpacking it and by `fwkit verify`); the 3 Pro emulator profile is experimental
(synthetic storage layout).

## Watch 3 Pro faces (stub 12)

WP2 parses the faces of the Watch 3 Pro (jx402_08 1.0.1.77). DataPulse and Luminous Beam boot-looped on a
procedural widget, tag `0x82` with a `0x5C` child.

| Item | Finding | Confidence |
|---|---|---|
| Parser | `0x100DB1B4` reads `0x82` + `0x5C` on WP2 too and makes an item of kind 6; the widget type is the first u16 of the `0x5C` payload | high (static + emulator) |
| Type table | `0x101F3D6C`, 0x18 B per entry: u32 type, create, destroy, update, tick, optional. Types 0..3, then `0xFFFF`. The 3 Pro's (`0x1022082C`) has 0..7 | high (static) |
| Readers | five, all through a literal: `0x100DC38C` (update), `0x100DC78C` (destroy), `0x100DCBD4` (tick), `0x100DCC6C` (optional), `WFManager_Update` `0x100DD5AC` (create). Literals `0x100DC3BC`, `0x100DC828`, `0x100DCC40`, `0x100DCCD8`, `0x100DDE80` | high (image scan) |
| The bug | each compares the type with the entry, then stops at `0xFF`; the stock ends with `0xFFFF`, so an unknown type reads on past the table and calls the first value that matches | high (static + gdb) |
| Effect | 5, 6 and 7 fault (first fault of DataPulse: PC `0x10`, CFSR INVSTATE, LR `0x100DDE0B`). Type 4 never gets to the table: the parser drops it first (next row) | high (static + emulator + gdb) |
| Type 4 and the parser | `0x100DB1B4` looks the widget's first image up (`bl 0x101B7810` at `0x100DB378`) and returns -19 without one, before it adds the item. Rainbow Lollipop's widget has no images, so on the stock it is never created. The lookup reads the list at a fixed offset whatever tag 1's length: with a short tag 1 and a condition after it, it reads the condition's tag and length as a list, finds an image and the type goes on to the table, so such a type 4 faults the stock too, as does a type 4 with real images | high (gdb on the stock: parse returns -19, no create; the short tag and the images from FMC's synthetic faces, emulator 3/3 faults each) |

The stub's table (`fw/wp2-stub/src/wfproc.rs`, stub header version 3, field 14) replaces it through the five literals:
the stock's four entries, the stub's types 4..7, then `0xFF`. That entry has handlers that do nothing, as a face with
type `0xFF` matches it. A type that is not listed stays an empty object and the rest of the face works. Field 15 is
the stub's replacement of the parser's `bl` at `0x100DB378`: type 4 passes without an image, every other type goes to
the stock's lookup.

Emulator (preview.10 QEMU and ROM, profile `wp2-stock`, 45 s, `tests/test_wp3faces_e2e.py`):

| Face | Type | Boots/faults, stub 9 | Boots/faults, stub 12 |
|---|---|---|---|
| Cluster Clock (control) | none | 1/0 | 1/0 |
| Rainbow Lollipop | 4 | 1/0 (widget dropped) | 1/0 |
| Briqbot | 5 | 2/1 | 1/0 |
| DataPulse | 6 | 2/1 | 1/0 |
| Luminous Beam | 7 | 2/1 | 1/0 |

`tests/test_wfguard_e2e.py` puts the stock table back in its test image, as the guard needs a face that faults.

FMC's synthetic faces (made by its agent from the Lollipop original or from nothing, kept outside git), stub 12, 60 s,
`runs/wp3/tools/synth.py`:

| Face | Stock | Stub 11 |
|---|---|---|
| type 4, tag 1 of 18 B, then a condition | 3/3 | 1/0 |
| type 6, the same | 3/3 | 1/0 |
| type 4 with an image list | 3/3 | 1/0 |
| type 4, tag 1 of 20 B with the condition; the plain shape (controls) | 1/0 | 1/0 |
| 12 full-screen cf 28 layers: 2.6 MB as ETC2, 7.8 MB as the cf 5 the stub makes of them | | 2 boots: `MllcFailedHook` (ResFbHeap 6.5 MB, 96 % used), the guard falls back to 274 |

The stub holds a cf 28 image as cf 5, three times its packed size, and leaves the memory check to the stock: such a face
runs out of ResFbHeap like a cf 5 face of that size, and the guard takes it off at the next boot. FMC counts cf 28 as
cf 5 against its memory budget before an install (fmctools/fmc #116).

### Type 6, DataPulse's panels

The u8 at `0x5C` payload +0x14 picks the panel; the images come from the list of the widget's tag 1 (88 for the
weather, 13 for the others) through the stock's `0x101B94A2`, freed with `0x100DBB00`. wp2-core `wfproc.rs` turns the
data into images and rectangles (host-tested), the stub makes the objects and rebuilds them when that list changes.
The layout was read from the 3 Pro (create `0x100D7FC8`, update `0x101D5CFC`); the data is the WP2's:

| Panel | ux2sys | WP2 layout | 3 Pro |
|---|---|---|---|
| 0 weather, 4 hours | `0x14` (copy, 0x1B0 B) | start hour +2, current code +0xC and temperature +0x10, 24 x {i32, u8} from +0x98, city +0x158; read as the stock card `0x100ACB20` does. 12 h: `0x7C`, Fahrenheit: `0x7D` | same block; its getter shifts the hours, `0x82` and `0x83` |
| 1 heart rate | `0x0D` (pointer) | 4 B per hour +0x120, max +0x180, min +0x181 (`0x1006F940`) | +0x5A0, +0x600, +0x601 |
| 2 SpO2 | `0x17` (pointer) | 2 B per hour +0x30 (`0x10084220`); the day's range is computed from them | the getter also fills +0x60, +0x61 |
| 3 stress | `0x80` (pointer) | 2 B per hour +0x31 (`0x100AEB18`) | `0x86`, same layout |
| 4 sleep | `0x16` (pointer) | valid +0x5E, start and end +0x64, +0x68, stages from +0x6C, count +0x1FC (`0x100E278C`) | same |

The 3 Pro's property numbers and offsets must not be reused: `0x86` is another block on WP2 and the heart rate's
offsets point past the WP2's.

Emulator evidence (frames in the ignored `runs/wp3/frames/`, the vendor's images are not committed):

- without data the two panels that show by default match the 3 Pro 1.0.1.77 pixel for pixel (lit-pixel IoU 1.000 at
  the 2 px x shift that the whole face has between the two emulated models);
- each of the five panels drew synthetic data put into RAM over gdb, 1 boot and 0 faults each;
- 20 switches to 274 and back over `0x9055` (destroy and create at run time): 1 boot, 0 faults.

### Types 4, 5 and 7

| Type | Face | What the stub does | Input |
|---|---|---|---|
| 4 | Rainbow Lollipop | lights the ring under the finger up: 14 rings 4 px wide, 16 px apart | press, release |
| 5 | Briqbot | plays a clip at 33 ms per frame (frames 0..39, 40..89, 90..158) and holds its last frame, a tap starts the next clip. One decoded frame is kept | tap, `lv_timer` |
| 7 | Luminous Beam | percent of the calorie goal in three rotated digits | ux2sys `0x33` +8 (goal), `0x15` +0x1A4 (today), as `0x10081AA4` reads them. The 3 Pro's goal property `0x36` has no getter on WP2 |

Emulator: a press lights the ring (`test_lollipop_ring_lights_up`), three taps went through the robot's clips, Luminous
Beam's `0%` sits where the 3 Pro draws it.

### Image format 28 (ETC2)

Format 28 of the 3 Pro's faces (Vive Lite's hands, time and day, Briqbot's dial) is ETC2 RGBA8 with EAC alpha, 16 B per
4x4 block, LZ4-packed: the 3 Pro maps it to its internal `0x15` (`0x101D5256`) and draws it as it is. WP2's map
`0x101B8FD2` leaves it 28, a format it cannot size or draw. The stub (`fw/wp2-stub/src/wfimg.rs`, decoder in wp2-core
`etc2.rs`, written from the Khronos specification) turns it into cf 5 while the face loads:

| Call | In | Stub, header version 3 |
|---|---|---|
| `0x100DB7B6` `bl 0x101B8FD2` | image loader `0x100DB750` | field 16: 28 becomes 5 |
| `0x101B8E5E` `bl 0x101B8FD2` | header reader `0x101B8E28`, whose format the items are drawn with | field 16 again |
| `0x100DB9F0` `bl 0x101822C0` (LZ4) | image loader | field 17: if the file's format is 28, unpack the blocks to a temporary buffer and decode into the cf 5 one |

The decoder agreed with an independent one on 200,000 random blocks (one per colour mode is kept as a test).

In the emulator such a face needs the decoded images' hashes in the texture index: the VG-Lite model of cmf-watch-utils
tells packed RGB565 + alpha from ARGB8888 by SHA-256 of the texture only, and the face import lists cf 5 resources
alone. Without them the decoded images show as noise although RAM holds the right pixels. The e2e adds them
(`etc2_textures`). On hardware the memory layout is the stock's cf 5; not tested there, nor is the decode time
(456x456 at most in the test faces).

### Data sources and the colour theme

| Item | Finding | Confidence |
|---|---|---|
| Table | WP2's dispatcher `0x100DAA90` has sources 0..0x8D, the 3 Pro's (`0x100D2A78`) 0..0x9D | high (static) |
| 0x1B, 0x42, 0x8A, 0x8B, 0x8C | on both, the handlers do the same (SpO2 +0x68, sleep +0, two weather fields, stress), each build with its own offsets | high (static, both decompiled) |
| 0x99 | the active face's theme number; Eleginn picks its background with it. The stub answers it from WP2's own getter `0x100DD56C` (index `0x3801AE55`), 0 without a theme. Hook: the dispatcher's error branch `0x100DAACC`, header field 18 | high (emulator: the dispatcher called directly). The face not seen: its original stops the emulator on A8 |
| 0x93 | sleep (ux2sys `0x16` +2). No tag 1 of the test faces uses it; not implemented | medium (static + scan of tag 1) |
| Palettes | a themed layer stores a colour number. WP2 has 10 colours (`0x101FF59C`), the 3 Pro 7 (`0x10235316`): 3 Pro 0, 1, 2, 3, 4 are WP2 0, 2, 4, 5, 6; 3 Pro 5 (`0xF719`) and 6 (`0xD73A`) are not in WP2's | high (static) |
| Default theme | `0x100DD56C` gives ids `0x111` and `0x114` a default theme (1 and 3) before the face's own. A face imported over 273 in the emulator gets theme 1 | high (static) |

The stub does not touch the palette: WP2's own faces use the same numbers and nothing in a face says which build it is
for. Colour numbers are for the converter to remap. Colours that differ from the 3 Pro in the emulator (Duskscape's
minutes, Cluster Clock, Citrusdash) were not each traced to this.

JPEG layers (format 1) need nothing: WP2's loader decodes them (Briqbot's 160 frames, Vintage Pointe's two layers).

### All test faces, stub 9 against stub 12

24 files (the 3 Pro originals and their `port_wp3` ports), 45 s each, profile `wp2-stock`: the five files of DataPulse,
Luminous Beam and Briqbot went from 2 boots/1 fault to 1/0, none of the others changed. Five stop the emulator with
either stub, neither for a reason in the firmware patch:

| Files | Stop | Needs |
|---|---|---|
| Citrusdash (2) and Eleginn, originals with A8 images | compatibility ROM, GUI API slot 12 (`0x70A0` + 0x30), called from `0x101006E4` | the slot in cmf-watch-utils' compat ROM. The SDK names it `p_sw_transform_config`; the real ROM was not read |
| Spinnin' Dials (2) | write to `0x40070504` (VG-Lite) | a VG-Lite model in cmf-watch-utils |

Not covered: hardware, real health and weather data, an upload of such a face, the A8 and VG-Lite stops above, colour
parity with the 3 Pro, the calorie digits with data (host-tested only).

## About page label (`<version>-<firmware>`)

Purpose: custom firmware is easy to tell apart on the watch itself. Settings > About shows `1.0.0.73-fmc` /
`1.0.1.77-fmc`, while every machine-readable version stays stock: `AT GETVERSION`, the BLE version replies and the
OTA version code (`ota.xml`, not in app.bin), so the phone apps and the update path see a stock version.
`wp2apps firmware` adds it by default (`--label NAME` for another firmware, `--no-label` keeps the stock page;
`--motor-only` never has it). `wp2apps build` labels a firmware with its folder name (docs/firmwares.md).

`wp2apps/aboutlabel.py` finds the sites by signature, each step refusing unless it finds exactly one match, so it
carries to later stock releases (the addresses below are for these two builds only):

| Step | WP2 1.0.0.73 | Watch 3 Pro 1.0.1.77 |
|---|---|---|
| version string: the only `N.N.N.N\0` with pool references | file `0x203A35` | file `0x23AA9A` |
| info fill `movs r2,#0x14; ldr r1,=version; add.w r0,r4,#F; bl`: field F of info record `0x11` | F = `0x3F`, pool word `0xE1B2C` | F = `0x49`, pool word `0xDB7DC` |
| `about_view` record in the view table (view `0x4E`), its proc | `0x10001340`, `0x100BF9F9` | `0x100012E0`, `0x100B3185` |
| near the proc: `add r1,sp,#B; movs r0,#0x11; bl get_info`, then `add.w rD,sp,#(B+F)` | `0x100BFCB8`, `add.w r1,sp,#0x4B` at `0x100BFF60` | `0x100B2BFC`, `add.w r3,sp,#0xD1` at `0x100B2E00` |
| format pool word (only when rD = r3, after `ldr r2,=fmt`) | none (r1 goes straight to the label) | `0xB2F38`, `"%s\n(%s %s)"` |

Patch (`firmware.add_label`, appended after the stub, then the ACTH is fixed): with a format word, the word points
at an appended `"%s-fmc\n(%s %s)"` (data only; `snprintf(.., 0x80, ..)` has room). Otherwise the page's `add.w`
becomes `bl thunk`, thunk `ldr rD,[pc,#0]; bx lr; .word "<version>-fmc"` (the page called the info getter just
before, so its lr is saved). The info pool word is never patched: it feeds `AT GETVERSION` too (tried in the
emulator: `GETVERSION:1.0.1.77-fmc`). Emulator (virtual BLE only): both models show the label on the About page,
`AT GETVERSION` answers the stock version, and three boots each are clean.

## Emoji font (stub 30, docs/emoji.md)

| Item | Value | Confidence |
|---|---|---|
| Who opens it | `FUN_100DF9A0(lv_font_t *, path)`: for `/NAND:C/sans32.font` (`0x10201DEE`) `FUN_10185A38(font, "/NAND:C/emoji28.font")` → `FUN_10182950(path)`, then `FUN_10185BBC(font, 0x56D7, 0x1F53E)` | high |
| Path string | one copy at `0x10201DD9`; literals `0x100DFA14` (font open), `0x1006AA88` (message msgbox), `0x1009684C` (btcall), `0x101EACC0` (cache size table `{path, size}`: emoji28 `0x6000`, sans32 and font32M `0xA000`) | high |
| Split | code points above `0x1F2FF` (`0x10185BAC`) go to the emoji font (`FUN_10185ABC`), the rest to the text font | high |
| Open `FUN_10182950` | single object `0x380436F8` (`+0x48` open, `+0x4C` refs, `+0x30` index, `+0x34` count); `fs_open` at `0x101829A8`, size by seek to end, 16-byte header, `count · 16` index from heap `0x38002234` (`FUN_101825C4`), glyph cache `FUN_101827CC` sized by `FUN_10182770` (table by path, else min(file size, default)) | high |
| File mapping | `FUN_101D73AA` returns 0: pixels are read per glyph with seek + read (`FUN_10182C70`), never mapped, so the file may sit on the FAT | high |
| Stand-in | `FUN_10185BBC(font, 0x56D7, 0x1F53E)` after the open: text font stand-in U+56D7, emoji stand-in U+1F53E loaded into the cache (`FUN_10182C70`); a font without it logs `wrong default emoji code, not found` and its first glyph stands in | high (emulator) |
| When | once at boot (UART `open bitmap emoji font failed` at ~4.5 s when the file is missing; the font then has no emoji, nothing else fails) | high (emulator) |
| File calls | `fs_read` `0x10107238`, `fs_seek` `0x101072F0`, `fs_close` `0x101071E0` call `file.mp->fs` (`mp + 0x1C`): `+4` read, `+0xC` lseek, `+0x10` tell, `+0x1C` close, a null entry answers `-ENOTSUP`; `fs_open` sets `file + 8` (flags) and clears `+9`, `fs_close` clears `+4` and `+9`. Stub 30 serves its built-in emoji through such a table (docs/emoji.md) | high (code), emulator |
| Emulator | stock `emoji28.font` in the fixtures: 52 entries, 141 248 B, first `0x1F3BE`. A 54-entry font on `/NAND:/` opens after a reboot and the reader returns its pixels byte for byte (2026-12-17). A hand-made message popup (`FUN_100C45A4` + `msgbox_cache_popup(0x105)`) trips the virtual watchdog, with or without emoji; glyph pixels in the cache are not 64-byte aligned (`0x4006C020` stop) | high |

## Cinder: deleted stock apps

Cinder (firmwares/cinder) hides the stock app list rows outside `KEEP` (2 Heart Rate, 3 Blood Oxygen,
4 Active Score, 5 Activity, 6 Sleep, 7 Stress, 12 Music, 17 Stopwatch, 18 Timers, 19 Alarms, 23 Find My Phone, 24 Settings) and deletes those apps: their
views, their widgets and the Exercise videos. Static work on the stock 1.0.0.73 `app.bin` (capstone), checked in the
emulator (`tests/test_cinder_delete_e2e.py`). The code of the deleted apps stays in `app.bin`; nothing can reach it.

| Item | Finding | Confidence |
|---|---|---|
| Row targets | `0x101EAF40` `{icon, label, target}`: a target ≤ `0xF4` is a view id, above it a launch function. Functions: row 1 opens `0x6D`/`0x6E` (Exercise records), 2 `0x101D7EF8(…, 0xB2)` app_heart, 4 `(…, 0xE8)` vitality data, 5 `(…, 0x79)` activity, 6 `(…, 0xE9)` sleep data, 7 `OPEN_VIEW(0x9B)` stress, 8 `0xDA`/`0xD9` cycles, 9 `0xEB` world clock connect, 14 `(…, 0x5A)` weather. `drop_views` in firmware.toml names every view of rows 0, 1, 8–11, 13–16, 20, 21 (40 views) | high (static) |
| Missing view entry | with the entry taken out of the table, `OPEN_VIEW` refuses cleanly (`view(106) entry not registered`, returns −1), but the launch function `0x101D7EF8` (rows, widget taps) jumps the stack to the missing id (`jump 16 -> 233`): the face loses focus and touch does nothing until the crown resets to the clock. So the entries stay | high (emulator) |
| `gone_view` (stub header 6) | a dropped entry keeps its id and name, its proc becomes the stub's `view::wp2_gone_view` (desc 0): at PRELOAD it starts a one-shot `lv_timer` on the stock pop `0x101897FD` and returns 0. Both paths come back where they started within a tick: `jump 16 -> 106`, `jump 106 -> 16`; `jump 16 -> 233`, `jump 233 -> 16` (launch function called on `ui_service`) | high (emulator) |
| Other openers | a scan for `movs r0/r1, #id` before `OPEN_VIEW`/jump/`0x101D7EF8` finds the jumps to dropped ids (`0x45`, `0xD9`, `0xDE`) only inside dropped views' own code; `OPEN_VIEW(0xCD)` at `0x1005DCB0` is the launcher's side-key shortcut (Calculator); `OPEN_VIEW(0x6A)` at `0x1006C926` opens the Exercise list from outside. 22 call sites load the id another way (tables, presenters): `gone_view` covers them as well | medium (static) |
| Widgets | `wgt_reg` slots of deleted apps (`keep_widgets` leaves `0x00`, `0x01`–`0x18` and `0x5D` activity, `0x19`–`0x1E` heart rate, `0x1F`–`0x24` blood oxygen, `0x25`–`0x2A` stress, `0x2B`–`0x30` sleep, `0x36`–`0x3A` timer, `0x3F` and `0x41`–`0x43` stopwatch, `0x5E` active score, `0x44`–`0x47`, `0x5C` music) are cleared. A card then draws a red placeholder with the id for each (`wgt_reg not found, wgt_id:46`), so the list itself is pruned: the stub replaces CardList's read of property 0x2F (`bl 0x100E096C` at `0x1009B7F8`) with `card::wp2_cards_read`, which drops widgets whose slot is empty and view cards whose view is missing or has `gone_view` (`wp2_core::cards::prune`), then empty cards. The emulator's default list (`93,97 | 25,46,35 | 92,4,90/2 | 72,81,83`) becomes activity alone, heart rate with sleep and blood oxygen, the music and steps tiles (`CardList: 208 209 210`) | high (emulator) |
| Widget tap actions | ids 1–24 activity views, 25–30 app_heart (`0x101D7EF8`), 31–36 SpO2 `0x73`, 37–42 stress `0x9B`, 43–48 sleep `0xE9`, 49–53 and 97–98 weather `0x5A`, 54–58 timer `0x63`, 59–62 breathing `0x8C`, 63, 65–67 stopwatch `0x1C`, 68–71 no action, 72–86 phone call views, 87–91 Exercise `0x6B`, 92 music `0x90`, 93 activity `0x79`, 94 vitality `0xE8`, 95–96 cycles `0xDA` | high (static) |
| `/NAND:E` | the only path on it is `"/NAND:E/%d.ajs"` (`0x10218005`), read from three places between `sport_prepartion_view`'s desc and `sport_prompt_sel_view`'s (Exercise preparation, a dropped view); the other `"/NAND:E"` reference is the mount table (`0x101DF778`) | high (static) |
| Empty res_e | `ota-image --empty-res-e` (firmware.toml `empty_res_e`): res_e is a 64-byte SDFS with no files, byte for byte the empty SDFS the stock fixture NAND holds at `0x5BE9000` (`"sdfs.bin"`, count 0, size `0x40`). ota.xml: `file_size` the stored bytes, `orig_size` 64, `checksum` CRC32 of the raw bytes (as the stock: `0xA8749CF2` is the CRC of the unpacked res_e), `version` 5 → 6. The image is 17.7 MB instead of 56.9 MB; `fwkit verify` ok | high (static) |
| OTA decides per file | `0x1015A480` compares each file's version (`+0x1C`) and CRC (`+0x21`) with the watch's `ota_cfg` record: different in either → the file is written (`file %s need upgrade`), equal → `same file %s,needn't do upgrade`. Equality, not "newer": going back to FMC or stock (res_e version 5, its CRC) rewrites the videos | medium (static) |
| Empty res_e on a watch | the first version (res_e **version 6**, app.bin unchanged) left the owner's watch in recovery twice (2026-12-18): "Please connect to the app to upgrade again". At boot `FUN_10054DBC` sets `res_chk` (`_res_file_check` of `/NAND:C A B E K`) and `ver_chk` (`0x1015A84C`: each installed file's version against app.bin's table `0x101EAF18`, `{u8 file id, u32 version}` × 5: res_a 10 → `0x49`, res_b 11 → 1, font 12 → `0x3A`, res_e 14 → 5, sdfs_k 20 → `0x1E`); `FUN_10054CF4` (`system_app_launch: ota_fg = %d, res_chk = %d ver_chk = %d`) opens the upgrade screen when one is set. The OTA installer uses the same table of the **running** app: `res_ver_check file res_e.bin, file_ver:6, app_ver:5` → written; equal versions → `same file res_e.bin needn't` (the CRC does not matter). So Cinder's app.bin expects res_e 6 (`firmware.patch(empty_res_e=True)`) and the image carries 6 (`ota-image --empty-res-e` takes the version from the app, refuses an app that expects the stock one). Emulator, full OTA (`cmf-watch-utils emu ota --resources`, a local patch): res_e 6 with a stock app → after the install `ver_chk = 1`, the upgrade screen (the watch's failure); res_e 5 → boots, res_e skipped; res_e 6 with Cinder's app expecting 6 → `ota_cfg[3] res_e.bin ver 6`, boots to the face, `/NAND:E check ok, 0 ms` | high (emulator OTA + the watch's screen) |

Background features of the deleted apps (static, recon only): their popups are msgboxes in `notify_cont`
(`*_MSGBOX_ID` strings `0x10227511…`): `SEDENTARY`, `DRINK`, `GOAL_COMPLETE`, `SPORT_DETECTION`
(`sport_detection_msgbox_handler`), `SPORT_TARGET`, `FEMALE_HEALTH`, `ALARM_CLOCK` (`alarm_clock_msgbox_handler`),
`SPO2_WARNING`, `HR_WARNING`. Sedentary and drink reminders run from phone settings (`time_sedentary_ability`,
`drink_water_ability`, set over BLE with `linkFlag`); auto workout detection has its own switch (property read
`sport_detection_sw`, Settings `sport_detection_switch_view`). A popup's button that opens a deleted app now lands on
`gone_view` and comes back; the popup itself still shows. The sleep and activity algorithms (`algo_sedentary_*`,
`algo_sleep_*`) keep running from the sensors; the Activity, Sleep and Active Score apps show their data.

Space (recon only): the OTA writes only partitions the watch's own table has (`cannt found part entry for file_id`,
`file size > part max file size`); the table (NOR `0x1010…`: res_e 64 MB NAND at `0x2480000`, udisk 10 MB the
writable `/NAND:`, res_a 10 MB, font 12 MB, res_b 8 MB, fw0_temp 3.5 MB) is not in the OTA image. Giving res_e's
64 MB to apps means rewriting that table from code on the watch and reformatting udisk (installed apps lost), with
a brick risk if it goes wrong. A safer use of the freed area: res_e stays read-only but carries an SDFS of our own
(preinstalled apps or assets) written by the OTA as above. Built instead: a FAT volume past that SDFS, "res_e as a second FAT volume".

## res_e as a second FAT volume

Static (Ghidra, capstone) on WP2 `1.0.0.73` and WP3 `1.0.1.77`, then the WP2 emulator (2026-12-21). Built as
`/NAND2:` in Ember and Cinder: `firmware.patch(nand2=True)`, stub `nand2.rs`, `wp2apps volume`; e2e `tests/test_nand2_e2e.py`.
No partition-table change: the FAT lives in res_e's own 64 MB, past the SDFS res_e still carries.

| Item | Finding | Confidence |
|---|---|---|
| WP3 `/NAND2:` | `spinand_disk_init` `0x100F5910` registers disk `"NAND"` (partition `(2, 0x28)`) and `"NAND2"` (`(2, 0x0F)`, res_f) with one ops table; FatFs `VolumeStr` `0x1022FFB4` has a sixth entry `NAND2`; `fs_manager_init` `0x1015810C` mounts it at `/NAND2:`. Nothing res_f-specific | high (static) |
| Partition lookup | `partition_get(storage, file_id)` `0x100F727C` returns entry + 0x10: `+0xC` offset, `+0x10` size (bytes). res_e `(2, 14)`: `0x2480000`, `0x4000000`. Logs `found write part %d for file_id` on every call (not a write guard) | high (emulator) |
| NAND disk | stock `"NAND"` disk_info `0x380019E8` (udisk): `+8` name, `+0xC` sector size 0x200, `+0x10` start sector, `+0x14` count, `+0x18` ops `0x38001A08`. The ops read `0x100F4FA0`/write `0x100F4FD8` check only the record's own count, then address the spinand device at `(start + sector) << 9`: the logical space SDFS reads res_e from. A copy with res_e's start and count is a disk over res_e | high (emulator) |
| Disk calls | `disk_access_register` `0x100F4F08` (refuses a taken name), `disk_access_get_di(name)` `0x100F4EAC`, `disk_access_read(name, buf, sector, n)` **`0x101BB772`** (not `0x101BB778`, which is inside it: calling there faults), `disk_access_write` `0x101BB7A0`, `disk_access_ioctl` `0x101BB7CE` (5 = sync) | high (emulator) |
| FatFs names | `VolumeStr` `0x101FB1C0` and the diskio name table `0x101FB1D8`: NOR, NAND, PSRAM, USB, SD. Only NAND has a disk on WP2. Volume 3 (`"USB"` `0x1023C948`, words `0x101FB1CC`, `0x101FB1E4`) becomes `"NAND2"` by pointing both words at a string appended to app.bin (`firmware.NAND2_TABLES`); `fs_manager_init` `0x1014B7C8` uses its own table `0x101FB9C8` and still skips `"USB"` | high (emulator) |
| Mount | `fs_mount(fs_mount_t *)` `0x101077FC`: {`+8` type 0 = FAT, `+0xC` mount point, `+0x10` FATFS (0x250 B), `+0x20` flags}; -EBUSY for a taken mount point. The FAT mount op `0x10107A84` runs `f_mkfs` `0x101241C4` (FAT, SFD, 512 B work on its stack) on `FR_NO_FILESYSTEM` unless flag bit 0 (NO_FORMAT) | high (static + emulator) |
| Boot check | `_res_file_check` `0x100F5DF8` reads res_e's sector 0 (needs `"sdfs.bin"`), sums the entry table and each listed file's data, nothing else. SDFS header: `+0xC` count, `+0x10` total size (stock res_e `0x380DE00`, Cinder's empty one `0x40`) | high (emulator) |
| FAT over SDFS data | stock res_e (19 videos), FAT at +16 MiB: the next boot fails `/NAND:E check`, `res_chk` set, the "upgrade again" screen | high (emulator) |
| FAT past the SDFS | empty SDFS, FAT at +8 MiB (56 MiB): format in the BLE thread (`wewear_read`, 12 KiB stack), write, read, `system_reset`: `/NAND:E check ok`, mounted again with NO_FORMAT at the face's first load, file intact | high (emulator e2e) |
| Stub | `nand2::boot` from `wp2_wf_boot` (ui_service, 16 KiB stack, after the stock mounts): gate = volume 3's name is `NAND2`; read res_e's SDFS header through the new disk; `Blocked` when its size passes `RESERVE` (16 MiB, the build refuses a bigger res_e; Ember's fonts and loader are 9.2 MB), else the disk moves to `res_e + RESERVE` and mounts, with the mount op's own `f_mkfs` on `FR_NO_FILESYSTEM` only. Allocations: `0x10146A3D(size)` (zeroed), free `0x101CE04B`; disk 0x20 B and mount + FATFS 0x274 B, kept for the boot | high (emulator e2e) |
| Watchdog | the stock's, about 11 s, trips when ui_service is stuck: `watchdog_clear` `0x10105210` (device `*0x38024A04`, api `+0xC`; called from 10 stock places). The move calls it before every 4 KiB | high (static) |
| Apps on `/NAND2:` | stub 37: `boot` moves every app slot's file (`name_slot(name[0])`, then `.` or `_`) from `/NAND:/wp2apps` to `/NAND2:/wp2apps` (copy, then unlink, a batch per directory pass; `fs_opendir/readdir/closedir` `0x10107D08/0x10107E08/0x10107AE8`), then the App Loader from `/NAND:E/L.pkg` over an older one. `StubRam::volume` is `mounted` only when no file is left; `layout::apps_dir` (stub, loader through `wp2_apps_nand2`) builds every app slot's path from it | high (emulator e2e, also with resets in the move) |
| Disk cache | under FatFs's diskio (`0x101251CC` read, `0x101252A0` write, worker thread `0x10124F1C`) sits one write-back cache of 4 sectors for all disks: `0x3802A694` `+0x24` flags (1 valid, 4 dirty), `+0x28` sector, `+0x2C` disk_info, `+0x30` disk name, `+0x34` data. A hit compares the disk, but the worker writes a dirty page it replaces to the disk **of the new request** (`0x1012504A` `vmov r0, s16`), at the old page's sector. Harmless with the stock's one disk; with two, `/NAND2:` data lands in `/NAND:` (faces, settings) and is missing in `/NAND2:` as soon as the two take turns. `firmware.NAND2_CACHE` loads the page's own name instead (`ldr.w r0, [r7, #0x30]`). Traced with gdb on `disk_access_write`; e2e `test_reads_between_writes`. Until 2026-12-24 this was taken for a loss in the spinand layer. The Watch 3 Pro's stock has two disks too, not looked at | high (static + emulator) |
| Risks (watch) | an OTA with another res_e version rewrites res_e from its start: one bigger than 16 MiB (stock, FMC: 57 MB) destroys the FAT; back on Ember or Cinder the boot makes an empty one. Real NAND wear, bad blocks and power loss during FAT writes are not tested; whether a factory reset clears the volume is unknown | medium |

## Cinder: interactive back swipe

Static (Ghidra on `0x1018900C`, `0x101D7D00`, `0x10188E68`, `0x1005DB08`, `0x101897FC`, `0x1018BB04`, the view
manager helpers at `0x1018BF5C…0x1018C698`), the Actions SDK sources the firmware is built from
(`lvgl/lv_port_actions_technology`, Apache-2.0: `framework/display/ui_service/gesture.c`, `view_stack.c`,
`effects/switch_effect.c`, `include/view_manager.h`, `application/bt_watch/src/launcher/launcher_app.c`), then the
emulator (`tests/test_cinder_swipe_e2e.py`).

| Item | Finding | Confidence |
|---|---|---|
| Gesture callbacks | the stock registers `{scroll_begin 0x1018900D, scroll 0x101D7D01, scroll_end 0x10188E69}` (table `0x101FD85C`) with `ui_service_register_gesture_default_callback` (`0x1018913C`: `ldr r0, =0x101FD85C` from the literal `0x10189144`, `b.w 0x1018B200`). They are the SDK's `gesture.c` without `CONFIG_VIEW_SCROLL_TRACKING_FINGER` (drop start threshold 400 px, drop threshold 100, move threshold 10, the same log strings) | high |
| What they drive | only views with a drag attribute: the face and its card pages (MOVE), the control centre and the message list (DROP). `scroll_begin` asks `view_manager_get_draggable_view(dir)` (`0x1018C698`); with no draggable view it returns −1 | high |
| Back key | when `scroll_begin` returns −1, the LVGL gesture becomes key `0xFFFF0071` (`KEY_GESTURE_RIGHT`): the view's key handler first (`view_key:68 - 0xffff0071` on UART), then the launcher callback `0x1005DB08` (registered with `ui_manager_register_callback(3, …)` at `0x1005DEB2`): `(key & 0xFFFF) == 0x71` and the view not in 100..105 → `0x101D7358` (gesture wait release) and the pop `0x101897FC`. The page vanishes once the flick passes the gesture limit; nothing follows the finger | high |
| Stock switch effects | the newer SDK's launcher wraps that pop in `view_stack_set_effect_touch_tracking(true)` (a page effect driven by the finger, `switch_effect.c`). 1.0.0.73's view stack has no effect calls (`0x101891F8` deletes the old view and creates the new one), so there is nothing to drive; `switch_effect_style_view`/`anim_effect_style_view` are the Settings pages of other effects | high (static) |
| Views and positions | every view is a region the compositor draws at its position; `view_set_drag_pos(view, x, y)` (`0x1018BFA8` → `0x1018BB04`) moves any view, drag attribute or not, and marks the old and new area dirty. The view below is not alive (a push deletes it), so the uncovered strip is black (stub 17; stub 18 makes it, "Back swipe: the previous screen underneath"). The corners outside the round panel keep stale pixels in the emulator frame (not visible on the watch) | high (emulator) |
| `input_dev_t` (pointer) | runtime `+0x21` scroll dir (4 = right), `+0x24` pre view, `+0x26` current view, `+0x28` last view, `+0x2A` view, `+0x2C` related view, `+0x30` act point x/y (i16), `+0x34` last point, `+0x38` vect, `+0x3C` scroll start, `+0x40` scroll sum, `+0x48` last scroll offset, `+0x4E` bit 1 towards screen | high |
| First point | `scroll_begin` runs on the first move: a drag pressed at x 20 begins at x 40. A fast flick (40 px a step from x 60) is a stock gesture before it is a scroll and pops at once | high (emulator) |
| Our callbacks | Cinder (header version 8, `fw/wp2-stub/src/swipe.rs`) puts its own table in the literal. `begin`: a right drag whose first point is left of x 120, in a focused view that is the stack top, two or more deep, not 100..105, not the face, notifications or the loader's views, with no draggable view of the stock for that direction → ours (the runtime set as the stock's drop branch leaves it), else the stock's. `scroll`: `view_set_drag_pos(view, max(x − start, 0), 0)`. `end`: an lv_timer (16 ms) slides the view to 466 (let go at 130 px or more) or back to 0, a quarter of the way per tick (at least 12 px); at 466 it sends `MSG_KEY_INPUT` `0xFFFF0071` to `ui_service` (`msg_manager_send_async_msg` `0x101464B4`), the same path a flick takes, so a view that handles the key keeps its own back; still focused 30 ticks later, the view slides back | high (emulator) |
| Emulator | Settings > App view: a 80 px drag slides back (no `view_stack: jump`); a 230 px drag gives one `jump 160 -> 68`, then one `jump 68 -> 16` from Settings; the app list goes back to the face; a flick from x 150 still pops at once; the face's card pages keep their own drag. Frames: `runs/cinder-swipe/` | high (emulator) |
| Frame rate (emulator) | UART `[composer] post fps`: 6–9 during a drag in Settings, 4 during the slide-out, 8–11 after boot without touch, so the emulator caps it, not the drag. The threshold counts from the first point (x 60 for a press at x 20), so a finger that goes 20 → 180 moves the view 120 px and slides back; there is no speed check | medium (emulator) |
| Not checked | a real watch (frame rate of a full-view move on the panel; the stock moves the face's pages the same way); views that use a right drag from the left edge themselves (none found among Heart Rate, Music, Find My Phone, Settings); a flick of 50 px or less per move from x 200 sometimes gave no key at all in the emulator, on the build without the swipe too | — |

## Back swipe: the previous screen underneath (stub 18, loader)

Cinder and Ember since stub 44: "Transitions on the composer".

Ghidra on the view manager (`0x1018B5xx…0x1018C698`), the view stack (`0x101891F8` jump, `0x101897FC` pop),
`view_cache_init2` `0x1018A4E1`/`view_cache_deinit` `0x1018A6F1` and the `ui_view_*` message wrappers
(`0x101D72F5…0x101D7358`); the Actions SDK sources (`view_manager.h`, `view_stack.c`, `view_cache.c`,
`ui_surface.h`, `display_composer.h`); LVGL 8.3.10 `lv_obj.c`; emulator probes `runs/recon/underlay_probe.py`,
`cache_probe.py`, `surface_probe.py`, `buf_probe.py`; `tests/test_cinder_swipe_e2e.py`, `tests/test_swipe_back_e2e.py`.

| Item | Finding | Confidence |
|---|---|---|
| View list | head `*(*(u32 *)0x1018DC74)`; node `+0` next, `+4` entry (view id at `+0x10`), `+8` region (4 × i16), `+0x10` flags (bit 0 hidden, 1 focused, 2 paused, 3 inflated), `+0x13` order, `+0x1C` LVGL display, `+0x20` surface. Sorted by order, a new view goes before the first node of the same or a higher order; **the head is drawn on top** (proven by swapping two nodes in the emulator) | high (emulator) |
| Focus | the first view from the head that is not hidden or paused and is on screen; a new view takes the focus only if its order is lower than the focused one's | high |
| Making the view underneath | a push deletes the view below, so at the swipe's start the stack's previous entry is created again: a plain entry with `ui_view_create(id, presenter, 2)` (`0x101D72F5`, as the jump does), the face (an entry with a view cache: vlist 16, 208, 209) with `view_cache_init2(dsc, 16, main)` so its card pages come too (view 16 alone left the cache empty after the pop). The dragged view's order byte is 0 until the new view is in the list, so the new one goes after it (under it) | high (emulator) |
| The pop | a back finds what the swipe made: `view %u already created` for a plain view, `view_cache: already init` for the face; the top's delete focuses it. A swipe that springs back deletes it (`ui_view_delete` `0x101D7313`) or deinits the cache | high (emulator) |
| Parallax | the view underneath at `(x − W) / 4` while the top one is at `x` (−116 … 0), `view_set_drag_pos` (`0x1018BFA9`) | high |
| Surfaces | surface `{u16 w, h, u32 format 0x20 (RGB565), dirty area, +0x10 graphic_buffer *[2], +0x18 u8 count, +0x19 draw index, +0x1A posted index}`; graphic buffer `{u16 w, h, stride (px), u8 bpp 16 at +6, u32 format at +8, pixels at +0xC}` (this build, not the SDK's field order). Plain views: 1 buffer, a focused stock list 2 | high (emulator) |
| Round cut | the composer posts rectangles (`ui_layer` crop/frame, no shape) and the surfaces have no alpha, so the dragged view cannot show what is under it by itself. Each step `underlay::place` writes the view underneath into the dragged view's buffers outside its own circle (pixels its round panel never shows at rest) and blacks the view underneath out outside its circle, then writes both back from the PSRAM cache (`0x101BEE52`). On home the corners go black again. LVGL's mask path (an object on the dragged view's top layer) was not taken: it redraws the corners through the view's renderer each step | high (emulator) |
| Loader menu | the menu and the app's frame are on one LVGL display: the menu container goes behind everything (`lv_obj_move_to_index` `0x1012C955`, the entry; Ghidra labels the body), the frame gets `radius` circle + `clip_corner` (prop 23): the image (`lv_img` draws under the base class's radius mask) and the root's children are cut | high (emulator) |
| Stair steps | the blocks at the lower left of emulator frames are outside the panel's circle and in no view's buffer (dumped mid-drag, `buf_probe.py`): the square emulator frame keeps stale pixels where the panel shows nothing (the panel update covers the circle's rows only, presumably). Tests save mid-drag frames through `harness.round_panel` | medium (emulator) |
| Frame rate (emulator) | Cinder swipe run, UART `post fps`: 5–20 with the view underneath and the cut, as without the cut (the emulator caps it); loader held mid-drag: hello 9–13, lv-demo 7–13, direct-cube 42–48 (55–56 without the menu underneath) | medium (emulator) |
| Not checked | a real watch: memory for two live views (or the face cache with its pages) during a drag; the cost of copying the corners (≈ 47 k px per buffer per step) and of the cache write-back on the 0x38… mapping; scan-out tearing on the corners while they are written; the first frame of the view underneath at x 0 before the first step | — |

## Open animation (stub 19, loader)

Cinder and Ember since stub 44: "Transitions on the composer" (`open.rs` is gone).

Ghidra on the view stack's push `0x101898BC`, its helper `0x10189398` (push / replace top), the jump `0x101891F8`,
pop `0x101897FC`, jump-to `0x101896B8` and reset `0x101895A0` with their callers; the `ui_service` view commands;
LVGL 8.3 `lv_indev.c`; emulator probes `runs/recon/open_probe.py`, `hello_probe.py`; `tests/test_open_anim_e2e.py`.
The mirror of the back swipe ("Back swipe: the previous screen underneath"): the new screen comes in from the right,
cut to its circle, the old one moves to `(x − W) / 4` under it, 200 ms with `wp2_core::swipe::ease`, then the old one
is deleted.

| Item | Finding | Confidence |
|---|---|---|
| Where a push jumps | `0x10189398(entry, flag)` (flag 1 push, 0 replace the top) calls the jump with `bl 0x101891F8` at `0x101893EC`: r0 the old top entry (NULL when empty), r1 the new entry, r7 the flag. The jump writes `*(u16 *)0x380483A0 = old id`, deletes the old view (`ui_view_delete` `0x101D7313`), creates the new one (`ui_view_create` `0x101D72F5`, flags 2 = show), writes `*(u16 *)0x380483A2 = new id` and logs `view_stack: jump %d -> %d (res=%d)` (`0x1014C818`, code `0x02EC6733`, fmt `0x1024F364`). Pop, jump-to and reset call the jump from their own sites, so the hook sees pushes and replaces only | high |
| Tap or system | LVGL's `indev_act` (`0x3802AED4`) is non-NULL while `lv_indev_read_timer_cb` processes an input device, so a push made in a click callback sees it set; a push from a message (notification, incoming call, alarm, charging, OTA, the button's key path, gdb's call) sees NULL. Pushes from a tap animate, the rest stay the stock jump | high (emulator: `OPEN_VIEW` from gdb and the incoming-call box stay instant) |
| Which views | both entries plain (no view cache, no group: the face and its pages, which come as a cache, stay instant); neither id 100..105, the clock (0x10), notifications (0x3E) nor an app page (≥ 0xF8); not while the back swipe drags | high |
| The hook | `fw/wp2-stub/src/open.rs` (header 9, field `push`): the jump without its delete: the new view created hidden (flags 0), then an lv_timer (16 ms) waits until it is in the view list, sets it off the screen at x = W and shows it (`SET_HIDDEN` `0x1018C3BD`, `view_set_drag_pos` `0x1018BFA9`), waits 48 ms for its presenter's first update (view 240 stays hidden until the loader's `open_ready`, at most 700 ms), slides it to 0 with the old view under it (`underlay::place`, the same corner copy as the back swipe), then deletes the old view (`underlay::close`). On the first step the new view takes the focus (below) | high (emulator) |
| Focus | the focus update `FUN_1018C054(node, 0)` gives the focus to a shown, on-screen node only if its order (`+0x13`) is below the focused node's; a pushed view has the old one's order, so it stays unfocused until the old one is deleted. A view without the focus keeps one surface buffer and is not drawn again after its first paint: hello's frame, published and invalidated during the slide, showed only at the end (`hello_probe.py`; the focus gives the surface its second buffer, `focused (cnt=2)`). So `underlay::focus` lowers the new view's order by one, calls the update on the first slide step (at x = W it is not on screen) and the next `place` puts the order back. The update also sets the touch origin to the view's corner (`FUN_1018E930(x1, y1)`): taken off its place, every later tap was offset (`indev_pointer_proc: X is -221`), so the end of the slide sets it to 0, 0. The stock sends the new view a DEFOCUS right after its create; the loader does not pause its app for it while the stub slides the view in | high (emulator) |
| Frame rate (emulator) | UART `post fps` during the slides: Cinder list → Settings 52, Settings → App view 29–52, list → hello 53; FMC menu → hello 48, → lv-demo 15–40 (the first second includes the app's start). As the back swipe, the emulator caps it | medium (emulator) |
| Interruptions | a touch during the slide: `lv_indev_wait_release` (the old view gets PRESS_LOST, no click) and the slide ends at once (new view at 0, old deleted); a pop, a reset or the button (the stack's top is no longer the new view): the slide ends, the old view stays if it is the top again, else it goes; a second push ends the first one first. The back swipe does not start while a view slides in | high (emulator: tap; button and pop by reading) |
| Loader menu (FMC) | the menu and the app's frame are on one LVGL display: on a tap on a row the app starts, its frame (image, or the LVGL root it makes) stays hidden until `app::READY` (its first `show()` or its first wait for an event: ABI calls are synchronous, so an LVGL app's tree is built by then; at most 400 ms), then it slides in from x = W with radius circle + `clip_corner`, the menu container behind it at `(x − W) / 4` (`fw/wp2-loader/src/swipe.rs` `open`). A touch meanwhile is eaten and puts the frame home at once | high (emulator) |
| Cinder list → view 240 | the stub's slide waits for `StubRam.open_ready`, which the loader sets once its first screen is up (the app's first frame, or the menu, the sheet or an error); the app's frame is in the view before it moves | high (emulator) |
| Not checked | a real watch: two live views for the 200 ms (memory, the corner copy per step), the screen going off mid-slide (the slide is timed, so it lands at its end on the next tick; not run), stock views whose presenter fills in later than 48 ms (they slide in with what they had) | — |

## Transitions on the composer (stub 44, Cinder and Ember)

Disassembly of the view stack (`0x101891F8` jump, `0x10189398` push, `0x101897FC` pop, `0x101895A0` reset), the view
manager's post `0x1018CDF4` and the composer; the Actions SDK's `lvgl_input_dev.c`, `gesture.c`; emulator traces of each post
(ms, x); `tests/test_open_anim_e2e.py`, `test_cinder_swipe_e2e.py`, `test_swipe_back_e2e.py`. Replaces what stubs 17 to
19 did with live views in "Cinder: interactive back swipe" (`scroll`, `end`), "Back swipe: the previous screen
underneath" and "Open animation" (`open.rs`); what those found of the stock holds. The loader keeps its own way for FMC
and older stubs.

| Item | Finding | Confidence |
|---|---|---|
| Why the old way lagged | the moved views were placed by the UI thread, which makes the new view meanwhile (100 to 250 ms). Traced: a back drag Settings → list had no frame for 209 ms and then jumped to x 204, a step every 36 ms after that; list → Settings showed its first frame at x 352, a quarter of the way in; the crown's list and face did not move at all | high (emulator) |
| Now | `fw/wp2-stub/src/fx.rs`: no view moves. The post hook (`wp2_post`, `0x1018D0BE`, on lvglworkq and displayworkq) hands the composer its own two layers at the x of that moment and asks for the next vsync's frame, so the UI thread cannot hold a slide up | high (emulator) |
| Copies | a push copies the focused view's picture (434 KB, ResFbHeap) before the jump. It holds the panel until the new view has drawn itself (a layer with a cleanup carries a drawn frame; view 240 also waits for `open_ready`, 700 ms at most), then the new view slides in over it (300 ms, ease-out; a spring since stub 55, below). Up to 3 copies are kept for the way back while more than 3 MB stay free; one of the face counts for 60 s, its time would be wrong. A back drag shows the copy at once; without one the view below is made live (`wp2_core::underlay`) | high (emulator) |
| Pop | hooks at the jump's `bl`s in the pop (`0x1018981E`) and the reset (`0x101895DC`). With a copy of the screen below: the top view slides out, the UI thread sleeps meanwhile (the view must live), then the stock jumps, and the copy stays until the view below has drawn itself. Without: the top view is copied, the stock jumps, the copy slides out | high (emulator) |
| Which | a push slides when LVGL processes an input device (`0x3802AED4`) or it goes to the app list (0x12, the crown) or view 0xF0; not 100..105, 0x3E, ≥ 0xF8, the clock as a target. A view over the slide that is none of its two (a call, a message) ends it in that frame | high (emulator: call, tap, button) |
| The finger | `lv_indev_get_point` stands still while the stock's gesture runs and `scroll` comes at every other report (36 ms); `ACT_X` of the gesture's `input_dev_t` moves with each, so a 10 ms timer reads that. Out: a third of the width, or a flick | high (emulator) |
| Post deadline | a post later than about 1 ms after the vsync callback is shown one vsync later: every frame at 36 ms in place of 18. Up to stub 56 the round cut was in the post and synced the PSRAM cache over whole buffers (434 KB, two to four times a frame); the emulator has no cache, so what that cost on the watch was never seen. Now the post cuts nothing, and the cut goes past the cache (`+0x04000000`: `0x3C000000` is the same PSRAM uncached) with one flush of the write buffer (`0x100F0085(3, ..)`, a single register, no lock, so an interrupt may) | high (emulator), watch unmeasured |
| When a band is out | the composer keeps a frame's bands in a queue. The first goes to the display engine's driver at the vsync callback (or with the post, when nothing is on its way), each other one from the callback that says the panel has all of the one before (`0x101011B5` → `0x10100F4D` → the driver's compose), in the display's interrupt. b's buffer is the same in each frame, so since stub 57 its circle is cut in `wp2_de`, in that band's rows only, right before they are read. Up to stub 56 the post cut the whole buffer for the oldest frame that waits; on the owner's watch the picture broke up at the cut | high (emulator: 138 bands of a drag, all in exceptions 53 and 59, none on a thread) |
| Frame gap (emulator) | 18 ms in every slide and drag (55 Hz); drag Settings → list: first moved frame 39 ms after the first point | high (emulator) |
| Stacks, heap | never used after slides and zooms: displayworkq 192, lvglworkq 364; the deepest is the stock's own, the composer sending the next queued frame (`0x10101AB7` → driver → LCD), none of our frames are on it (the stock's incoming-call box alone takes displayworkq down to 80, on the build before this too); heap in an app 4.71 MB (5.10 before), biggest block 3.53 MB | high (emulator) |
| List after a pop | `applist::chain` ran the fisheye before the last row was laid out, so a list scrolled to its end came back with that row off the curve; `lv_obj_update_layout` first | high (emulator) |
| Apps with pages | Activity (121..123) and Heart Rate come as a view cache; they slide as the plain ones, and on the way back the page that has the focus does (the entry keeps the first page's id). The face's own pages stay as they are | high (emulator) |
| The stock Watch 3 Pro (1.0.1.77) | measured in the emulator, frame by frame. App open: 11 frames, about 200 ms, the new screen from the right, the old one stands still and goes dark to 100/255. Crown, face to list: 9 frames, about 165 ms, the old one 1.0 to 0.5 and out, the new one 1.5 to 1.0 and in; the reverse on the way back. Dialogs: the same with 0.6 and 1.4 | high (emulator) |
| Darkening | a black colour layer with alpha (blending 2) between the two screens, up to 19/32 where the old one is covered; the corners cut from the old screen are darkened by the same amount | high (emulator) |
| Zoom | face to list and back: 240 ms, the old screen shrinks by a quarter into the dark, the new one comes out of it; the display engine scales one layer, so the two are never up together. Nothing is copied or redrawn for it | high (emulator) |
| Springs (stub 55) | `wp2_core::fx`, Wear OS's MotionScheme numbers (stiffness, damping ratio), as figOS: slides 500, 1.0 (a push is within 2 px after 343 ms, a button's back within 8 px of the edge after 273), what the finger lets go of 1500, 1.0 from the finger's speed, zooms 800, 0.7 after the old screen's 96 ms. The zoom goes 1.2 % past its place (about 3 px a side). The x is a function of the time since the start, worked out in 1 ms integer steps in each post: no floats and no state on displayworkq's small stack. A slide must not overshoot, there is nothing beside the screen | high (host tests) |
| Even steps (stub 57) | the finger's reports and the panel's frames both come every 18 ms, but not together: a frame without a report, then one with two. In a drag the post goes two thirds of the way to the finger (`wp2_core::fx::ease`) and asks for frames until it is there | high (host test) |
| The stock's sheets and pages (stub 57) | quick settings, messages, the face's pages: `scroll_end` starts an animation `{start x, y, stop x, y, u16 ms (0.5 a px), path, stop callback}` (copied to `+0x14` of the view manager's; state `+0`, start time `+0xC`, elapsed `+0x10`). Its step `0x1018EA90` asks the path (0..=1024 of the time, `0x1018EB3A`, r4 = the animation) for 0..=1024 of the way. The stock's path is a sine, `0x101D7C89`, whose only reference is the literal `0x10189008`; it starts at about 3 px/ms whatever the finger did. Ours (the gesture table's fourth word, header 27) is the spring 1500, 1.0 from the finger's speed, over the elapsed ms; it sets the duration to 400 and ends the animation by returning 1024. Messages let go at 1600 px/s with 316 px left: 1024ths 0, 213, 486, 683, 819, 904, 952, 985, 1001, 1011, 1017, 1024 every 18 ms. While the finger holds one, the stock moves it once per read of the finger, one post each | high (emulator) |
| Scaling hook | the composer sets a layer's pixels and frame to the same size, so it cannot scale. The driver's API word `0x101F6DC0` (compose, `0x2FFB35BD`: dev, inst, target, layers, count) goes to `wp2_de` (header 22, field `de`), which gives our layer the pixels that belong into the band; the driver scales when the two sizes differ. Layer there `{pixels *, colour, i16 x, y, w, h, u8 blending}` (stride `0x18`), pixels `{size, format, pitch, w, u16 h, _, _, address +0x18}` | high (static, emulator) |
| The stock's boxes | messages, calls, the charger, questions: all are drawn into view 62 (record `0x100013D0`, presenter `0x100D8A61`), made for the first box and deleted with the last; its LAYOUT (3) and DELETE (4) come on the UI thread, the ids are at `0x3800FAF6` by then. `wp2_box` (header 22, field `boxes`) starts the zoom there. The screen below stays alive, paused, with its picture, so only a box that goes is copied. Not the AOD's (`0x113`, `0x136`) and the OTA's (`0x114`, `0x115`), nor a call's (`0xF6`) | high (emulator) |
| Colour layers | the driver sets the fill bit 28 of the layer's control word and writes the colour with its alpha, plane alpha 255. The emulator's model stopped at that bit (`unimplemented write at 0x4006c020`): these transitions need a QEMU with the fill in `emulator/hw/wp2_de.h` (cmf-watch-utils, branch `emu-de-fill`) | high (static); that the panel blends it: watch unmeasured |
| Memory | the draft of stub 42 rebooted on the owner's watch now and then and seldom slid. Emulator, with part of the heap held as a heavy face would: `JHeap never returns NULL` above, so a copy that is alive while the face comes back (it takes all it had) ended in `MllcFailedHook`: with 1400 KB held it rebooted where the stub before survived, and 0.83 MB more was in use at the peak. And a slide asked for 1.9 MB free, the idle face leaves 2.08: 400 KB held, 2 slides of 7. Now the three `bl`s of the allocator (`0x10188538`, `0x10188564`, `0x101885CE`; header 22, field `heap`) come through `wp2_heap`: no block for the request, then the copies go first. Copies of what was over the face go before it comes back, and none is made when the face had less than 690 KB free. A slide asks for 0.93 MB. The loader's requests and the memory service do the same (`Api::room`) | high (emulator); that this was the watch's reboot: not proven |
| Memory, the stock WP3 (1.0.1.77) | the same trap (its JHeap ends in `MllcFailedHook` `0x1015355C`, `udf`) and a smaller `ResFbHeap` (`0x636B00` against `0x676B80`). It takes less instead: `trans switch prepare` (`0x101A1F20`) keeps a reference to the old view's front buffer, no copy, and the view goes at once; the views fall to one buffer (`buf count 1`); the preload of the neighbours waits (`view serial load paused`/`resume`); the second buffer (`aloc trans buf`) and the old one are freed at `trans stop`; `surface_buffer_create` `0x1019CC40` waits up to 150 × 2 ms while 8 surface buffers live. Read from the code and the UART of the emulator, not on a watch |
| Not checked | a real watch: the copy's time (434 KB PSRAM to PSRAM) and the display engine's bandwidth with two layers; the fill's alpha and the scaler on the real display engine | — |

## Page dots (stub 33, Cinder)

Ghidra on the view manager's post `0x1018CDF4`, the composer `0x1010184C`/`0x10101264`, `view_set_drag_pos`
`0x1018BB04`, `view_cache_init2` `0x1018A4E0`; the emulator (`tests/test_cinder_dots_e2e.py`).

| Item | Finding | Confidence |
|---|---|---|
| Post | `0x1018CDF4` walks the view list from the head (top) and fills up to **3** layers from the last slot down, then the only `bl 0x1010184C` (`display_composer_post(layers, count, flags)`) at **`0x1018D0BE`**, on `lvglworkq` and as often on `displayworkq`, not on `ui_service`, with no lock held. The array of 3 is on the caller's stack and not read after the call | high (emulator) |
| Layer (`0x24` B) | `+0` graphic buffer (0 = colour), `+4` colour, `+8` crop, `+0x10` frame (4 × i16, ends included), `+0x18` blending (0 none; 2 with the colour's alpha), `+0x1B` 0 = the composer references the buffer until the frame is out, `+0x1C` cleanup callback, `+0x20` its data. Index 0 is the bottom. The composer logs `supported layer num` (at most 3) | high |
| Layers in use | the face at rest 1, two pages while they move 2, so one is free. Only the dirty area is posted: every frame is cut to it | high (emulator) |
| Graphic buffer (`0x20` B) | `0x101D78FD (buf, w, h, format, usage, stride px, pixels)` fills one in place; references at `+0x1C` (1 = only its owner's) | high (static) |
| A frame on request | `view_set_drag_pos` joins (`0x101BEC29`) the area into `mgr + 0x10`, sets bit 0 of the view's `+0x11` and of `mgr + 0x5E`, under the mutex `mgr + 0x64` (`mgr` = `0x380439B4`); the next vsync posts it. The focused view is at `mgr + 0x44` | high (emulator) |
| Pages | the view cache's descriptor at `*(u32 *)0x3804398C` (0 = none up): `+1` bit 0 = wraps, `+2` u8 count, `+4` the view ids; by default 16, 208, 209 with wrap on. Page `i` at x means the list is at `i * 466 - x`; the view manager moves the page that comes in round the end to the right side | high (emulator) |
| Stack | `displayworkq` has 1152 B, `lvglworkq` 1280 B. Never used after page swipes: 280 / 392 without the hook; 40 / 132 with stub 33's first version, which kept 336 B under the post (an overflow now and then: `STACK_SENTINEL over`, a reboot); 280 / 372 now: our layer goes into the stock's own array, the memory is made on `ui_service` | high (emulator) |
| Our layer | the pages' pixels at 6 o'clock copied from the layers below, the dots blended over (`wp2_core::dots`), RGB565. An ARGB layer would need no copy, but the emulator's display engine takes RGB565 and alpha masks only, so it could not be proven | high (emulator) |
| Memory | one block while they show (buffers and mask: 6 B a pixel, about 12 KB for 3 pages, 37 KB for 8), given back after the fade, once the composer holds neither buffer | high (emulator) |
| Queue | the composer cuts a frame at the round panel's 7 bands (one queue entry each, 21 in all) and drops the frame with under 7 free; none was dropped with the dots on | high (static, emulator log) |
| Emulator only: old pixels after the dots | the first partial frame of one layer after a composed one is sent twice, first with the last direct transfer's size and address (a 16 px edge of the previous card stayed on the music card). The LCD driver sets the DMA's address and size before its start bit (`0x1010AD32`..`0x1010AD4E`), so an old address means the DMA is not running; the emulator starts on bit 31 of `0x4006402C` alone, which the source change `0x1010AAC0` writes back. It happens without the dots too (a full frame then covers it) | high (static, emulator log); not seen on a watch either way |
| Cost | the same swipes in the emulator: 14.9 posts/s on average without the hook, 13.7 with it | medium (one run) |
| Not checked | a real watch: the third layer and the copy's cost at the panel's frame rate, and stale CPU cache lines over what the GPU drew | — |

## figOS firmware, stage 1

Emulator probes 2026-12-19 on the FMC `app-wp2.bin` (stub 15) with the view table copy edited by hand: the clock's
record (view `0x10`) replaced by the stub's own (`wp2_view_proc`), so the loader stands where the face was. Tools:
`harness.heap`, a contiguous walk of `ResFbHeap` blocks (`{next, size & 0xFFFFFF}` headers from `0x380A9340`, the walk
ends at the end marker), capstone. Nothing of this is in a firmware yet.

| Item | Value | Confidence |
|---|---|---|
| `ResFbHeap`, stock idle on the face | 6.46 MiB total, 2.07 MiB used (two 424 KiB RGB565 frames, 8×81 KiB, 193 KiB, small blocks), 4.39 MiB free in one block; after `harness.walk()` free stays 1.53 MiB (the view cache keeps ~2.9 MiB); lowest ever 1.36 MiB | high (emulator) |
| Clock record | `0x102603C8` in the copy (stub 15 build): name `0x102193B9`, proc 0, presenter `0x1006E3F5` at `+8`, id `0x10`, `0x0102`, 466×466. A firmware that takes view 16 can fall back to the stock clock by calling that presenter | high (static); the fallback is not tried |
| Clock entry points | `0x1005DAAC` enters the clock (`0x101AD140(prop 0x51, 0x10, 1)`; property `0x51` = 0 → the language view `0xA4` instead, first boot) and has 7 callers; `0x1005D89C` (8 callers) runs before every clock jump. Hooking callers is a losing game: taking the view id catches them all | high (static) |
| Boot into our view | with a loader installed the boot ends in view 16 = the loader (`view_stack: jump 16 -> 16`); the "Paired" popup's close (`launcher ui_enter clock view`), a long press and the charge popup all keep it | high (emulator) |
| Boot without a loader | the stub refuses view 16, the boot splash (view 42) stays on screen; no fault, no way out without the fallback above | high (emulator) |
| Button, swipe right | at view-stack depth 1 the launcher sends both to the app list (`jump 16 -> 18`). While an app runs the loader already takes `0x04000001` and `…0071` (`map_key`), so neither leaves | high (emulator) |
| Swipe down / up | open the control centre (view 1) and the notification list (view 22) as view-cache neighbours of the clock, no view-stack jump, also over a running app | high (emulator) |
| Gesture lock | `0x1018EE14()` takes it (a `u8` counter at `+1` of the gesture struct; the first lock cancels a drag in progress), `0x1018EEA4()` releases (`gesture lock cnt already 0` on underflow). Stock msgboxes take it while open. With one lock held, swipes in all directions over view 16 open nothing; the app keeps running | high (emulator) |
| View-cache neighbours | `view_cache: init 16` creates views 22, 1, 208, 209, 210, 211 (notifications, control centre, widget cards) right after view 16, whoever serves 16; they took ~3.2 MiB (4.74 MiB free without them, 1.48 MiB with them, the app running). Refusing them in the firmware's view table (a proc that returns `REFUSE` at PRELOAD) is the next thing to try | high (emulator); the refusal is not tried |
| Direct display in view 16 | `direct-cube` (full 466×466 RGB565 frames, `api.display()`): **55–56 fps** in the emulator (`[composer] post fps`), the same after a blank and wake; no fault, one boot. Hardware fps is not measured | high (emulator) |

## figOS firmware, stage 3

| What | Finding | Confidence |
|---|---|---|
| Thread run-time printk | the switch-out hook `0x1004D6E8` adds a thread's run time and, for priority ≤ 14 (`ldrsb [thread, #0xE]`) and a run > 10 ms, `printk("Thread %p %-10s run time %d ms")`. It runs in PendSV: printk takes a mutex, `mutex.c:101` asserts (`!arch_is_in_isr()`) and the kernel panics. An app at `APP_PRIO` 14 that computes > 10 ms between blocking calls reboots the watch. `bls` at `0x1004D722` → `b` skips only the printk (`firmware.patch(quiet_hog=True)`) | high (emulator) |
| Refusing neighbours | a proc that returns `REFUSE` (-2) at PRELOAD for views 1 and 22: `view 22 preload failed`, no retry, no fault; the face works | high (emulator) |
| Fault catch | MemManage `CFSR 0x82` / `MMFAR 0x138` from a NULL `calloc` in figOS; the stock fault handler then logs from the exception and asserts the same way. Breakpoints on the VTOR (`0x2FFB4A00`) fault vectors and the stacked PC at `PSP+24` name the faulting code | high |
| Memory with figOS | ResFbHeap free with figOS running: 1.05 MiB (the memory service's floor); `S.pkg` image 1.17 MB, arena ≥ 2.5 MiB, the direct display's two frames 868 KB | high (emulator) |

## figOS firmware, stage 4

The shell draws into view 16's own surface, not into the loader's two frames: −848 KB of ResFbHeap, one copy less.
Addresses for JX402 `1.0.0.73` (`wp2-core::stock`, `fw/wp2-loader/src/display.rs` `surface`).

| What | Finding | Confidence |
|---|---|---|
| Surface functions | `surface_begin_frame` `0x101D7AE4`, `surface_begin_draw` `0x101D7BB0` (flags 3 = first + last, `&graphic_buffer*` out), `surface_end_draw` `0x101D7BB4` (surface, inclusive i16 x1,y1,x2,y2), `surface_end_frame` `0x101D7B9C`; `end_draw` posts the buffer to the display composer | high (emulator) |
| Surface layout | +0 w u16, +2 h, +4 pixel format, +8 dirty area i16×4 (empty = `{w, h, 0, 0}`), +0x10 two `graphic_buffer*`, +0x18 u8 count, +0x19 u8 draw index, +0x1B flags (bit 2 in frame), +0x1C frame sem, +0x38 posts in flight, +0x3C post sem, +0x54 callbacks; `graphic_buffer` +4 stride u16, +6 bpp, +0xC pixels | high |
| Swap copy | `begin_frame` copies the dirty area front → back unless the dirty area is empty; the shell clears it before each frame, figOS copies its own damage | high |
| LVGL off the surface | `view_pause_draw(view_ctx)` `0x1018E738`, `view_resume_draw(view_ctx, full)` `0x1018E784` (GUI ops table `*(0x38043A78)[type]` +8/+0xC); `view_ctx` = layout data − 0x1C, the surface is data[1]. The stock resumes drawing right after a view gets focus: the loader pauses again on FOCUS | high |
| Crown | a KNOB event callback on an object makes it the display's knob object; the stock reselects it at the first turn (`knob_obj*`). A sourceless full-size `lv_img` with the input callbacks takes touch and crown | high |
| Memory and fps | ResFbHeap with figOS running: loader 72 KB, image 1146 KB, arena 3476 KB (was 2628 KB), view surface 2 × 424 KB, 1.05 MiB free. 11-12 composer posts a second on the idle face in the emulator | high (emulator) || Fonts on NOR | the figOS firmware puts `target/figos-fonts.bin` (shell/build.rs: `figOSfnt`, size, FNV-1a, the fonts 4-aligned) at `0x10270000`, after app.bin and its stub, inside the ACTH size; it is read in place (XIP) like the stub's code. 21 of 38 instances plus Monaspace, 866 KB of the 876 KiB there; S.pkg's image 1146 → 621 KB, ResFbHeap free with figOS running 1.05 → 1.47 MiB (the arena stays at its 3.5 MiB maximum). The image refuses a firmware whose header does not match (`-2`) | high (emulator) |
| Frame time | single core: figOS draws, then sends, one after the other (on its board the send runs on the second core with DMA). A full frame (189k px damaged) in the emulator: drawing 15-27 ms, figOS's RGB888 → RGB565 conversion 15.5 ms, clearing its frame 2 ms, the copy into the surface 5.5 ms; 19-20 fps. newlib-nano's byte-wise memset/memcpy cost 18 + 10 ms of that (full newlib instead), -Os → -O2 another 10 %. The fmctools/figOS `wp2` patch (`board_lcd_row`) converts rows straight into the surface, native RGB565: the copy goes, 19.8 → 21.8 fps on swipes. Tried, no gain: gfx.c's by-column conversion (variant 2), an unrolled copy, -O3 (+100 KB). Left: drawing ~20 ms and conversion ~15 ms, figOS's own; the Display Engine could convert, but the emulator does not model it. The emulator counts instructions (icount shift 3), not memory stalls: the watch's rate is unknown | high (emulator) |

## figOS firmware, RGB888 frames

figOS's own RGB888 frame goes to the panel as is: the LCDC converts it, figOS no longer does (the shell's
`board_lcd_frame`, the loader's `PresentRgb`, `surface::post_rgb`). Addresses for JX402 `1.0.0.73`.

| What | Finding | Confidence |
|---|---|---|
| LCDC source formats | `0x1010A9D8` (the LCDC driver, before a transfer) maps the buffer's pixel format: `0x20` RGB565 (2 B), `0x08`/`0x80` ARGB8888 (4 B, field 3), `0x01` RGB888 (3 B, field 2, `0x2000000` in `+0x2C` for the QSPI panel, `+0x1C` for the other mode). It always clears bit 4 there | high (static) |
| R, G, B order | the watch reads RGB888 as R, G, B bytes with the stock driver as it is: figOS's frame shows right. With bit 4 set (`bic` → `orr` at `0x1010AA8A`/`0x1010AA9A`, tried in figos.4) red and blue were swapped on the watch (owner, 2026-12-19). The emulator reads RGB888 as B, G, R (cmf-watch-utils `ats3089c.c`, LCD format 2), so figOS's red and blue are swapped in the emulator only | high (hardware) |
| Post | for one post the graphic buffer `begin_draw` hands out gets stride 466, bpp 24, format 1 and figOS's pixels, the surface format 1; `end_draw` with the damaged area. The stock fields come back in the next UI tick once `+0x38` (posts in flight) is 0, before LVGL or a popup draws there. A stock popup over figOS still shows (emulator) | high (emulator) |
| Area | only the damaged rectangle is posted; whether the composer sends just that area was not checked, so figOS's retained frames (Orbit's moving parts) are off on this path | medium |
| Frame time | 21.8 → 28 fps on swipes (emulator): conversion (15.5 ms) and the copy are gone, the clear is 1.3 ms; drawing ~23 ms and figOS's loop ~11 ms are left. The dither is gone (the LCDC truncates to RGB565) | high (emulator) |

## figOS firmware, AOD

| Finding | Detail | Confidence |
|---|---|---|
| Setting | ux2sys `0x6E` (AOD on now) has a getter only (`0x100E2110`; setting it asserts in `ux2sys_set`, a NULL handler): it is off when `0x61` is set; mode `0x6D` 1 = scheduled, on between `0x6F` and `0x70` (minutes; start = end: all day), 2 = on when `0x100E2ED8` says so. The AOD settings view sets the mode with `ux2sys_set(0x6D, mode % 3)` (`0x100B7A88`) | high (static + emulator log `aod onoff get`) |
| AOD enter `0x100677C0` | clears a painted flag, opens msgbox `0x113` (its view draws through VG-Lite: the emulator stops on `0x40070504`), sets the launcher's `0x380192C0 + 0x1D` bit 0, calls `0x100F0A80(1)`, waits up to 2 s for the paint | high (static) |
| `0x100F0A80(on)` | the panel's mode at early-suspend: 1 keeps it lit (AOD, `0x100F0860`), 0 blanks it (`0x100F09F0`); the non-AOD branch and AOD exit call it with 0 | high (static + emulator) |
| AOD exit `0x10067828` | only with the launcher bit: clears it, `0x100F0A80(0)`, closes msgbox `0x113` (not open in figOS's AOD: no error) | high (emulator) |
| figOS | stub header 11 `aod` replaces `bl 0x100677C0` at `0x1005E13C`: figOS on top (view 16) → the launcher bit and `0x100F0A80(1)`, no overlay; any other view → `0x100F0A80(0)`. The figOS stub's face proc reads `0x6E` at SUSPEND (`0x82`) and, when on, sets StubRam `aod` and keeps SUSPEND from the loader (which would pause the display); `wp2_wake` and WAKE clear it. figOS (fork `board_ambient`) locks and draws its ambient face (the face's time and date at 60 %, black around) once a minute | high (emulator: early-suspend → S1 with the panel lit, figOS locked, the ambient face, a press wakes it, no fault) |
| Not checked | the watch: the panel's AOD brightness, battery, S2/S3 with the panel lit (the emulator stops there; a charger's wake lock held it in S1), the minute update over time | — |

## figOS firmware, DVFS

| Finding | Detail | Confidence |
|---|---|---|
| Level table | 5 levels in RAM (`0x38002654`, 14-byte entries, state `0x3802A24C`): 20 = CPU 64 MHz / 1000 mV, 30 and 40 = 86 MHz, 50 = 96 MHz, 60 = 128 MHz / 1200 mV (also DSP/GPU/DE 171, JPEG 256). 60 is the top | high (emulator, runtime read) |
| Calls | `soc_dvfs_set_level(level, user)` `0x10121D90`, `soc_dvfs_unset_level` `0x10121DB8`; both refuse while "dvfs locked" (byte behind their literal); the request `0x10121B9C` logs `level %d, is_set %d %s` | high (static + log) |
| Stock use | boot holds 60 ("init"), the launcher sets 30 and unsets 60: the face runs at 86 MHz, idle drops to 64 | high (emulator log) |
| figOS | figOS fork `boards/wp2/board.c` `boost`: level 60 "figos" from start and on RESUME, unset on PAUSE (screen sleep, a stock popup). The emulator counts instructions, so its fps does not change; on the watch drawing runs up to 1.5x faster | high (emulator log), watch unmeasured |

## figOS firmware, one image

The figOS firmware carries its App Loader and figOS in res_e (`firmware.toml` `res_e`), so one image from FMC is
the whole thing. Static (the stock app.bin, the Actions SDK's `bootloader/subsys/sdfs`, Apache-2.0), then the
emulator's full OTA.

| What | Finding | Confidence |
|---|---|---|
| SDFS API | `sd_fopen(path)` `0x100F59A8` (`"sdfs:stor_id=%d, p=%d"`), `sd_fread(file, buf, len)` `0x100F5B90`, `sd_fclose` `0x101BB9BC`, `sd_fsize(path)` `0x101BBA92`; `sd_file` {start, size, readptr, u8 storage, u8 part} from a 24-entry pool (`0x100F5960`). `/NAND:E/<name>`: storage NAND, partition E (res_e), the name after `:E/` | high |
| SDFS layout | header {`"sdfs.bin"` name[12], u32 count, u32 size, u32, u32 entry sum, u32}, then 32-byte entries {name[12], u32 offset from the image start, u32 size, u32, u32, u32 data sum} | high |
| Boot check | `0x100F5E44` (`"%s check ok/fail"`, `"dir check fail:0x%x!=0x%x"`): the word sum (`0x101BB96A`) of every entry against header `+0x18`, and of every file's data (read in 0x800 chunks, a last partial word left out) against its entry `+0x1C`. A failure sets `res_chk`: the "upgrade again" screen | high (static) |
| res_e version | the OTA writes res_e only when its version differs from the running app's table (Cinder, above), so figOS's res_e gets a version from its content (`firmware.res_e_version`) and its app.bin's table the same | high (static) |
| OTA chunks | the resource installer decodes each `LZMA` chunk with a 64 KiB input buffer: a res_e of one 2 MiB chunk (450 KB packed) fails (`XzDecode error! in_bufsize 0x10000 < 0x6dd1c`, `failed to write file res_e.bin`), the OTA resets and the watch keeps its firmware. The stock's resources are 32 KiB chunks (largest packed `0x7FB4`); TEMP.bin is 2 MiB chunks | high (emulator OTA) |
| Install | the figOS stub, at the face's PRELOAD before the loader view loads the loader: `/NAND:E/L.pkg` and `/NAND:E/S.pkg` whose 64-byte package header (with its body CRC) differs from the installed one are copied to the slot's `.tmp`, then renamed over the package | emulator |


## figOS firmware, phone link and messages

figOS shows the phone's Bluetooth link in its quick settings and Settings (Wi-Fi is gone from its UI) and the phone's
notifications as its own. The shell reads both straight from the stock's RAM (the fmctools/figOS fork, `boards/wp2/`:
`wp2_phone_link`, `wp2_note`, `wp2_message`). Addresses for JX402 `1.0.0.73`.

| What | Finding | Confidence |
|---|---|---|
| Link | `linkFlag` u8 `0x3804AE43` (the ux2sys `0x31` getter `0x100D09D8` reads it): `SetLinkFlg` `0x100D0990` sets it after the phone app's time sync, `ClearLinkFlg` `0x100D0948` clears it on a disconnect | high (static) |
| Message list | `FUN_100C45A4(record, len)` (ANCS and the phone app's messages) stores into user block 0 `0x380077F8` + `0x47DC` = `0x3800BFD4`: 10 entries × `0xFC`; `+0` recency (1 newest, the others +1, 0 or 10 reused), `+1` app type (`recon-cinder-stage3.md` "App types"), `+2` record byte 1, `+4` u32 time (byte-swapped from the record), `+8` title ≤ 60 B (NUL at `+0x43`, cut to whole UTF-8), `+0x44` text ≤ `0xB5` B (type `0x29`: 4 bytes first); `+0x47D8` u16 count ≤ 10 | high (static) |
| Message popup | after storing, the ANCS parser (`0x10052B22`) and the phone app's message command (`0x100D4E98`) call `0x101B9EEE` → `msgbox_cache_popup(0x105, 0)`; the third store (`0x1006E076`, the stock's own health reminders, type `0x29`) opens its box through `0x100D61A8(0xFC, 0x105, 0)`. The figOS firmware (`firmware.toml` `no_message_popup`) turns the first two `bl` into `nop.w`: the message is stored and event `0x16` still posted, no popup, no vibration, no wake | high (static); emulator: no popup over figOS |
| Panel on | `0x100C19C8(id, ms)` (opening `0x105` takes it for 2 s, `0x100D75EA`) holds only a partial lock (`0x100F0CD4(0, 7)`): it does not light a blank panel (emulator). A full lock does: `0x101B59A8(id)` → `0x100C1634(1, 0, id)` → `0x100F0CD4(1, 7)` (`sys_wake_lock` type 1, as the bind does with `0x101BACB4(1)`): late-resume, `Exit S1 app`, `display blanking off`; `0x100C1858(id)` releases it and restarts the auto-sleep time. The popup's buzz is `FUN_100E58D0`'s ux2sys `0x26` set, skipped under do-not-disturb | high (static + emulator) |
| Do-not-disturb | ux2sys `9` getter `0x100E16A0(u32 *out)`: all-day flag (`0x100E0A94`) or the timed window (`0x100E0ACC`, `0x101B9A90`), result also cached at `+0x1C` | high (static) |
| figOS | the fork's `boards/wp2/board.c` polls every 250 ms (awake and paused): a new newest entry (slot, time) read the same at two polls is posted with `fig_notify` (its sound: figOS's buzz); first a full wake lock under id `0x105` lights the panel, the card follows at RESUME and the lock goes then (or after 5 s). Under do-not-disturb it only goes into the list. At start every stored entry goes into figOS's list, quietly, oldest first. Health reminders (`0x29`) are left to the stock. The list is not kept through a reboot (emulator: empty after `AT REBOOT`) | emulator: FUN_100C45A4 called on synthetic records and entries written by gdb |
| Not checked | a real ANCS or phone-app notification (the emulator has no phone); the link flag on the watch | — |

## Settings: Double press

Stub 25 (fw/wp2-stub/src/settings.rs, key.rs). Emulator, JX402 1.0.0.73.

| Item | Finding | Confidence |
|---|---|---|
| Settings layout | `setlist_view` (`0x44`) is a generic presenter (`0x100D587C`) with descriptor `0x101F1EB8`; its layout `0x100B5329` sits at `+0xC`, as in the app list's style descriptors. Header v12 points that word at the stub | high (emulator) |
| Rows | 13 rows. Each one is a `vimg` (`0x1005A015`) in the list `data+4` (`data = *(view+0x14)`), stored at `data+8+4i`, CLICKABLE, CLICKED (7) → `0x100B52CD`. That callback looks the target up in the row array (index < 13 → `OPEN_VIEW(table[i])`), so an extra row never reaches it. Background: `data+0x12C`. Row `i` aligns to row `i-1` with `OUT_BOTTOM_LEFT` (0xD), gap 8; row 0 aligns `TOP_LEFT` 0x10, 0x78 | high |
| Row content | `0x101B429E(row, icon, title, subtitle, data)`: icon at (0x18, 0x28), title at (0x54, 0x13), subtitle at (0x54, 0x3D) colour `0xAD55`; title and subtitle are `{char *, 0}` records that the label re-reads on refresh. Icons are `lv_img_dsc` at `data+0x84+12i`, titles at `data+0x144+8i` | high |
| Order | 0 Watch face settings, 1 App view, 2 Display & Brightness, 3 Sounds, 4 Return to watch, 5 Do Not Disturb, 6 Quick Gestures, 7 Haptic, 8 Workout detection, 9 Language, 10 System Menu, 11 User Guide, 12 About | high (emulator) |
| Our row | 14th, below About, with row 0's watch icon. Its subtitle is `StubRam.pick_name`, read from `dbl.cfg` at layout. The loader's pop back lays Settings out again, so the subtitle is fresh | high (emulator) |
| "Hidden apps" | 15th row, Cinder and Ember from stub 43, with row 1's icon (App view): docs/firmwares.md "Hidden apps" | high (emulator) |
| "Activity" | between them in Ember from stub 50, with row 8's icon (Workout detection). It opens our screen in the place of the deleted view `0x8F` (`breath_result_view`); a right swipe leads back, the crown to the face, as from the stock pages | high (emulator) |
| Double press | the launcher key callback (literal `0x1005E170` → `0x1005DB09`) gets `0x04000001` only when no view took it. A second press within 400 ms → `launch = slot + 1`, `OPEN_VIEW(0xF0)`. The first press stays the stock's (face → app list, else the clock) | high (emulator) |

From stub 36 the byte may be an action (`layout::DOUBLE_ACTIONS`): ux2sys `0x4E` 1 / 2 (play / pause, by `0x4D`), the
all-day do-not-disturb set `0x1C` {0 / 1} (its word: `0x380077F8 + 0xEC`), views `0x86` (flashlight) and `0x43` (find my
phone). Cinder keeps `flash_light_view` for it.

## Message popup: open and buzz

Stub 36 (fw/wp2-stub/src/notes.rs). JX402 1.0.0.73.

| Item | Finding | Confidence |
|---|---|---|
| Open | `FUN_100E58D0(mid)`, one caller: `bl` at `0x100D7496`, on the UI thread, for every message popup (mid `0x105`). Under do-not-disturb it returns before the buzz | high (emulator) |
| Buzz | in it, `bl 0x100E08B8` (ux2sys set) at `0x100E595A` with prop `0x26` (motor), `&pattern`, 4 and `r4` = mid; `0x100E5948` sends `0xFFF` (stop) just before | high (emulator) |
| Patterns | RAM table `0x380235B0`, count u16 at `+0x78` = 10, entries of 12 B: `on, off, count, gap` u16, `total` u32 ms. Entry 9 is empty and unused: ours. The player checks `total` when a pulse ends and before the next one starts | high (static), entry 9 in the emulator |
| Player | `0x100FB330(dev, strength, pattern)`; the same pattern again without a stop in between goes on with the old counters | high (static) |

## Upgrade screen

Stub 38 (fw/wp2-stub/src/update.rs). JX402 1.0.0.73.

| Item | Finding | Confidence |
|---|---|---|
| Screen | msgbox `0x114`, proc `0x1006B2EC` (msgbox table entry at `0x10001508`), opened by `ota_view_init` `0x1006B3A8`: an arc, the percent and "Upgrading..." in the watch's language (texts `0x101EC300`, 16 B per language), the label at `+0x1C` of the data its paint timer (cb `0x101AE016`) has as user_data; the stub sets its own text there. LVGL timer list `0x3802B0D8`. `0x115` is loading, `0x116` the end of an OTA | high (emulator) |
| Percent | u8 `0x3804852C`, set by `0x1006B39C(percent)`; the screen's own timer (888 ms) paints it. With the safe-mode byte `0x3804852B` set and 0 % it shows "Please connect to the app to upgrade again" instead | high (static), percent emulator |
| Keys | it handles the button (`0x04000001`) and the swipe back (`0x71`) and does nothing: only a close takes it away | high (emulator, button) |
| Open, close | thunks `0x101B9EEE(mid, arg)`, `0x101B9EF6(mid, 0)`, from any thread. As every msgbox it takes the focus from the view below (DEFOCUS) and gives it back (FOCUS) | high (emulator) |

## Accent setting (loader of 2026-12-18): no new stock addresses

The user's accent (docs/accent-color.md, "Setting") reads only the face list already recorded above, re-checked for
this loader: `WfmPara` at `0x3801AE50` (JX402 1.0.0.73) and `0x38026CAC` (Watch 3 Pro 1.0.1.77), active entry `+7`
for the color index; the emulator runs of 2026-12-18 read count, active entry and color there on both models. The
setting file goes through the stock fs calls the loader already uses (`plat::fs`). Nothing else in the stock image
is touched.

The custom color (loader with setting version 2) adds no address either: it lives in the same setting file, read with the
stock fs `read` the loader already uses.

## Quick settings, font and accent (Ember, stub header 19)

JX402 1.0.0.73, Ghidra on a scratch copy of the project, then the emulator (2026-12-24).

| Item | Value | Confidence |
|---|---|---|
| Control centre | view 1 `ctrl_center_view`, record `0x10000680`: proc 0, presenter `0x1006E45D`, attributes `0x101`. The presenter hands its descriptor `0x101ECE54` (scene `0x3384061C`, data `0x20C` B) to the common one, `0x100D587C`: layout `+0xC` `0x1006EE5D`, refresh `+0x10` `0x1006EC21`, load `+0x1C`, unload `+0x20` | high |
| Our proc | the record's proc = `wp2_shade`, presenter 0. It returns `VIEW_LAYOUT(id)` at PRELOAD, builds at LAYOUT (3), refreshes at FOCUS (7) and PAINT (5), deletes its root at DELETE (4). Drag, focus and the view cache work as for the stock view; its scene and fonts are not loaded: `ResFbHeap` with it open 2,757,516 B free, 2,573,092 B on Cinder. The launcher lays it out at boot already | high (emulator) |
| Stock tiles | click cb `0x1006E960`: do not disturb (get 9, set `0x1C`), power saving (`0x61`; on through view `0x98`, argument 10), raise to wake (`0x77`), brightness (`0x1A`: 0..4, bit 8 = automatic), settings (`0x44`), flashlight (`0x86`) | high |
| Font open | `0x100DF9A0(lv_font_t *, path)`, 365 callers, opens with one `bl 0x10185C30` at `0x100DF9A6`; 11 other callers of `0x10185C30`, and the App Loader, go past it. All of them read the file through `0x10182DCC(path)`, whose one `bl fs_open` is at `0x10182E32` (Ember's hook) | high |
| Text fonts | LVGL's binary font (`lv_font_conv --format bin`): tables head, cmap, loca, glyf, kern (not read). The reader takes cmap formats 0, 2 and 3, loca u16 or u32, fields of up to 7 bits for x, y, w, h, drops the fraction of an advance, unpacks compression 1 (each row XOR the one above, runs). Glyph 1 stands in for a missing letter. An open font is shared by path; at most `*0x380436E4` at once. Glyph cache: `{path, size}` table `0x101EACA0`, `0xA000` for font24M, 28M, 32R, 32M and sans32, else min(file size, `*0x3804360C`), in slots of size² · bpp / 8. The files hold only the letters of the stock's own texts (font28M: 1440, no Щ), sans32 (2 bpp, the rest 4) has 36,020 | high (decompile; the packing checked on every glyph of font32M) |
| Baked font | `lv_font_get_glyph_dsc_fmt_txt` `0x101384F1`, `lv_font_get_bitmap_fmt_txt` `0x1013849D`; 8-byte glyph records, 4 bpp works, the cache pointer may be 0 | high (emulator) |
| Stock accent | `movw #0xFA23` at 54 places, no literal word. They go to `lv_obj_set_style_{bg,text,line,…}_color` (tail `b.w 0x101C6F9A` at `0x101C7374`, `739E`, `73D2`, `7406`, `743A`, `748C`, `74C0`), `lv_style_set_text_color` (`b.w 0x1013B0A4` at `0x101CC77E`) and `lv_chart_add_series 0x10136128` (4 of its 22 calls) | high |
| Pictures | `0x101878E4(res, item, mode)` decodes one into the list at `0x380437D8` (newest first; words: 4 width, 5 height, 6 bytes a pixel, 8 pixels, 15 next), then cleans the cache: `bl 0x101BEE00(pixels, size)` at `0x10187C54`. 95 or so icons and the voice animation of `bt_watch.res` have the accent | high (emulator) |
| Face colors | `0x100DAC8C(index 0..9)` reads the table of ten RGB565 colors at `0x101FF59C` (literal `0x100DAC9C`): FA23 429E 5AEC FFFF D0C4 FE20 1D8B 351E 621C EA4F. Three callers: the editor's dots (view `0xDB`, `0x100B2586`) and the faces' lines and arcs (`0x101B9222`, `0x101B9296`). The entry's `+7` is this index + 1 | high (emulator) |
| Face slots | The editor's "Function" page (view `0xDB`, faces with bit 2 in the entry's `+4`). A slot's frame is an item of type 8 in the face's file, a picture (`TRUE_COLOR_ALPHA`): `0x111` a red rectangle 450 × 228, `0x118` a red ring 134 × 134. `0x100DD5AC` makes it a clickable `simple_img`: `bl 0x1005A02C` at `0x100DD9DC` gives it the picture, the literal `0x100DDA68` is its SHORT_CLICKED callback (`0x100DDEC1`), which opens the list. The page draws the face at 0.68 of its size | high (emulator) |
| Picture thread | `res_…`, 1256 B of stack: 548 never used on Cinder after a walk through settings, 292 with a file read in the picture hook | high (emulator) |
| On and off pictures | by place in `bt_watch.res` from 1 (word 1 of the list's record): switch on 610, 1564, off 611, 1565; ticked circle 336, 593, 612, empty 594, 613. The on ones are one white with alpha, 3 bytes a pixel | high (emulator) |
| App and Settings icons | by the same place: app list and Grid 544 to 568, 96 x 96 (the list's order, but 565 Cycles, 566 Reminder, 567 World clock, 568 Active Score); Settings 577 to 588 and 590 (Workout detection), 40 x 40; all RGB565 with alpha. The Watch 3 Pro's list has 851 to 880, one byte a pixel, most of them | high (emulator) |
| Transitions | style property `0x67` = `{u16 *props (0 ends it), user_data, path_cb, time, delay}` works on states; `lv_obj_get_style_prop(obj, part, prop) 0x101C6E07`; clip corner is `0x17` and cuts children | high (emulator) |
| Gradient | `bg_grad_*` (`0x22`..`0x25`) goes to hardware: the emulator stops at a write to `0x40070504`. Not tried on a watch, not used | high (emulator) |
| Not checked | a real watch: drawing speed, colours, how smooth the motion is | — |

## Icon type (Ember, stub 60)

Settings > Icon type (`icon_menu.rs`, in the deleted `breath_view` `0x8C`'s place; Activity's screen keeps
`breath_result_view` `0x8F`): one row cycling FMC (figOS's Material set,
`fw/icons/apps`, the default), Accent (Hugeicons, `fw/icons/mine`) and Stock. The picture hook draws by `StubRam.icon_type` (one byte in
`/NAND:/wp2apps/icons.cfg`, read with the accent at boot; in `pick_name`'s last bytes, so nothing after it moves). Accent re-blends each baked ink step between the system's disc and stroke
(`accent::paint_accent`, `icon_disc`/`icon_stroke`: the accent's hue, the disc desaturated and dark, the
stroke saturated and light); Stock repaints the stock pictures' accent like any other and restores the
Settings glyphs. Checked in QEMU (2026-12-31, `tests/test_ember_icons_e2e.py`): all three types'
decoded pixels, and a live tap through the picker (the hook runs at decode, so a switch shows on the next
decode of each icon).

## Exercise records

JX402 1.0.0.73, disassembly and the emulator (2026-12-31). A workout's record is data_storage type 7: 15 of them in NOR, a
`0xB8` B object with the store's tags, a u16 count at `+8` (always 1 here), then 160 B: a `0x38` B header for the phone and
the 104 B summary (`docs/abi-1.4.md`, "Exercise").

| What | Where | Confidence |
|---|---|---|
| Save | `0x100C8A50(summary)`, called at a workout's end (`0x100C9348`) with `0x3800CAB0`: builds the header (start, duration, type, average pulse, kcal; end time = now at `+0x1C`; `+0x20` = 1 for an outdoor sport), then `motion_storage_write` `0x100C6114(7, record, 160)` | high (emulator) |
| ... type 7's | `0x100C6BF8`: flushes the GPS points when `+0x20` is set, appends the record (`0x101B5A6E(7, -1)`), clears the RAM object `0x3800E098`, adds 1 to the records not synced yet, u32 `0x38007828` | high |
| Sync | `0x100C5FE0(out, bytes)`, by `motion_storage_read` `0x100C61A8(7, …)`: takes the records from the oldest not synced on and counts `0x38007828` down. At 0 it hands out the RAM object if its count is not 0, and copies as many records as that count says. So an append without this save loses records and reads past the buffer | high (emulator) |
| Reading | ux2sys `0x3D` sets the cursor, 0 = the newest (it lets one past the end through), `0x3C` the summary there, `0x3E` the number, `0x34` the running workout's (`0x3800CAB0`). `ux2sys_get` returns NULL when the property's function fails | high (emulator) |

## Activity rings (Ember, stub 49)

JX402 1.0.0.73 (Ghidra) and jx402_08 1.0.1.77 (disassembly), then the emulator with made-up totals (2026-12-28). A ring's color is an
sRGB word turned into RGB565 where it is used; `RING_WORDS`, `RING_MOVW` and `WP3_RING_WORDS` in `src/wp2apps/firmware.py` have every
place.

| Item | Watch Pro 2 | Watch 3 Pro | Confidence |
|---|---|---|---|
| Rings | views `0x78`, `0x79`, layout `0x10081C95`, one ring `0x10081BE4(parent, sRGB, size)`: calories `0xFB471F`, exercise `0xE3E1E6`, stand `0xABABAF`; the rest of the ring `0x2966` | the same views, layout `0x10076819`, refresh `0x10076371`, three words at `0x1021A1F8` (stand `0x777777`); the rest `0x18C3` | high (emulator) |
| Cards | widget `0x5D`: rings `0x1009BD54`, the same three words again, the rest `0x5AEC`; its numbers `movw r1` | card `0x112`: words at `0x1021A420`, numbers `0x100799A4`, `AC`, `B0`; card `0x108`: numbers `0x1021A4DC`, arcs `0x1021A4BC`, in the order calories, stand, exercise | high (emulator) |
| When a card shows | | card list values (table `0x102352D6`): `0x21` is card `0x112`, in the stock list; `0x18` is card `0x108`, not in it, so only a list from the phone brings it up | high (table), phone app not checked |
| Icons | `bt_watch.res` 537, 538, 539, RGB565 without alpha on black | 818, 819, 820 (in a circle), on card `0x112` 836, 837, 838 and the dots 839, 840, 841; 821 to 823, black, go on a filled ring | high (emulator) |
| Totals | `0x3800ACDC` (ux2sys `0x15`): `+0x198` exercise minutes, `+0x1A4` kcal, `+0x1B0` u8 stand | `0x3800E1AC`, the same offsets; goals `0x3800A548` (ux2sys `0x36`) | high |
| Not checked | a real watch | | — |

## Activity screen (Ember, stub 50, header 25)

JX402 1.0.0.73, disassembly, then the emulator with made-up totals (2026-12-28; tests/test_activity_e2e.py). Our proc:
`fw/wp2-stub/src/activity.rs`, its geometry `fw/wp2-core/src/rings.rs`.

| Item | Value | Confidence |
|---|---|---|
| View | `0x79` (record `0x10000938`), presenter `0x10081DF5`; `0x78`, presenter `0x10081DD9`, is the same screen with something more, left to the stock | high |
| Opened | from the app lists by `0x10081319` = `0x101D7EF8(vlist, 0x79)`: a view cache of `0x79` on, a swipe up goes to `0x7A` steps, `0x7B` calories, `0x7C` exercise. `OPEN_VIEW(0x79)` opens it alone | high (emulator) |
| Refresh | `0x10081AA4`: totals `0x15` as above; goals `0x33`: `+0` steps, `+8` kcal, `+0xC` exercise, `+0x18` u8 stand. Without a timer: ours fills in at FOCUS and PAINT | high |
| Looks | from jx402_08: view `0x79`, stadiums 460, 380 and 300 wide, 36 thick; card `0x108`, three arcs of 135 degrees, 230 across, 50 thick, and the steps: ten segments of 16 degrees, 18 apart, 42 thick, from 316 degrees, one lit for each full tenth of the goal, with a 13 px bright rim | high (emulator) |
| Round ends | `arc_rounded` rounds the end's middle towards the arc's, so it stands up to 2 px too far in; ours are circles of their own (`turn` in rings.rs) | high (emulator) |
| Style ids | `border_width` `0x32`, `arc_width` `0x50`, `arc_rounded` `0x51`, `arc_opa` `0x53`, `pad_left` `0x12`, `img_opa` `0x46`, `img_recolor` `0x47`, `img_recolor_opa` `0x48` | high (emulator) |
| Widgets with an icon | grey, wide: 7 calories, 13 stand, 19 exercise; grey, round: 8, 14, 20; round, filled with the accent: 11, 17, 23. All share the 40 x 40 pictures `bt_watch.res` 8, 9, 327, 328, so ours recolors the object: child 0 of child 0 of the widget's container (`ctx + 0x10`), child 1 for 13, whose chart comes first. What the creates return is no sign of success. `RING_WGTS` in `src/wp2apps/firmware.py` | high (emulator) |
| Not checked | a real watch | — |

## Charging screen (Ember, stub 54, header 26)

`fw/wp2-stub/src/charge.rs`, after @krtkygpta's (cmf-flint-firmware). JX402 `1.0.0.73`.

| Item | Finding | Confidence |
|---|---|---|
| Table of the boxes | from `0x100013E8`, 16 bytes a box: `{u16 id, u32 bytes of its memory, 0, proc}`; the charger's (`0x106`) is at `0x10001458`, 0x130 bytes, proc `0x10068CA5`. `firmware.CHARGE_PROC` (`0x10001464`) replaces the proc | high (emulator) |
| Proc | `(id, event, arg, box)`: `0x19` create (0 = done), `0x1A`/`0x1B` gone, `0x1C` refresh, `0x1D` key (`arg` = `{key, u8 taken}`). `box` is an `lv_obj` of 466 px, its user_data (`+0x10`) the box's memory, zeroed | high (emulator) |
| The box stays | after `0x1A` the caller deletes the box's children and hides it, and the next box gets the same object: no styles, flags or callbacks on it | high (emulator) |
| When | the box comes with the charger and at every wake on it; a call takes its place. Closed, the screen sleeps after 5 s, by a tap as by the crown | high (emulator) |
| Arc | without a value `lv_arc`'s indicator has the constructor's angles, 135 to 270 | high (emulator) |

## Music screen (Ember, stub header 24)

JX402 1.0.0.73 and jx402_08 1.0.1.77, disassembly, then the emulator with a phone made of RAM stubs (2026-12-28;
tests/test_player_e2e.py, tests/test_ember_wp3_e2e.py `test_player`). Our proc: `fw/wp2-stub/src/music.rs`.

| Item | Watch Pro 2 | Watch 3 Pro | Confidence |
|---|---|---|---|
| View | `0x90` `music_main_view`, presenter `0x10073F59`, descriptor `0x101ED228` | `0x90`, presenter `0x10060A81`, descriptor `0x10218564` | high |
| Properties | link `0x31`, media there `0x4C`, playing `0x4D`, command `0x4E`, info `0x4F`, volume `0x50` | `0x34`, `0x53`, `0x54`, `0x55`, `0x56`, `0x57` | high |
| Info, volume, commands | title at 0, artist at `0x41`, 0x41 bytes each; `{u8 most, u8 now}`; 1 play, 2 pause, 3 previous, 4 next, 5 louder, 6 quieter | the same | high |
| Repaint | the phone's media message posts event `0xD3`; the launcher (table at `0x1005E054`, entry 8, `0x1005E3F9`) posts PAINT to `0x90`, `0x91` and `0x64` through `0x101AD11E(view)`. Nothing repaints it by a timer | launcher table at `0x10045A78`, `0x10045FB9`: `0x1019DD58(5, …, {0x90, 0x10A, 0x91}, 3)`; one view: `0x101D5720(view)` | high (static); the post itself: emulator |
| Keys | message 13, data `{u32 key, u8 taken}`. Quick Gestures `0x20000036`, `0x10000036`: properties `0x8F`, `0x90`, bit 2 next, bit 3 previous | the same keys: property `0xBB` asked with 2 or 3 in its first byte, +0 u8 on, +0x1A u16 action (1 play or pause, 2 previous, 3 next, 4 louder, 5 quieter). The user's button `0x40000001`: asked with 0, three slots of 8 bytes from +9 `{u8 kind, u16 action}`, kind 2 is music | high (static), emulator with faked settings |
| On the cards | widget `0x5C` (class 3, tap `0x90`, entry in `wgt_reg`): create `0x100A3165`, update `0x100A2FF5` every second, title and three pictures, no artist | no music widget in `wgt_reg`; view `0x10A` `card_music_main_view`, presenter `0x10060A9D`, descriptor `0x10218534`: the music screen as a card | high |
| Volume popup | hides after 2 s; the crown sends a step every 6 events and buzzes (property `0x26` = 8) | the same | high (static) |
| Not checked | a real phone: how fast the answers come, long titles, the volume of an Android phone | | — |

## Watch 3 Pro: Ember (jx402_08 1.0.1.77, stub header 0x10)

The same features as on the Watch Pro 2, re-derived by matching functions and proven in the emulator
(tests/test_ember_wp3_e2e.py). Every address the shared code uses is in `firmwares/ember/wp3-stub/src/stock.rs`, every
patched site in `src/wp2apps/firmware.py` (`WP3_POST_CALLS`, `WP3_GESTURE_SCROLL`, `WP3_SCROLL_BAR`, `WP3_ACCENT_*`,
`WP3_CARDS_READ`, `WP3_FONT_OPEN`, `WP3_SLOT_FRAME`).

- Control centre: view 1, presenter `0x1005A471`, descriptor `0x10217E30`, tile callback `0x1005A70D`; the presenter all
  views share is `0x100CFDB8`. View ids 0x43, 0x44, 0x86 and 0x98 are the Watch Pro 2's.
- Properties: do not disturb 9, battery 0x0A, brightness 0x1A, phone link 0x34, always-on display 0x74, raise to wake 0x7E,
  power saving 0x68 (setter `0x100DBB2D`, getter `0x100DBB91`; its question is view 0x98 with argument 10, the stock's
  switch `0x101CFFB0`; while on, view 169 is all there is). 0xC4 is the sleep mode (0xD0 by hand, 0xD2 by schedule,
  question argument 0x13, `0x101C9148`), not power saving.
- A focused view draws nothing until its first update message: 0xB, `0x101F8A0A(view)`. The stock's views send it
  themselves; ours has to.
- Pages are dragged on `displayworkq` (gesture table `0x10232E8C`: begin `0x1019D185`, scroll `0x101F93F7`, end
  `0x1019CFD5`), where `gui_malloc` asserts. So the dots' timer cannot be made there: the scroll hook sends view 1 a message
  (`0x101959F8(view, msg, data, 0)`; the dispatcher `0x101A132C` hands any message to the view's proc), and it is made on
  `ui_service`.
- Structures: LVGL object fields from 0x14 on are 4 further than on the Watch Pro 2. Scroll bar: timer 0x58, list 0x5C,
  page 0x60, total 0x64, width 0x70, flags 0x78. Layer 0x20 bytes; graphic buffer 0x24 `{pixels 0, format 4, w 8, h 0xA,
  stride 0xC, bpp 0xE, usage 0xF, refs 0x1C}`. View manager `0x3805CFB4` (focused +0x44, flags +0x62, mutex +0x6C), view
  flags +0x14, dirty +0x15. View cache `0x3805CE4C`. Pictures list `0x3805CC94`.
- Layers are posted from `0x101A299A`, `0x101A37A8` and `0x101A389E`.
- `bt_watch.res`: switch on 626 and 995, off 627, empty circle 934; the ticked circle 933 is orange in the stock already.
- Orange that does not pass the hooked setters and stays: `0x100CF89C` (four), `0x101C6C50` (two), `0x1006AB46`,
  `0x1014492C`, `0x10040A88`.
- Resource versions: `0x10215740`, `{char *path, u32 file id, u32 version}` x 6 (the Watch Pro 2's are pairs without the
  path). res_e, 47 MB, is 19 `.ajs` stretching videos, read only by Exercise and AI Coach.
- Text fonts: opened at `0x101968FA` (`0x10115F18`) from `/NAND:A/`, `/NAND:C/` and `/NAND:B/`. Messages use `sans36`,
  2 bits a pixel, where the Watch Pro 2 has `sans32`.
- App list: the entries' order is the bit order of `KEEP` in Ember's stub. The Grid (style view 0xA0) has one array of 30
  objects and places as many as its container has children, so a deleted entry's icon has to be deleted, not hidden.
- Cards: CardList reads its property at `0x100949EC` (`0x100DA35C`); a card of type 3 names a page by an index of its
  own, not by a view id (`MAPPED_VIEWS`, `fw/wp2-core/src/cards.rs`). Widget registry `0x1009498C(id)`, view records
  `0x101A12E4(id)`.
- Slot frame: `simple_img_set_src` at `0x100D60B0`, class `0x102155E0`, its picture at +0x30. DataPulse has a round
  frame and a half disc. A translucent `lv_draw_rect` there can go to the GPU as a path in a mode the emulator does not
  know ("unimplemented write at 0x40070504"): it stops the emulator, it is no fault of the firmware.
- The stock already has the animation of opening a view and the back swipe that follows the finger.
- Stacks at their lowest in the emulator: `displayworkq` 272 bytes free, the same as without Ember; `lvglworkq` 452
  (580 without).
## Goal buzz (Watch 3 Pro, stub header version 5)

A face's type 5 procedural widget (Briqbot's tap-through clips) can ask for a buzz on its goal clips. The flag is bit
value 2 at payload offset 0x14 of the face's 0x5C record (`goal::GOAL_BUZZ`; value 1 is the Pro 2's replay-on-wake
flag). The stock firmware never reads that byte (create 0x100D7F25 and update 0x101D5C83 read the record's other
fields only), so a flagged face behaves the same on stock 1.0.1.77: tested in the emulator, no fault, no buzz.

- Widget type table 0x1022082C, entries of 0x18 bytes (type, create, destroy, update, tick, optional). Entry 5:
  create word at 0x102208A8 (0x100D7F25), destroy word at 0x102208AC (0x101D5C4D). The patcher swaps both words.
- Type 5 create allocates 0x1C bytes of state at record+0x24 and registers the tap handler 0x101D5C1F (event code 7,
  user data = state) through the literal at 0x100D7FAC, the only reference to that value. The patcher points the
  literal at the stub's handler, which calls the stock one first.
- The stock handler sets state+0x14 = (clip + 1) % 3. The stub buzzes after the handler when the new clip is 1 or 2.
- The rhythm runs on an lv_timer (20 ms) that reads `sys_clock_tick_get` (ms). It does not count ticks, because LVGL
  runs the timer about every 33 ms in the emulator and counting stretched every blast. Pattern 260 on, 120 off,
  260 on, 120 off, 680 on. Every blast stays under the chip's 1 s continuous re-arm.
- The state (the flagged widgets, the timer, the tap's tick, the last strength) is in `layout::Wp3Ram`, past
  StubRam's 0xE00 ceiling: StubRam itself is full.
- `stock_vibrate` 0x100DA77D goes straight to the haptic driver's ops (`*0x380270AC`, ops+0x18) and checks no user
  setting, so the watch's vibration level and Do Not Disturb do not mute it.
- Emulator proof (motor.log, two goal taps then one back to the clock): flagged face 3 blasts per goal tap and none on
  the third tap; the same face unflagged and the flagged face on stock firmware: nothing.

## Crown reversal after a finger scroll (Watch 3 Pro, stub header version 6)

On a list the crown scrolls (flag `1 << 30`, `docs/abi-1.2.md` "Crown"), the first crown click back the other way
after a finger scroll did nothing, in the stock app list and Settings as in app lists. Each detent turns into a 2 px
scroll vector, and the scroll object picker keeps a running sum the vertical branch never clears.

| Fact | Detail | Confidence |
|---|---|---|
| Crown path | indev proc `0x101375B8`; `r4` the indev, `r7 = r4 + 4` its proc (`adds r7, r4, #4` at `0x10137714`). Knob flag check at `0x10137878`, step at `0x10137886`: `enc_diff > 0 ? -2 : 2` | high (static) |
| Vertical branch `0x101378A4` | `movs r1, #0; strd r2, r1, [r4, #0x34]; str r1, [r4, #0x30]`: vect.y = step, scroll_sum.x = 0, vect.x = 0. scroll_sum.y (`r4 + 0x3C`) is left as it was | high (static) |
| Horizontal branch `0x10137926` | `strdne r2, r1, [r4, #0x30]; strne r1, [r4, #0x3C]`: vect.x = step, vect.y = 0, scroll_sum.y = 0 (the other axis) | high (static) |
| Picker `0x101E3D90` (`r0` = proc) | adds vect to scroll_sum first (`proc + 0x2C/0x30` into `+0x34/0x38`, so indev `+0x30/0x34` into `+0x38/0x3C`), then looks for an object that scrolls that way by at least 2 px. Called with `r1 = 2` at `0x101378C0`; NULL puts the old act_obj back and the detent is dropped | high (static) |
| The lost click | after a finger scroll each detent leaves its 2 px in scroll_sum.y; the first detent back only cancels it to 0 and the picker finds nothing | high (emulator: one shift of 0 at each reversal on stock, none with the hook) |
| Hook site `0x101378A6` | the `strd` (`c4 e9 0d 21`), the only 4-byte instruction of the branch, becomes `bl` to the stub's `crown::wp3_crown_vertical`: the same `strd`, then `str r1, [r4, #0x3C]`, `bx lr`. `r1` stays 0 for the stock `str` after it; `lr` is free (the proc pushed it and calls `bl` all through). Stub header field 16 | high (static, emulator) |
| Watch Pro 2 1.0.0.73 | the same code: knob path at `0x101269FE`, vertical branch `0x10126A36` (`strd sl, r2, [r4, #0x34]; str r2, [r4, #0x30]`, no `+0x3C`), horizontal `0x10126AC2` clears `+0x3C`, picker `0x101C51FE`. Not hooked | high (static); not run |

## Face colors and the stock orange (Watch 3 Pro; stub header version 8 hooks the editor)

| Fact | Detail | Confidence |
|---|---|---|
| Face color table | `0x10235316` (the literal at `0x100D2C84`; an earlier note said `0x1023531A`, which is 4 bytes in), seven RGB565 `u16`: `FA23 5AEC D0C4 FE20 1D8B F719 D73A` (Orange, Grey, Red, Yellow, Green, Cream, Mint); getter `0x100D2C74` (index in, color out). One table for every stock face | high (static, emulator: each face color drawn) |
| Entry `+7` | index + 1; 0 = never set, and each themed layer uses its own default index from the face resources (`0x101D5772`, `0x101D57E6`, `0x101D584E`, `0x101D58CA`) | high (static, emulator) |
| Colour page | shown when bit `0x02` of the entry's att byte (`+4`) is set. Stock list in the emulator fixture: `0x112` Duskscape att `0x0A`, `0x114` Lumen Beam `0x08`, `0x113` CitrusDash `0x0E`, `0x335` Vive Lite, `0x336` BriqBot, `0x337` Rainbow Lollipop, `0x338` DataPulse `0x08` | high (emulator) |
| set_color `0x100D5A94` | `(list index, color index from 0)`: refuses a photo face (kind check), writes `+7`. get `0x100D5BB0` answers -8 when unset | high (static, emulator) |
| Face editor | view `0x100A5DC4`; its dot scroller `0x101CF0EC` calls set_color at `0x101CF128` (`06 f7 b4 fc`) when the editor opens (the current color, or the default) and on each vertical swipe (`0x101CF1BE`, up = next). Leaving the editor (`0x100A5D84`) calls `WfmPara_Save` `0x100D577C` (the RAM mirror; NOR type 1 at power off) | high (static, emulator) |
| Off-screen write | a color written while the face is not shown appears when the clock view is rebuilt | high (emulator) |
| "Already the last colour" | `0x10268396` belongs to the flashlight (`0x10080FC0`), not the face editor | high (static) |
| Stock orange | (not patched by FMC: Ember's setter hooks draw the accent, "Watch 3 Pro: Ember") `0xFA23` appears in code only as `movw rN, #0xFA23`, 75 times, each in a function that pushed `lr` and none in an IT block, plus palette entry 0. No other shade of it in code. Calls that take it: text color `0x101E662E` (28), bg color `0x101E64A4` (15), style text color `0x101EBC82` (8), arc color `0x101E65FA` (7), `0x100CF89C` (4), chart series `0x10144748` (3), others | high (static) |
| Kept stock | `0x10075FC4` (ACT_CALORIES text), `0x10075B44` and `0x1005CE58` (chart series), `0x10064568` (sleep sporadic bars), `0x1007EFA0` (vitality bars), `0x1009AC48` (pressure chart series): data colors next to fixed orange bitmaps | medium (static; the emulator has no data to draw them) |
| Bitmaps | app icons, the Activity flame, the sleep moon and the "No record" note are orange images, untouched by any `movw` | high (emulator) |
| Emulator quirk | CitrusDash's tint draws with red and blue swapped (Orange shows blue); its picker preview is orange | high (emulator); not checked on a watch |
