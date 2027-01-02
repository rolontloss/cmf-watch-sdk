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
    page_view: 0x151,
    // stub 71: layout::SLOTS_MAX, views 0x151 + slot (stub 26..70: 24, 0x151..0x168)
    slots: crate::layout::SLOTS_MAX,
    mapped: true,
    near_face_last: true,
};

const ENTRIES: usize = 8;
const WIDGETS: u8 = 1;
const VIEW: u8 = 2;
const MAPPED: u8 = 3;
/// the views of a type 3 card's values 0x18..0x21 (the stock's table 0x102352D6)
const MAPPED_VIEWS: [u16; 10] = [0x108, 0x109, 0x10A, 0x105, 0x104, 0x10B, 0x10C, 0x106, 0x107, 0x112];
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

pub const PRELOAD: u32 = 2;
pub const FOCUS: u32 = 7;

/// What the stub does with a message of one of its views: there is one loader, the views share it.
#[derive(Debug, PartialEq)]
pub enum Turn {
    /// to the loader (a PRELOAD loads it first)
    Pass,
    /// load the loader for this view, then pass the message on
    Load,
    /// a page behind the face app: laid out empty, the loader comes with the focus
    Park,
    /// another view has the loader
    Ignore,
}

/// `owner`: the view the loader runs in, None = not loaded. The stock preloads a page right after the face got the
/// focus, so of the face app and the pages the one in focus has the loader. The menu (0xF0) keeps it: a view under it
/// can get a FOCUS while the menu opens.
pub fn turn(msg: u32, view_id: u32, owner: Option<u32>, face_app: u8) -> Turn {
    let beside = |v: u32| page_or_face(v, face_app).is_some();
    let other = owner != Some(view_id);
    match msg {
        PRELOAD if owner == Some(FACE_VIEW as u32) && page_slot(&WP2, view_id).is_some() => Turn::Park,
        PRELOAD => Turn::Pass,
        FOCUS if other && beside(view_id) && owner.is_none_or(beside) => Turn::Load,
        _ if other && owner.is_some() => Turn::Ignore,
        _ => Turn::Pass,
    }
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

fn is_page(f: &Fmt, c: &[u8], i: usize) -> bool {
    view(f, c, i).is_some_and(|v| page_slot(f, v.into()).is_some())
}

/// the entry index of the app's page, if it is listed
fn page_of(f: &Fmt, c: &[u8], slot: u8) -> Option<usize> {
    (0..len(f, c)).find(|&i| view(f, c, i) == Some(f.page_view + u16::from(slot)))
}

/// Where the app pages next to the face start: on a model that shows the last entry next to the face, the first of the
/// pages that end the list (`n` without any); else the entry after the pages that begin it (0 without any).
fn page_edge(f: &Fmt, c: &[u8]) -> usize {
    let n = len(f, c);
    if f.near_face_last {
        (0..n).rev().take_while(|&i| is_page(f, c, i)).last().unwrap_or(n)
    } else {
        (0..n).take_while(|&i| is_page(f, c, i)).count()
    }
}

/// The app pages in the order a swipe from the face shows them, as slots: (count, slots).
pub fn pages(f: &Fmt, c: &[u8]) -> (usize, [u8; ENTRIES]) {
    let mut out = [0u8; ENTRIES];
    let mut n = 0;
    let order: [usize; ENTRIES] = core::array::from_fn(|k| if f.near_face_last { ENTRIES - 1 - k } else { k });
    for i in order.into_iter().filter(|&i| i < len(f, c)) {
        if let Some(s) = view(f, c, i).and_then(|v| page_slot(f, v.into())) {
            out[n] = s;
            n += 1;
        }
    }
    (n, out)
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
    (0..usize::from(e[2]).min(MAX_WIDGETS)).find(|&k| widget(f, e, k) == (f.app_widget, u16::from(slot) + 1))
}

pub fn has_widget(f: &Fmt, c: &[u8], slot: u8) -> bool {
    (0..len(f, c)).any(|i| app_widget_at(f, c, i, slot).is_some())
}

pub fn has_page(f: &Fmt, c: &[u8], slot: u8) -> bool {
    (0..len(f, c)).any(|i| view(f, c, i) == Some(f.page_view + u16::from(slot)))
}

/// Adds the app's widget (to the last card that holds only app widgets and has room, else a new card at the end; on
/// the Watch 3 Pro, where the end is next to the face, before the app pages there, so the pages stay next to the
/// face), or removes it (and its card once empty). Ok(true) = now shown.
pub fn toggle_widget(f: &Fmt, c: &mut [u8], slot: u8) -> Result<bool, Full> {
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
    let last = (0..n).rev().find(|&i| {
        let e = &c[i * f.entry..(i + 1) * f.entry];
        e[0] == WIDGETS && e[2] < PER_CARD && (0..usize::from(e[2])).all(|k| widget(f, e, k).0 == f.app_widget)
    });
    let i = match last {
        Some(i) => i,
        None if n < ENTRIES => {
            let at = if f.near_face_last { page_edge(f, c) } else { n };
            insert(f, c, at)[0] = WIDGETS;
            at
        }
        None => return Err(Full),
    };
    let e = entry(f, c, i);
    let k = usize::from(e[2]);
    set_widget(f, e, k, f.app_widget, u16::from(slot) + 1);
    e[2] += 1;
    Ok(true)
}

/// Adds the app's page or removes it. Ok(true) = now shown. With no page yet it goes next to the face (the first card,
/// on the Watch 3 Pro the last). `several`: the stub runs several pages, one app at a time (Watch 3 Pro from stub 69,
/// `layout::STUB_WP3_PAGES`); a new one goes after the pages already there, farthest from the face, and the others stay
/// in their order (the phone reorders them). Else it replaces the page there (one loader view, one app).
pub fn toggle_page(f: &Fmt, c: &mut [u8], slot: u8, several: bool) -> Result<bool, Full> {
    if let Some(i) = page_of(f, c, slot) {
        remove(f, c, i);
        return Ok(false);
    }
    if !several {
        while let Some(i) = (0..len(f, c)).find(|&i| is_page(f, c, i)) {
            remove(f, c, i);
        }
    }
    if len(f, c) == ENTRIES {
        return Err(Full);
    }
    let e = insert(f, c, page_edge(f, c));
    let v = (f.page_view + u16::from(slot)).to_le_bytes();
    e[..4].copy_from_slice(&[VIEW, 0, v[0], v[1]]);
    Ok(true)
}

/// Takes the app's page out of the list (stub 70 keeps pages apart, `pagelist`). True if it was there.
pub fn forget_page(f: &Fmt, c: &mut [u8], slot: u8) -> bool {
    let Some(i) = page_of(f, c, slot) else { return false };
    remove(f, c, i);
    true
}

/// Drops the app's widget and page (the app is deleted). True if anything changed.
pub fn forget(f: &Fmt, c: &mut [u8], slot: u8) -> bool {
    let mut changed = false;
    while has_widget(f, c, slot) {
        let _ = toggle_widget(f, c, slot);
        changed = true;
    }
    if let Some(i) = page_of(f, c, slot) {
        remove(f, c, i);
        changed = true;
    }
    changed
}

/// Drops the widgets and view cards the firmware no longer has (Cinder's deleted stock apps: their wgt_reg slots
/// are empty, their views are out of the view table), and the cards left empty. The rest keeps its order.
pub fn prune(f: &Fmt, c: &mut [u8], widget_ok: impl Fn(u8) -> bool, view_ok: impl Fn(u16) -> bool) {
    for i in (0..len(f, c)).rev() {
        let e = entry(f, c, i);
        let value = u16::from_le_bytes([e[2], e[3]]);
        let keep = match e[0] {
            VIEW => view_ok(value),
            MAPPED => value.checked_sub(0x18).and_then(|k| MAPPED_VIEWS.get(usize::from(k))).is_some_and(|&v| view_ok(v)),
            _ => {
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

    const SEVERAL: bool = true;

    fn cards(entries: &[&[u8]]) -> Cards {
        let mut c = [0u8; WP2.bytes];
        for (i, e) in entries.iter().enumerate() {
            c[i * ENTRY..i * ENTRY + e.len()].copy_from_slice(e);
        }
        c[0x60] = 1;
        c
    }

    #[test]
    fn widgets_fill_cards_two_at_a_time() {
        let f = &WP2;
        let mut c = cards(&[&[VIEW, 0, 0xB2, 0], &[WIDGETS, 0, 1, 0x19, 0]]);
        assert_eq!(toggle_widget(f, &mut c, 2), Ok(true));
        assert_eq!(&c[24..29], &[WIDGETS, 0, 1, 0x40, 3], "a stock widget card is not shared");
        assert_eq!(toggle_widget(f, &mut c, 0), Ok(true));
        assert_eq!(&c[24..31], &[WIDGETS, 0, 2, 0x40, 3, 0x40, 1]);
        assert_eq!(toggle_widget(f, &mut c, 5), Ok(true));
        assert_eq!(&c[36..41], &[WIDGETS, 0, 1, 0x40, 6]);
        assert!(has_widget(f, &c, 0) && has_widget(f, &c, 5) && !has_widget(f, &c, 1));
        assert_eq!(toggle_widget(f, &mut c, 2), Ok(false));
        assert_eq!(&c[24..31], &[WIDGETS, 0, 1, 0x40, 1, 0, 0]);
        assert_eq!(toggle_widget(f, &mut c, 0), Ok(false));
        assert_eq!(&c[24..29], &[WIDGETS, 0, 1, 0x40, 6], "empty card removed, the rest packed");
        assert!(c[36..0x60].iter().all(|&b| b == 0));
        assert_eq!(c[0x60], 1, "wrap byte kept");
    }

    #[test]
    fn one_page_app_first() {
        let f = &WP2;
        let mut c = cards(&[&[WIDGETS, 0, 1, 0x40, 0]]);
        assert_eq!(toggle_page(f, &mut c, 3, false), Ok(true));
        assert_eq!(&c[..4], &[VIEW, 0, 0xFB, 0]);
        assert_eq!(&c[12..17], &[WIDGETS, 0, 1, 0x40, 0]);
        assert_eq!(toggle_page(f, &mut c, 1, false), Ok(true));
        assert_eq!(&c[..4], &[VIEW, 0, 0xF9, 0], "the other app's page goes");
        assert_eq!(len(f, &c), 2);
        assert!(has_page(f, &c, 1) && !has_page(f, &c, 3));
        assert_eq!(toggle_page(f, &mut c, 1, false), Ok(false));
        assert_eq!(&c[..5], &[WIDGETS, 0, 1, 0x40, 0]);
        assert_eq!(len(f, &c), 1);
    }

    #[test]
    fn full_list_and_forget() {
        let f = &WP2;
        let mut c = cards(&[&[VIEW, 0, 1, 0][..]; 8]);
        assert_eq!(toggle_page(f, &mut c, 0, SEVERAL), Err(Full));
        assert_eq!(toggle_widget(f, &mut c, 0), Err(Full));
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
        assert_eq!(page_slot(&WP3, 0x169), Some(24), "stub 71");
        let last = 0x151 + u32::from(crate::layout::SLOTS_MAX) - 1;
        assert_eq!(page_slot(&WP3, last), Some(crate::layout::SLOTS_MAX - 1));
        assert_eq!(page_slot(&WP3, last + 1), None);
    }

    #[test]
    fn face_view_runs_the_face_app() {
        use crate::layout::NO_FACE;
        assert_eq!(page_or_face(0x10, 3), Some(3));
        assert_eq!(page_or_face(0x10, NO_FACE), None);
        assert_eq!(page_or_face(0xF9, 3), Some(1));
        assert_eq!(page_or_face(0xF0, 3), None);
    }

    #[test]
    fn the_view_in_focus_has_the_loader() {
        use crate::layout::NO_FACE;
        const FACE: u32 = 0x10;
        const PAGE: u32 = 0xF9;
        const MENU: u32 = 0xF0;
        const DEFOCUS: u32 = 8;
        // the face app, then the page behind it
        assert_eq!(turn(PRELOAD, FACE, None, 0), Turn::Pass);
        assert_eq!(turn(FOCUS, FACE, Some(FACE), 0), Turn::Pass);
        assert_eq!(turn(PRELOAD, PAGE, Some(FACE), 0), Turn::Park);
        // a swipe to the page and back; the view that lost the loader is not heard
        assert_eq!(turn(FOCUS, PAGE, Some(FACE), 0), Turn::Load);
        assert_eq!(turn(DEFOCUS, FACE, Some(PAGE), 0), Turn::Ignore);
        assert_eq!(turn(FOCUS, FACE, Some(PAGE), 0), Turn::Load);
        // the page did not load (its app is bad): the face still comes back
        assert_eq!(turn(FOCUS, FACE, None, 0), Turn::Load);
        // the stock face: the page loads at once; two pages take turns
        assert_eq!(turn(PRELOAD, PAGE, None, NO_FACE), Turn::Pass);
        assert_eq!(turn(FOCUS, PAGE, Some(0xFA), NO_FACE), Turn::Load);
        // the menu takes the loader and keeps it
        assert_eq!(turn(PRELOAD, MENU, Some(FACE), 0), Turn::Pass);
        assert_eq!(turn(FOCUS, FACE, Some(MENU), 0), Turn::Ignore);
        assert_eq!(turn(FOCUS, MENU, None, 0), Turn::Pass);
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
        assert_eq!(toggle_widget(f, &mut c, 14), Ok(true));
        assert_eq!(c, wp3(&[(WIDGETS, &[(1, 0), (2, 0), (3, 0), (4, 0)]), (VIEW, &[(0, 0x10A)]), (WIDGETS, &[(0x18, 15)])]));
        assert_eq!(toggle_widget(f, &mut c, 23), Ok(true));
        assert_eq!(c[72 + 7 + 8], 0x18);
        assert_eq!(&c[72 + 10 + 8..72 + 12 + 8], &[24, 0]);
        assert!(has_widget(f, &c, 14) && has_widget(f, &c, 23) && !has_widget(f, &c, 0));
        assert_eq!(toggle_page(f, &mut c, 14, SEVERAL), Ok(true));
        assert_eq!(&c[3 * 36..3 * 36 + 4], &[VIEW, 0, 0x5F, 0x01], "page 0x151 + 14 last: next to the face");
        assert!(has_page(f, &c, 14));
        assert!(forget(f, &mut c, 14));
        assert_eq!(c, wp3(&[(WIDGETS, &[(1, 0), (2, 0), (3, 0), (4, 0)]), (VIEW, &[(0, 0x10A)]), (WIDGETS, &[(0x18, 24)])]));
        assert_eq!(toggle_widget(f, &mut c, 23), Ok(false));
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
        assert_eq!(toggle_widget(f, &mut c, 0), Ok(true));
        assert_eq!(&c[..6 * 36], &stock[..6 * 36], "the stock cards stay");
        assert_eq!(&c[6 * 36..6 * 36 + 12], &[WIDGETS, 0, 1, 0, 0, 0, 0, 0x18, 0, 0, 1, 0]);
        assert_eq!(toggle_page(f, &mut c, 0, SEVERAL), Ok(true));
        assert_eq!(&c[..6 * 36], &stock[..6 * 36], "the stock cards stay where they were");
        assert_eq!(&c[7 * 36..7 * 36 + 4], &[VIEW, 0, 0x51, 0x01], "the page is last: next to the face on this model");
        assert!(forget(f, &mut c, 0));
        assert_eq!(c, stock);
        // a new widget card goes before the page, so the page stays next to the face
        assert_eq!(toggle_page(f, &mut c, 0, SEVERAL), Ok(true));
        assert_eq!(toggle_widget(f, &mut c, 2), Ok(true));
        assert_eq!(&c[6 * 36..6 * 36 + 12], &[WIDGETS, 0, 1, 0, 0, 0, 0, 0x18, 0, 0, 3, 0]);
        assert_eq!(&c[7 * 36..7 * 36 + 4], &[VIEW, 0, 0x51, 0x01]);
        assert_eq!(toggle_widget(f, &mut c, 2), Ok(false));
        assert_eq!(&c[6 * 36..6 * 36 + 4], &[VIEW, 0, 0x51, 0x01], "the emptied card goes, the page moves up");
        assert_eq!(toggle_page(f, &mut c, 0, SEVERAL), Ok(false));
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
        assert_eq!(toggle_widget(f, &mut c, 0), Err(Full));
        assert_eq!(toggle_page(f, &mut c, 0, SEVERAL), Err(Full));
    }

    // stub 69: several pages on the Watch 3 Pro, the first one added next to the face, the next ones farther out
    #[test]
    fn wp3_several_pages() {
        let f = &WP3;
        let stock: [(u8, &[(u8, u16)]); 2] = [(MAPPED, &[(0, 0x21)]), (WIDGETS, &[(0x0C, 0)])];
        let mut c = wp3(&stock);
        assert_eq!(pages(f, &c).0, 0);
        assert_eq!(toggle_page(f, &mut c, 4, SEVERAL), Ok(true));
        assert_eq!(toggle_page(f, &mut c, 1, SEVERAL), Ok(true));
        assert_eq!(toggle_page(f, &mut c, 7, SEVERAL), Ok(true));
        let (n, s) = pages(f, &c);
        assert_eq!(&s[..n], &[4, 1, 7], "from the face out: the first page added is next to it");
        assert_eq!(c[4 * 36 + 2], 0x51 + 4, "next to the face: the list's last entry");
        // a new widget card goes before the pages, which stay together next to the face
        assert_eq!(toggle_widget(f, &mut c, 9), Ok(true));
        assert_eq!((c[2 * 36], c[2 * 36 + 7]), (WIDGETS, 0x18));
        let (n, s) = pages(f, &c);
        assert_eq!(&s[..n], &[4, 1, 7]);
        // removing one keeps the others in their order
        assert_eq!(toggle_page(f, &mut c, 1, SEVERAL), Ok(false));
        let (n, s) = pages(f, &c);
        assert_eq!(&s[..n], &[4, 7]);
        assert!(forget(f, &mut c, 4) && !has_page(f, &c, 4) && has_page(f, &c, 7));
        assert!(forget(f, &mut c, 7) && forget(f, &mut c, 9));
        assert_eq!(c, wp3(&stock));
        // the eighth entry is the last one
        for s in 0..6 {
            assert_eq!(toggle_page(f, &mut c, s, SEVERAL), Ok(true));
        }
        assert_eq!(toggle_page(f, &mut c, 6, SEVERAL), Err(Full));
        assert_eq!(pages(f, &c).0, 6);
    }

    #[test]
    fn one_page_before_stub_45() {
        let f = &WP3;
        let mut c = wp3(&[]);
        assert_eq!(toggle_page(f, &mut c, 3, false), Ok(true));
        assert_eq!(toggle_page(f, &mut c, 5, false), Ok(true));
        let (n, s) = pages(f, &c);
        assert_eq!(&s[..n], &[5], "a stub with one loader view: the new page replaces the old one");
    }

    #[test]
    fn prune_maps_the_watch_3_pros_cards() {
        let f = &WP3;
        let mut c = [0u8; WP3.bytes];
        // the stock's own list: activity, workouts, music, sleep, heart rate, then four widgets; and a page of ours
        for (i, v) in [0x21, 0x19, 0x1A, 0x1B, 0x1C].into_iter().enumerate() {
            c[i * f.entry..i * f.entry + 3].copy_from_slice(&[MAPPED, 0, v]);
        }
        let e = &mut c[5 * f.entry..6 * f.entry];
        (e[0], e[2]) = (WIDGETS, 4);
        for (k, id) in [0x0C, 0x01, 0x15, 0x10].into_iter().enumerate() {
            set_widget(f, e, k, id, 7);
        }
        c[6 * f.entry..6 * f.entry + 4].copy_from_slice(&[VIEW, 0, 0x51, 1]);
        prune(f, &mut c, |id| matches!(id, 0x01 | 0x10), |v| v != 0x109);
        let heads: [[u8; 4]; 7] = core::array::from_fn(|i| c[i * f.entry..i * f.entry + 4].try_into().unwrap());
        assert_eq!(heads, [[3, 0, 0x21, 0], [3, 0, 0x1A, 0], [3, 0, 0x1B, 0], [3, 0, 0x1C, 0], [1, 0, 2, 0], [2, 0, 0x51, 1], [0; 4]]);
        let e = &c[4 * f.entry..5 * f.entry];
        assert_eq!((widget(f, e, 0), widget(f, e, 1), widget(f, e, 2)), ((0x01, 7), (0x10, 7), (0, 0)));
    }
}
