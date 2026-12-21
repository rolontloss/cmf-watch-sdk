//! The stock card list left of the watch face (docs/recon.md "Widget cards"): 8 entries, then `cycle_scrolling_sw`.
//! Type 1 = widget card (`+2` count, then up to four {widget id, param} records), type 2 = view card (`+2` u16 view
//! id), and on the Watch 3 Pro type 3 (`+2` u16 mapped to a view through a stock table: most of its stock cards). The
//! stock stops at the first entry of no known type, so entries stay packed. The loader's Apps menu and the
//! stubs edit it here and store it as the phone's 0x906D set does. The two models lay it out differently (`Fmt`).

/// Where a model keeps what in its card list (ux2sys property `Model::cards_prop`).
pub struct Fmt {
    /// the whole property: 8 entries, then the wrap byte, then (Watch 3 Pro) one byte not traced
    pub bytes: usize,
    entry: usize,
    /// widget k's record starts at `rec_at + rec * k` in its entry; its id and param sit at `id` and `param` in it
    rec_at: usize,
    rec: usize,
    id: usize,
    param: usize,
    /// the param is a u16 (Watch 3 Pro), else a u8
    param_u16: bool,
    /// the stub's widget: wgt_reg id `Model::wgt_free_id`; param 0 = Apps, slot + 1 = that app
    pub app_widget: u8,
    /// the same widget as a card of its own, the full size (Watch 3 Pro: class 4, 374x374); None = the model has none
    pub app_widget_full: Option<u8>,
    /// view ids `page_view + slot`: the app in that slot as a whole page (`Model::page_view_base`)
    pub page_view: u16,
    /// app slots with a page view (`Model::app_slots`)
    pub slots: u8,
    /// entries of type 3 (a u16 mapped to a stock view, table `0x102352D6`) are cards too (Watch 3 Pro)
    mapped: bool,
    /// the pager shows the list's last entry next to the face (Watch 3 Pro, emulator 2026-12-19), else its first
    near_face_last: bool,
}

/// Watch Pro 2 (property 0x2F, 98 B): 8 × 12 B, widget k at `+3 + 2k` {u8 id, u8 param}, wrap at 0x60.
pub const WP2: Fmt = Fmt {
    bytes: 0x62,
    entry: 12,
    rec_at: 3,
    rec: 2,
    id: 0,
    param: 1,
    param_u16: false,
    app_widget: 0x40,
    app_widget_full: None,
    page_view: 0xF8,
    // stub 29's 24: views 0xF8..0x10F (stub 8..28: 16)
    slots: 24,
    mapped: false,
    near_face_last: false,
};

/// Watch 3 Pro 1.0.1.77 (property 0x32, 290 B): 8 × 36 B, widget k's 8-byte record at `+4 + 8k` with the u8 id at
/// `+3` and the u16 param at `+6`, wrap at 0x120 (0x906D handler 0x100C7FE0, layout 0x10094C08). The stub's widget is
/// id 0x18, one past the stock table it relocates (docs/recon.md "Watch 3 Pro (1.0.1.77): widget cards").
pub const WP3: Fmt = Fmt {
    bytes: 0x122,
    entry: 36,
    rec_at: 4,
    rec: 8,
    id: 3,
    param: 6,
    param_u16: true,
    app_widget: 0x18,
    app_widget_full: Some(0x19),
    page_view: 0x151,
    slots: 24,
    mapped: true,
    near_face_last: true,
};

const ENTRIES: usize = 8;
const WIDGETS: u8 = 1;
const VIEW: u8 = 2;
const MAPPED: u8 = 3;
/// app widgets are wide (class 3): two fill a card
const PER_CARD: u8 = 2;
/// the stock lays out at most four widgets per card (it clamps the count)
const MAX_WIDGETS: usize = 4;

/// the stock clock view: with an app as the face (stub 27) the loader runs in it as in a page
pub const FACE_VIEW: u16 = 0x10;

/// the Watch Pro 2's list as a fixed array (its stub's card read hook)
pub type Cards = [u8; WP2.bytes];

