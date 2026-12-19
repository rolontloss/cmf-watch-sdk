# Read-only storage inspection

`cmf_wp2_app::storage::Storage` reports writable capacity, partition reservations, installed apps and a
bounded file listing. It is available to any app, including canvas apps; it does not require a Storage app or
create an LVGL root. The backend targets Watch Pro 2 firmware 1.0.0.73 and Watch 3 Pro firmware
1.0.1.77 using model-specific filesystem entry points and dirent sizes.

This is an additive loader service. The `Api` table, ABI major/minor, `.wp2app` format, existing LVGL records,
slot paths, menu ordering, widget/PUSH behavior and stock OTA sequence are unchanged. Existing binaries do not
need rebuilding. Own-app persistence remains on `Api::load_data` and `save_data`; this service does not replace it.
No firmware update is required for this service; stub 8 is required only when using slots
8–15.

## Use from an app

Open with `Storage::open(api)`. A loader without service v1 returns `storage::UNSUPPORTED` (-95), including
when its command decoder answers -22. Show an update message and keep normal navigation available. Probe
support at runtime; the ABI minor alone does not prove a loader has this service.

- `capabilities()` returns the service version and limits, including the active stub's 8, 16 or (Watch 3 Pro, stub 21) 24 app slots.
- `filesystem()` refreshes measured FAT data-cluster capacity and free bytes, the allocation unit and logical
  sizes of SDK package/data/widget/loader files. These file sizes are subsets of used space, not additional
  allocations. It does not treat firmware reservations as writable space.
- `partition_count()` and `partition(index)` read the checked stock partition table. Offsets are relative to
  each record's device; partitions on different devices cannot be summed as if they shared an address space.
- `installed_app(slot)` returns `Some(InstalledApp)` for a valid package, `None` for an empty/invalid package
  and -22 for a slot unavailable on the active stub. A slot is not its sorted menu-row index.
- `begin_scan()`, `scan_step()`, `file(index)` and `cancel_scan()` provide the running app's single file
  snapshot. Start again to invalidate and replace it. Process a step between events, not in a busy loop. Read
  collected files before cancelling. `ScanProgress.complete` ends the walk; `partial` means the result is
  incomplete even if `error` is zero.

Paths and names are returned as bytes, with convenience UTF-8 accessors. No file contents, deletion,
installation, raw flash access or arbitrary filesystem calls are exposed. Metadata can still contain private
filenames; apps must not send it to a phone or server without the user's request.

The scan covers `/NAND:` only. It visits at most 96 files, 16 directories (including the root), and at most 95 path bytes plus a NUL terminator. Long paths and exhausted limits are skipped and set `partial`; a filesystem
error also records its negative status. There is no silent truncation. Capacity and files can change while
stock firmware writes history; this is not a transactionally frozen filesystem snapshot. Logical lengths are
not per-file physical cluster-chain usage.

## Installed-app icons

`Batch::installed_app_icon(object, slot, IconSize::Native)` displays the validated 96px menu icon.
`IconSize::Thumbnail` displays a 64px cached copy. The object must be an ordinary `Class::Obj`; make its
background transparent to preserve alpha. No pointers or pixel buffers cross the API.

Missing or unloadable icons clear the image background. An app can draw a fallback using its metadata;
`InstalledApp.has_icon` describes the package descriptor and does not guarantee the menu cache could allocate
its pixels. Native mode reuses menu pixels; thumbnails are allocated lazily, at most one per menu entry, and
freed after app LVGL teardown on exit or when the menu entry changes. Native menu icons remain available.

## Lifecycle and budgets

Requests use the loader's existing UI mailbox. Filesystem operations and app-stop cleanup are serialized on
`ui_service`, while the calling app waits. A force stop cannot abort a directory operation midway. One scan
step reads at most one directory entry. Capacity and catalog queries are synchronous; call on launch/refresh,
not every frame.

The scan's 11,136-byte file/directory cache is allocated only when a scan starts. Allocation failure returns
-12; cancellation or app stop closes the directory, frees the cache and invalidates indices. Pause retains it
for resume. Normal exit, the existing forced escape and loader-view teardown use the same app-stop path. There
is one cursor per running app, shared by its `Storage` handles; handles are not independent filesystem
sessions. SDK request buffers are serialized and reentrant calls return -16.

## Wire format

Integers are little-endian. Requests are standalone `lv_submit` records inside the calling app block, not
mixed with LVGL commands. The loader range-checks the entire buffer before queuing it.

Storage record: `[0x19, 128, 0, 0]` followed by a 128-byte payload. Payload byte 0 is the operation, bytes 1–2
are the index (`u16`), byte 3 is zero, and bytes 4–127 are response space. The loader clears response space.
The function returns 0 on success or a negative error; response bytes are unspecified on error. Unsigned fields
keep all 32 bits.

Offsets below are relative to the response space (record byte 8). Unused bytes are zero. Index must be zero
unless stated otherwise.

