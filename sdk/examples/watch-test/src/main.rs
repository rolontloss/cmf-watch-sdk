//! Bench app for a real Watch 3 Pro: phone music (title, artist, keys), the watch face's color index and the heart
//! rate on one screen. Not for release.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod device {
    use cmf_wp2_app::accent::Accent;
    use cmf_wp2_app::lv::{Align, Batch, Class, Ev, Flag, Lv, LvError, LongMode, Obj, Prop, ROOT};
    use cmf_wp2_app::stock::{self, ACCENT, BLACK, CIRCLE, GREY, PRESSED, ROW_BG, ROW_PRESSED};
    use cmf_wp2_app::{
        Api, BUTTON, HEART, LV, MEDIA, MEDIA_NEXT, MEDIA_PAUSE, MEDIA_PLAY, MEDIA_PREV, MEDIA_VOLUME_DOWN,
        MEDIA_VOLUME_UP,
    };

    cmf_wp2_app::entry!(main);

    const CLICKED: i16 = 7;

    struct Screen {
        title: Obj,
        artist: Obj,
        note: Obj,
        keys: [(Obj, Obj); 5],
        swatch: Obj,
        face: Obj,
        heart: Obj,
    }

    fn label(b: &mut Batch, y: i16, w: i32, color: i32, text: &str) -> Result<Obj, LvError> {
        let l = b.create(Class::Label, ROOT)?;
        b.size(l, w, 40)?;
        b.style(l, Prop::TextAlign, 0, 2)?;
        b.style(l, Prop::TextColor, 0, color)?;
        b.long_mode(l, LongMode::Dot)?;
        b.align(l, Align::TopMid, 0, y)?;
        b.text(l, text)?;
        Ok(l)
    }

    fn key(b: &mut Batch, x: i16, y: i16, w: i32, main: bool, text: &str) -> Result<(Obj, Obj), LvError> {
        let k = b.create(Class::Obj, ROOT)?;
        b.size(k, w, 72)?;
        b.align(k, Align::TopMid, x, y)?;
        b.style(k, Prop::BorderWidth, 0, 0)?;
        b.style(k, Prop::Radius, 0, 20)?;
        b.style(k, Prop::BgOpa, 0, 255)?;
        b.style(k, Prop::BgColor, 0, if main { ACCENT } else { ROW_BG })?;
        b.style(k, Prop::BgColor, PRESSED, if main { GREY } else { ROW_PRESSED })?;
        b.flags(k, &[Flag::Clickable], &[Flag::Scrollable])?;
        b.events(k, &[Ev::Clicked])?;
        let l = b.create(Class::Label, k)?;
        if main {
            b.style(l, Prop::TextColor, 0, BLACK)?;
        }
        b.text(l, text)?;
        b.align(l, Align::Center, 0, 0)?;
        Ok((k, l))
    }

    fn build(b: &mut Batch) -> Result<Screen, LvError> {
        stock::theme(b)?;
        let title = label(b, 58, 290, 0xFFFF, "No music")?;
        let artist = label(b, 98, 340, GREY, "")?;
        let keys = [
            key(b, -136, 146, 124, false, "Back")?,
            key(b, 0, 146, 132, true, "Play")?,
            key(b, 136, 146, 124, false, "Next")?,
            key(b, -86, 226, 164, false, "Quieter")?,
            key(b, 86, 226, 164, false, "Louder")?,
        ];
        let note = label(b, 308, 380, GREY, "")?;
        let swatch = b.create(Class::Obj, ROOT)?;
        b.size(swatch, 28, 28)?;
        b.align(swatch, Align::TopMid, -120, 356)?;
        b.style(swatch, Prop::BorderWidth, 0, 0)?;
        b.style(swatch, Prop::Radius, 0, CIRCLE)?;
        b.style(swatch, Prop::BgOpa, 0, 0)?;
        let face = label(b, 350, 300, 0xFFFF, "Reading the face")?;
        let heart = label(b, 392, 220, 0xFFFF, "Heart --")?;
        Ok(Screen { title, artist, note, keys, swatch, face, heart })
    }

    /// Writes `n` after `name` into `buf`.
    fn text<'a>(buf: &'a mut [u8; 40], name: &str, n: i32) -> &'a str {
        let mut at = name.len();
        buf[..at].copy_from_slice(name.as_bytes());
        let mut digits = [0u8; 10];
        let (mut v, mut count) = (n.unsigned_abs(), 0);
        loop {
            digits[count] = b'0' + (v % 10) as u8;
            v /= 10;
            count += 1;
            if v == 0 {
                break;
            }
        }
        if n < 0 {
            buf[at] = b'-';
            at += 1;
        }
        for i in (0..count).rev() {
            buf[at] = digits[i];
            at += 1;
        }
        core::str::from_utf8(&buf[..at]).unwrap_or("")
    }

    fn show_face(api: &Api, lv: &Lv, b: &mut Batch, s: &Screen, last: &mut i32) {
        let mut buf = [0u8; 40];
        let face = Accent::open(api).and_then(|a| a.face());
        let now = face.map_or_else(|e| e, |f| i32::from(f.color));
        if now == *last {
            return;
        }
        *last = now;
        let line = text(&mut buf, if now < 0 { "Face color error " } else { "Face color " }, now);
        let color = face.ok().and_then(|f| f.color());
        let _ = b
            .text(s.face, line)
            .and_then(|_| b.style(s.swatch, Prop::BgOpa, 0, if color.is_some() { 255 } else { 0 }))
            .and_then(|_| b.style(s.swatch, Prop::BgColor, 0, color.map_or(0, |c| i32::from(c.1))))
            .and_then(|_| b.submit(lv));
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 };
        let Some(mut b) = Batch::new() else { return -1 };
        if stock::font(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        let Ok(s) = build(&mut b) else { return 2 };
        if b.submit(&lv).is_err() {
            return 3;
        }
        api.keep_screen_on(true);
        let mut buf = [0u8; 40];
        let bound = api.media_bind(Some(s.title), Some(s.artist));
        let hr = api.heart_rate(true);
        if bound != 0 {
            let _ = b.text(s.note, text(&mut buf, "Music error ", bound)).and_then(|_| b.submit(&lv));
        }
        if hr != 0 {
            let _ = b.text(s.heart, text(&mut buf, "Heart error ", hr)).and_then(|_| b.submit(&lv));
        }
        let (mut playing, mut color) = (false, i32::MIN);
        show_face(api, &lv, &mut b, &s, &mut color);
        loop {
            let e = api.event(2000);
            show_face(api, &lv, &mut b, &s, &mut color);
            let Some(e) = e else { continue };
            let done = match e.kind {
                BUTTON => return 0,
                HEART if e.delta > 0 => b.text(s.heart, text(&mut buf, "Heart ", e.delta.into())),
                HEART => b.text(s.heart, "Heart --"),
                MEDIA => {
                    playing = e.x != 0;
                    b.text(s.keys[1].1, if playing { "Pause" } else { "Play" })
                        .and_then(|_| b.text(s.note, if e.y != 0 { "Phone connected" } else { "No music on the phone" }))
                }
                LV if e.y == CLICKED => {
                    let Some(i) = s.keys.iter().position(|k| k.0.0 == e.x as u16) else { continue };
                    let play = if playing { MEDIA_PAUSE } else { MEDIA_PLAY };
                    let rc = api.media_key([MEDIA_PREV, play, MEDIA_NEXT, MEDIA_VOLUME_DOWN, MEDIA_VOLUME_UP][i]);
                    let sent = ["Sent: back", "Sent: play", "Sent: next", "Sent: quieter", "Sent: louder"][i];
                    let sent = if i == 1 && playing { "Sent: pause" } else { sent };
                    let line = match rc {
                        0 => sent,
                        -19 => "No music on the phone",
                        _ => text(&mut buf, "Key error ", rc),
                    };
                    b.text(s.note, line)
                }
                _ => continue,
            };
            let _ = done.and_then(|_| b.submit(&lv));
        }
    }
}