/// The format of a model's card list.
pub const fn fmt(m: &crate::model::Model) -> &'static Fmt {
    if m.model_id == crate::model::WP3.model_id { &WP3 } else { &WP2 }
}

#[derive(Debug, PartialEq)]
pub struct Full;

pub fn page_slot(f: &Fmt, view_id: u32) -> Option<u8> {
    let s = view_id.wrapping_sub(u32::from(f.page_view));
    (s < u32::from(f.slots)).then_some(s as u8)
}

/// The app slot a loader in `view_id` runs as a page: a page view's, or the face app's in the clock view
/// (`face_app` = StubRam::face_app, NO_FACE without one).
pub fn page_or_face(view_id: u32, face_app: u8) -> Option<u8> {
    page_slot(&WP2, view_id).or((view_id == FACE_VIEW as u32 && face_app != crate::layout::NO_FACE).then_some(face_app))
}

fn len(f: &Fmt, c: &[u8]) -> usize {
    (0..ENTRIES)
        .take_while(|&i| match c[i * f.entry] {
            WIDGETS | VIEW => true,
            MAPPED => f.mapped,
            _ => false,
        })
        .count()
}

fn entry<'a>(f: &Fmt, c: &'a mut [u8], i: usize) -> &'a mut [u8] {
    &mut c[i * f.entry..(i + 1) * f.entry]
}

/// a zeroed entry at `i` (`i` <= len < 8), the later ones move one down
fn insert<'a>(f: &Fmt, c: &'a mut [u8], i: usize) -> &'a mut [u8] {
    let n = len(f, c);
    c.copy_within(i * f.entry..n * f.entry, (i + 1) * f.entry);
    let e = entry(f, c, i);
    e.fill(0);
    e
}

/// the entry index of the app page, if one is listed
fn page_at(f: &Fmt, c: &[u8]) -> Option<usize> {
    (0..len(f, c)).find(|&i| view(f, c, i).is_some_and(|v| page_slot(f, v.into()).is_some()))
}

fn remove(f: &Fmt, c: &mut [u8], i: usize) {
    let n = len(f, c);
    c.copy_within((i + 1) * f.entry..n * f.entry, i * f.entry);
    entry(f, c, n - 1).fill(0);
}

fn view(f: &Fmt, c: &[u8], i: usize) -> Option<u16> {
    let e = &c[i * f.entry..];
    (e[0] == VIEW).then(|| u16::from_le_bytes([e[2], e[3]]))
}

/// widget k of an entry: (id, param)
fn widget(f: &Fmt, e: &[u8], k: usize) -> (u8, u16) {
    let r = &e[f.rec_at + f.rec * k..];
    let param = if f.param_u16 { u16::from_le_bytes([r[f.param], r[f.param + 1]]) } else { r[f.param].into() };
    (r[f.id], param)
}

fn set_widget(f: &Fmt, e: &mut [u8], k: usize, id: u8, param: u16) {
    let r = &mut e[f.rec_at + f.rec * k..f.rec_at + f.rec * (k + 1)];
    r.fill(0);
    r[f.id] = id;
    if f.param_u16 {
        r[f.param..f.param + 2].copy_from_slice(&param.to_le_bytes());
    } else {
        r[f.param] = param as u8;
    }
}

/// drops widget k of an entry (the later ones move up, the freed record is zero)
fn drop_widget(f: &Fmt, e: &mut [u8], k: usize) {
    let n = usize::from(e[2]).min(MAX_WIDGETS);
    e.copy_within(f.rec_at + f.rec * (k + 1)..f.rec_at + f.rec * n, f.rec_at + f.rec * k);
    e[f.rec_at + f.rec * (n - 1)..f.rec_at + f.rec * n].fill(0);
    e[2] = (n - 1) as u8;
}