| Operation | Index | Response |
|---|---|---|
| 0: capabilities | 0 | version `u16` @0; active slots `u8` @2; max partitions `u8` @3; max files `u16` @4; max directories `u16` @6; path bytes `u16` @8; supported icon sizes mask `u8` @10 (bit 0:64px, bit 1:96px) |
| 1: filesystem | 0 | eight `u32` @0,4,…,28: total, free, package bytes, data-blob bytes, widget bytes, loader bytes, installed package count, allocation unit |
| 2: partition count | 0 | count `u8` @0 |
| 3: partition | partition index | name `[u8;8]` @0; kind, file ID, device, mirror `u8` @8,9,10,11; offset `u32` @12; reservation `u32` @16 |
| 4: installed app | app slot | valid `u8` @0; icon-descriptor flag `u8` @1; slot `u8` @2; name `[u8;24]` @4; version `u32` @28 |
| 5: begin scan | 0 | none; resets the previous snapshot |
| 6: step scan | 0 | collected count `u16` @0; complete, partial `u8` @2,3; filesystem error `i32` @4 |
| 7: cancel scan | 0 | none; invalidates collected file indices |
| 8: file | collected file index | logical size `u32` @0; NUL-terminated path `[u8;96]` @4 |
| 9: mounted volume (optional) | partition index | NUL-terminated mount `[u8;16]` @0; total `u32` @16; free `u32` @20; allocation unit `u32` @24 |

Filesystem package/data/widget counters cover `.pkg`, `.dat` and `.wgt`; `.psh` and temporary files remain
part of overall used space and are visible to the file scan. They are not hidden free space. App-specific
categorization should be based on the listed paths, not inferred from those three counters alone.

Icon record: `[0x1A, 2, handle_lo, handle_hi, slot, side]`, side 64 or 96. Normal whole-batch validation
checks class, handle and slot range 0–15 before any mutation. A slot absent from an eight-slot stub has no
image.

Malformed/unknown commands and indices return -22; unsupported service/backend -95; request contention -16;
allocation failure -12; invalid/corrupt stock metadata -5; arithmetic overflow -75. Stock filesystem errors
are propagated. Limit exhaustion is reported through `partial`, not fabricated totals.

Future incompatible layouts need a different record or a new service version, not a reinterpretation of v1
fields or existing commands.

## Watch 3 Pro resource volumes

On stock 1.0.1.77, `res_d` holds built-in faces, `font` holds text/emoji fonts, and `res_b` contains the GNSS patch and the 32M UI font. The default SDK font is opened from `/NAND:B/font32M.font` on WP3; other enumerated UI fonts remain under `/NAND:A/`. The app-facing LVGL font command, used by `stock::font` and `Batch::font`, resolves this path by model. The loader's Apps menu has its own font-loading path and already selects `/NAND:B/font32M.font` on WP3. Stock firmware UI loads its fonts separately, and canvas-only drawing does not use the LVGL font command. Other apps can therefore render normally even when an app's 32M font request fails. Font IDs and the LVGL wire format are unchanged; WP2 paths are unchanged.

The verified physical WP3 layout has a 31 MiB `udisk` and a separate 109.5 MiB `res_f` FAT16 volume. Stock recording code uses `/NAND2:/recording/` and its `manage.info` index on `res_f`; this volume is mounted at `/NAND2:`. Storage service v1 still reports `/NAND:` only. It does not expose a second-volume free count or permit an app to treat `res_f` capacity as writable app space. Partition reservations remain separate from measured filesystem statistics. Physical-device dumps and collection validation were contributed by [ypx13](https://github.com/ypx13); private contents are not included in SDK examples or test fixtures.

The earlier WP3 loader returned `-95` for the storage-inspection service. That rejection applies to inspection requests; it does not prevent apps that do not request the service from running.

The WP3 backend uses the model's 268-byte `fs_dirent` buffer; WP2 retains 264 bytes. In stock WP3 `fs_readdir` at `0x10117080`, the name starts at byte 1, the type is byte 0, file size is stored at `+0x104`, and a separate word is stored at `+0x108`. The larger buffer does not move the file-size field. A host regression uses distinct size and extra-word values. The ACPT pointer and FAT operation table come from the selected model; existing CRC, pointer, mount-type and arithmetic checks remain required. The service wire format and SDK calls remain v1. Scan cancellation and app teardown close directory handles and free the scan buffer on both models.


## Mounted volume usage

`Storage::volume(partition_index)` queries an existing FAT volume through the stock filesystem. The index is the same as `Storage::partition`, not a drive number. The loader maps only verified NAND file IDs to their stock mount paths. The app volume (file ID 40) maps to `/NAND:` on both models. WP3 recording storage (file ID 15) maps to `/NAND2:`. Other partitions return `UNSUPPORTED`; invalid table indices return an error.

This adds operation 9 without changing the Api table or storage service version. Existing applications and operations 0–8 keep their wire format. On older loaders the SDK maps an unsupported operation to `UNSUPPORTED`. Probe the method and keep reservation-only information as a fallback. No stub or firmware update is required. The updated loader is required for this optional method.

Operation 9 uses the partition index and returns a NUL-terminated mount path `[u8;16]` at response offset 0, usable bytes `u32` at 16, free bytes `u32` at 20 and allocation-unit bytes `u32` at 24. The loader rejects a filesystem total larger than the selected partition reservation. The SDK validates the path, bounds and allocation alignment. Used bytes are usable minus free. These filesystem values exclude space reserved for filesystem metadata and are not the raw partition capacity.

Queries run on the UI service and do not open directories, format storage, change mount state or inspect recording filenames. Call on launch or refresh, not on every frame. A missing mount or filesystem error is reported to the caller. Keep recording free space separate from writable app space; neither an unmapped partition nor the NAND management reserve is usable app capacity.