fn app_widget_at(f: &Fmt, c: &[u8], i: usize, slot: u8) -> Option<usize> {
    let e = &c[i * f.entry..(i + 1) * f.entry];
    if e[0] != WIDGETS {
        return None;
    }
    (0..usize::from(e[2]).min(MAX_WIDGETS)).find(|&k| {
        let (id, param) = widget(f, e, k);
        (id == f.app_widget || Some(id) == f.app_widget_full) && param == u16::from(slot) + 1
    })
}

pub fn has_widget(f: &Fmt, c: &[u8], slot: u8) -> bool {
    (0..len(f, c)).any(|i| app_widget_at(f, c, i, slot).is_some())
}

pub fn has_page(f: &Fmt, c: &[u8], slot: u8) -> bool {
    (0..len(f, c)).any(|i| view(f, c, i) == Some(f.page_view + u16::from(slot)))
}

/// Adds the app's widget (to the last card that holds only app widgets and has room, else a new card at the end; on
/// the Watch 3 Pro, where the end is next to the face, before the app page there, so the page stays next to the
/// face), or removes it (and its card once empty). `full`: the app asks for a card of its own, the full size; on a
/// model without one it gets the wide widget. Ok(true) = now shown.
pub fn toggle_widget(f: &Fmt, c: &mut [u8], slot: u8, full: bool) -> Result<bool, Full> {
    for i in 0..len(f, c) {
        if let Some(k) = app_widget_at(f, c, i, slot) {
            let e = entry(f, c, i);
            drop_widget(f, e, k);
            if e[2] == 0 {
                remove(f, c, i);
            }
            return Ok(false);
        }
    }
    let n = len(f, c);
    let id = if full { f.app_widget_full.unwrap_or(f.app_widget) } else { f.app_widget };
    let last = (0..n).rev().filter(|_| id == f.app_widget).find(|&i| {
        let e = &c[i * f.entry..(i + 1) * f.entry];
        e[0] == WIDGETS && e[2] < PER_CARD && (0..usize::from(e[2])).all(|k| widget(f, e, k).0 == f.app_widget)
    });
    let i = match last {
        Some(i) => i,
        None if n < ENTRIES => {
            let at = match page_at(f, c) {
                Some(p) if f.near_face_last && p == n - 1 => p,
                _ => n,
            };
            insert(f, c, at)[0] = WIDGETS;
            at
        }
        None => return Err(Full),
    };
    let e = entry(f, c, i);
    let k = usize::from(e[2]);
    set_widget(f, e, k, id, u16::from(slot) + 1);
    e[2] += 1;
    Ok(true)
}

/// Makes the app the page next to the face (the first card, on the Watch 3 Pro the last; another app's page goes,
/// one loader runs one app), or removes it. Ok(true) = now shown.
pub fn toggle_page(f: &Fmt, c: &mut [u8], slot: u8) -> Result<bool, Full> {
    let was = has_page(f, c, slot);
    while let Some(i) = page_at(f, c) {
        remove(f, c, i);
    }
    if was {
        return Ok(false);
    }
    let n = len(f, c);
    if n == ENTRIES {
        return Err(Full);
    }
    let e = insert(f, c, if f.near_face_last { n } else { 0 });
    let v = (f.page_view + u16::from(slot)).to_le_bytes();
    e[..4].copy_from_slice(&[VIEW, 0, v[0], v[1]]);
    Ok(true)
}

/// Drops the app's widget and page (the app is deleted). True if anything changed.
pub fn forget(f: &Fmt, c: &mut [u8], slot: u8) -> bool {
    let mut changed = false;
    while has_widget(f, c, slot) {
        let _ = toggle_widget(f, c, slot, false);
        changed = true;
    }
    if has_page(f, c, slot) {
        let _ = toggle_page(f, c, slot);
        changed = true;
    }
    changed
}

/// Drops the widgets and view cards the firmware no longer has (Cinder's deleted stock apps: their wgt_reg slots
/// are empty, their views are out of the view table), and the cards left empty. The rest keeps its order.
pub fn prune(f: &Fmt, c: &mut [u8], widget_ok: impl Fn(u8) -> bool, view_ok: impl Fn(u16) -> bool) {
    for i in (0..len(f, c)).rev() {
        let keep = match view(f, c, i) {
            Some(v) => view_ok(v),
            None => {
                let e = entry(f, c, i);
                let mut k = 0;
                while k < usize::from(e[2]).min(MAX_WIDGETS) {
                    if widget_ok(widget(f, e, k).0) {
                        k += 1;
                    } else {
                        drop_widget(f, e, k);
                    }
                }
                e[2] = k as u8;
                k > 0
            }
        };
        if !keep {
            remove(f, c, i);
        }
    }
}

/// the larger model's list (Watch 3 Pro): room for either in `edit`
pub const MAX_BYTES: usize = WP3.bytes;

/// Edits the stored list in place as the phone's 0x906D set does: a copy of `Model::cards_store`, `f` on it, and when
/// it says the list changed the copy goes back and `cards_save(cards_save_arg, 0)` stores it and lays the pager out
/// from the next face layout (docs/recon.md "App pages and the Apps menu"). Runs on the thread of the caller (the
/// stub's BLE thread, the loader's UI thread), as the stock set runs on the BLE thread.
#[cfg(target_os = "none")]
pub fn edit(m: &crate::model::Model, f: impl FnOnce(&Fmt, &mut [u8]) -> bool) {
    let fm = fmt(m);
    let store = m.cards_store as *mut u8;
    let mut c = [0u8; MAX_BYTES];
    for (i, b) in c[..fm.bytes].iter_mut().enumerate() {
        *b = unsafe { store.add(i).read_volatile() };
    }
    if !f(fm, &mut c[..fm.bytes]) {
        return;
    }
    for (i, &b) in c[..fm.bytes].iter().enumerate() {
        unsafe { store.add(i).write_volatile(b) };
    }
    let save: extern "C" fn(u32, u32) -> u32 = unsafe { core::mem::transmute(m.cards_save as usize) };
    save(m.cards_save_arg, 0);
}

/// A copy of the stored list (`edit` stores changes)
#[cfg(target_os = "none")]
pub fn stored(m: &crate::model::Model) -> [u8; MAX_BYTES] {
    let mut c = [0u8; MAX_BYTES];
    for (i, b) in c[..fmt(m).bytes].iter_mut().enumerate() {
        *b = unsafe { (m.cards_store as *const u8).add(i).read_volatile() };
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTRY: usize = WP2.entry;

    fn cards(entries: &[&[u8]]) -> Cards {
        let mut c = [0u8; WP2.bytes];
        for (i, e) in entries.iter().enumerate() {
            c[i * ENTRY..i * ENTRY + e.len()].copy_from_slice(e);
        }
        c[0x60] = 1;
        c
    }

    #[test]
    fn a_full_widget_is_a_card_of_its_own() {
        let f = &WP3;
        let mut c = vec![0u8; f.bytes];
        assert_eq!(toggle_widget(f, &mut c, 2, false), Ok(true));
        assert_eq!(toggle_widget(f, &mut c, 0, true), Ok(true));
        assert_eq!(toggle_widget(f, &mut c, 5, false), Ok(true));
        // the wide ones share the first card, the full one has the second
        assert_eq!((c[0], c[2], c[f.entry], c[f.entry + 2], c[f.entry + f.rec_at + f.id]), (WIDGETS, 2, WIDGETS, 1, 0x19));
        assert!(has_widget(f, &c, 0) && has_widget(f, &c, 2) && has_widget(f, &c, 5));
        assert_eq!(toggle_widget(f, &mut c, 0, true), Ok(false));
        assert!(!has_widget(f, &c, 0) && len(f, &c) == 1);
        assert_eq!(toggle_widget(f, &mut c, 0, true), Ok(true));
        assert!(forget(f, &mut c, 0) && !has_widget(f, &c, 0));
        // the Watch Pro 2 has no full size: the wide widget
        let f = &WP2;
        let mut c = vec![0u8; f.bytes];
        assert_eq!(toggle_widget(f, &mut c, 1, true), Ok(true));
        assert_eq!(c[f.rec_at + f.id], f.app_widget);
    }

    #[test]
    fn widgets_fill_cards_two_at_a_time() {
        let f = &WP2;
        let mut c = cards(&[&[VIEW, 0, 0xB2, 0], &[WIDGETS, 0, 1, 0x19, 0]]);
        assert_eq!(toggle_widget(f, &mut c, 2, false), Ok(true));
        assert_eq!(&c[24..29], &[WIDGETS, 0, 1, 0x40, 3], "a stock widget card is not shared");
        assert_eq!(toggle_widget(f, &mut c, 0, false), Ok(true));
        assert_eq!(&c[24..31], &[WIDGETS, 0, 2, 0x40, 3, 0x40, 1]);
        assert_eq!(toggle_widget(f, &mut c, 5, false), Ok(true));
        assert_eq!(&c[36..41], &[WIDGETS, 0, 1, 0x40, 6]);
        assert!(has_widget(f, &c, 0) && has_widget(f, &c, 5) && !has_widget(f, &c, 1));
        assert_eq!(toggle_widget(f, &mut c, 2, false), Ok(false));
        assert_eq!(&c[24..31], &[WIDGETS, 0, 1, 0x40, 1, 0, 0]);
        assert_eq!(toggle_widget(f, &mut c, 0, false), Ok(false));
        assert_eq!(&c[24..29], &[WIDGETS, 0, 1, 0x40, 6], "empty card removed, the rest packed");
        assert!(c[36..0x60].iter().all(|&b| b == 0));
        assert_eq!(c[0x60], 1, "wrap byte kept");
    }

    #[test]
    fn one_page_app_first() {
        let f = &WP2;
        let mut c = cards(&[&[WIDGETS, 0, 1, 0x40, 0]]);
        assert_eq!(toggle_page(f, &mut c, 3), Ok(true));
        assert_eq!(&c[..4], &[VIEW, 0, 0xFB, 0]);
        assert_eq!(&c[12..17], &[WIDGETS, 0, 1, 0x40, 0]);
        assert_eq!(toggle_page(f, &mut c, 1), Ok(true));
        assert_eq!(&c[..4], &[VIEW, 0, 0xF9, 0], "the other app's page goes");
        assert_eq!(len(f, &c), 2);
        assert!(has_page(f, &c, 1) && !has_page(f, &c, 3));
        assert_eq!(toggle_page(f, &mut c, 1), Ok(false));
        assert_eq!(&c[..5], &[WIDGETS, 0, 1, 0x40, 0]);
        assert_eq!(len(f, &c), 1);
    }

    #[test]
    fn full_list_and_forget() {
        let f = &WP2;
        let mut c = cards(&[&[VIEW, 0, 1, 0][..]; 8]);
        assert_eq!(toggle_page(f, &mut c, 0), Err(Full));
        assert_eq!(toggle_widget(f, &mut c, 0, false), Err(Full));
        let mut c = cards(&[&[VIEW, 0, 0xF8, 0], &[WIDGETS, 0, 2, 0x40, 1, 0x40, 2]]);
        assert!(forget(f, &mut c, 0));
        assert_eq!(&c[..5], &[WIDGETS, 0, 1, 0x40, 2]);
        assert_eq!(len(f, &c), 1);
        assert!(!forget(f, &mut c, 0), "nothing left of slot 0");
    }

    #[test]
    fn prune_drops_what_is_gone() {
        let f = &WP2;
        // the emulator's default list: activity + weather, heart + sleep + SpO2, music + steps + dial, call widgets
        let mut c = cards(&[
            &[WIDGETS, 0, 2, 93, 0, 97, 0],
            &[WIDGETS, 0, 3, 25, 0, 46, 0, 35, 0],
            &[VIEW, 0, 0x5A, 0],
            &[WIDGETS, 0, 3, 92, 0, 4, 0, 90, 2],
            &[VIEW, 0, 0x90, 0],
            &[WIDGETS, 0, 2, 0x40, 1, 72, 0],
        ]);
        prune(f, &mut c, |id| matches!(id, 25 | 92 | 0x40), |v| v == 0x90);
        assert_eq!(len(f, &c), 4);
        assert_eq!(&c[..ENTRY], &[WIDGETS, 0, 1, 25, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(&c[ENTRY..2 * ENTRY], &[WIDGETS, 0, 1, 92, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(&c[2 * ENTRY..2 * ENTRY + 4], &[VIEW, 0, 0x90, 0]);
        assert_eq!(&c[3 * ENTRY..3 * ENTRY + 5], &[WIDGETS, 0, 1, 0x40, 1]);
        assert!(c[4 * ENTRY..0x60].iter().all(|&b| b == 0));
        assert_eq!(c[0x60], 1, "wrap byte kept");
        let all = c;
        prune(f, &mut c, |_| true, |_| true);
        assert_eq!(c, all, "nothing gone, nothing changes");
    }

    #[test]
    fn page_views() {
        assert_eq!(page_slot(&WP2, 0xF8), Some(0));
        assert_eq!(page_slot(&WP2, 0xFF), Some(7));
        assert_eq!(page_slot(&WP2, 0xF0), None);
        assert_eq!(page_slot(&WP2, 0x107), Some(15));
        assert_eq!(page_slot(&WP2, 0x10F), Some(23));
        assert_eq!(page_slot(&WP2, 0x110), None);
        assert_eq!(page_slot(&WP3, 0x147), None, "the menu view is no page");
        assert_eq!(page_slot(&WP3, 0x151), Some(0));
        assert_eq!(page_slot(&WP3, 0x168), Some(23));
        assert_eq!(page_slot(&WP3, 0x169), None);
    }

    #[test]
    fn face_view_runs_the_face_app() {
        use crate::layout::NO_FACE;
        assert_eq!(page_or_face(0x10, 3), Some(3));
        assert_eq!(page_or_face(0x10, NO_FACE), None);
        assert_eq!(page_or_face(0xF9, 3), Some(1));
        assert_eq!(page_or_face(0xF0, 3), None);
    }

    // a Watch 3 Pro list as the 0x906D set stores it: card k at 36 k, widget j's id at +7 + 8 j, param at +10 + 8 j
    fn wp3(entries: &[(u8, &[(u8, u16)])]) -> [u8; WP3.bytes] {
        let mut c = [0u8; WP3.bytes];
        for (i, (kind, ws)) in entries.iter().enumerate() {
            let e = &mut c[36 * i..36 * (i + 1)];
            e[0] = *kind;
            if *kind == VIEW || *kind == MAPPED {
                e[2..4].copy_from_slice(&ws[0].1.to_le_bytes());
                continue;
            }
            e[2] = ws.len() as u8;
            for (j, &(id, param)) in ws.iter().enumerate() {
                e[7 + 8 * j] = id;
                e[10 + 8 * j..12 + 8 * j].copy_from_slice(&param.to_le_bytes());
            }
        }
        c[0x120] = 1;
        c
    }

    #[test]
    fn wp3_layout() {
        let f = &WP3;
        let mut c = wp3(&[(WIDGETS, &[(1, 0), (2, 0), (3, 0), (4, 0)]), (VIEW, &[(0, 0x10A)])]);
        assert_eq!(toggle_widget(f, &mut c, 14, false), Ok(true));
        assert_eq!(c, wp3(&[(WIDGETS, &[(1, 0), (2, 0), (3, 0), (4, 0)]), (VIEW, &[(0, 0x10A)]), (WIDGETS, &[(0x18, 15)])]));
        assert_eq!(toggle_widget(f, &mut c, 23, false), Ok(true));
        assert_eq!(c[72 + 7 + 8], 0x18);
        assert_eq!(&c[72 + 10 + 8..72 + 12 + 8], &[24, 0]);
        assert!(has_widget(f, &c, 14) && has_widget(f, &c, 23) && !has_widget(f, &c, 0));
        assert_eq!(toggle_page(f, &mut c, 14), Ok(true));
        assert_eq!(&c[3 * 36..3 * 36 + 4], &[VIEW, 0, 0x5F, 0x01], "page 0x151 + 14 last: next to the face");
        assert!(has_page(f, &c, 14));
        assert!(forget(f, &mut c, 14));
        assert_eq!(c, wp3(&[(WIDGETS, &[(1, 0), (2, 0), (3, 0), (4, 0)]), (VIEW, &[(0, 0x10A)]), (WIDGETS, &[(0x18, 24)])]));
        assert_eq!(toggle_widget(f, &mut c, 23, false), Ok(false));
        assert_eq!(c, wp3(&[(WIDGETS, &[(1, 0), (2, 0), (3, 0), (4, 0)]), (VIEW, &[(0, 0x10A)])]));
        assert_eq!(c[0x120], 1, "wrap byte kept");
    }

    // the stock 1.0.1.77 list as the emulator boots it: five type 3 cards, then a card of four stock widgets
    #[test]
    fn wp3_stock_list_keeps_its_mapped_cards() {
        let f = &WP3;
        let mapped: [(u8, &[(u8, u16)]); 6] = [(MAPPED, &[(0, 0x21)]), (MAPPED, &[(0, 0x19)]), (MAPPED, &[(0, 0x1A)]),
            (MAPPED, &[(0, 0x1B)]), (MAPPED, &[(0, 0x1C)]), (WIDGETS, &[(0x0C, 0), (0x0B, 0), (0x0D, 0), (0x0E, 0)])];
        let stock = wp3(&mapped);
        let mut c = stock;
        assert_eq!(len(f, &c), 6);
        assert_eq!(toggle_widget(f, &mut c, 0, false), Ok(true));
        assert_eq!(&c[..6 * 36], &stock[..6 * 36], "the stock cards stay");
        assert_eq!(&c[6 * 36..6 * 36 + 12], &[WIDGETS, 0, 1, 0, 0, 0, 0, 0x18, 0, 0, 1, 0]);
        assert_eq!(toggle_page(f, &mut c, 0), Ok(true));
        assert_eq!(&c[..6 * 36], &stock[..6 * 36], "the stock cards stay where they were");
        assert_eq!(&c[7 * 36..7 * 36 + 4], &[VIEW, 0, 0x51, 0x01], "the page is last: next to the face on this model");
        assert!(forget(f, &mut c, 0));
        assert_eq!(c, stock);
        // a new widget card goes before the page, so the page stays next to the face
        assert_eq!(toggle_page(f, &mut c, 0), Ok(true));
        assert_eq!(toggle_widget(f, &mut c, 2, false), Ok(true));
        assert_eq!(&c[6 * 36..6 * 36 + 12], &[WIDGETS, 0, 1, 0, 0, 0, 0, 0x18, 0, 0, 3, 0]);
        assert_eq!(&c[7 * 36..7 * 36 + 4], &[VIEW, 0, 0x51, 0x01]);
        assert_eq!(toggle_widget(f, &mut c, 2, false), Ok(false));
        assert_eq!(&c[6 * 36..6 * 36 + 4], &[VIEW, 0, 0x51, 0x01], "the emptied card goes, the page moves up");
        assert_eq!(toggle_page(f, &mut c, 0), Ok(false));
        assert_eq!(c, stock);
        // the Watch Pro 2 has no type 3: the list ends there
        let mut w = [0u8; WP2.bytes];
        w[0] = MAPPED;
        assert_eq!(len(&WP2, &w), 0);
    }

    #[test]
    fn wp3_prune_and_full() {
        let f = &WP3;
        let mut c = wp3(&[(WIDGETS, &[(1, 0), (0x18, 3), (9, 0)])]);
        prune(f, &mut c, |id| id != 0x18, |_| true);
        assert_eq!(c, wp3(&[(WIDGETS, &[(1, 0), (9, 0)])]));
        let mut c = wp3(&[(VIEW, &[(0u8, 0x105u16)][..]); 8]);
        assert_eq!(toggle_widget(f, &mut c, 0, false), Err(Full));
        assert_eq!(toggle_page(f, &mut c, 0), Err(Full));
    }
}
