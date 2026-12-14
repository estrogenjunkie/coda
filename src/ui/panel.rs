//! The side panel (340 wide, 280 at medium widths): the playing song's title and artists (sliding when
//! too long), More and Close; its big cover; then three tabs: Lyrics (synced, the line being sung big),
//! Up next and Friends (`friends.rs`).

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Align2, Color32, CornerRadius, CursorIcon, Id, Rect, Sense, Stroke, Ui, pos2, vec2};

use super::fin::{self, Look};
use super::frame::Layout;
use super::motion;
use super::svgicon;
use super::theme::{bold, heavy, regular};
use super::tracks::one_line;
use super::util::fmt_ms;
use super::{CodaApp, Undo};
use crate::model::{Command, LyricLine, PlayStatus, TrackInfo};

/// Up next's rows.
const ROW: f32 = 46.0;
/// The room at the panel's sides, the header's height (16 over the title, its two lines) and the tabs'
/// row.
const PAD: f32 = 16.0;
const HEAD_H: f32 = 60.0;
const TABS_ROW_H: f32 = 40.0;
/// Where the shuffle rules card's being open is kept (egui's temp data).
const RULES_OPEN: &str = "panel-rules-open";
/// Where a row of Up next being dragged is kept (egui's temp data).
const QUEUE_DRAG: &str = "queue-drag";
/// A shuffle rule's row in the rules card: its name and switch.
const RULE_ROW: f32 = 34.0;

/// A row of Up next being dragged: its place.
#[derive(Clone, Copy, Debug, PartialEq)]
struct QueueDrag {
    from: usize,
}

/// Of `n` rows `ROW` tall from `top`, the ones in `view` (a few more at the ends).
fn visible_rows(top: f32, n: usize, view: egui::Rangef) -> std::ops::Range<usize> {
    let first = ((view.min - top) / ROW).floor().max(0.0) as usize;
    let below = ((view.max - top) / ROW).ceil();
    let last = if below > 0.0 { (below as usize + 1).min(n) } else { 0 };
    first.min(last)..last
}

/// Of `n` rows `ROW` tall from `top`, the one at height `y` (the first or last beyond them).
fn drop_row(top: f32, n: usize, y: f32) -> usize {
    (((y - top) / ROW).floor().max(0.0) as usize).min(n.saturating_sub(1))
}

/// How long (base seconds, see [`motion::secs`]) the side panel's lyrics take to glide when the sung
/// line changes: the list sliding to keep it in place, the line growing into its size and colour.
const LYRIC_GLIDE: f32 = 0.45;

/// The lyrics list's scroll: gliding from `from` to `to` since `since`, for the sung line `li`.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct LyricScroll {
    from: f32,
    to: f32,
    since: f64,
    li: Option<usize>,
    /// Set once the list has been shown: the first time it is put in place without a glide.
    shown: bool,
}

impl LyricScroll {
    /// Where the scroll is at `now`, the glide taking `secs`.
    fn at(&self, now: f64, secs: f64) -> f32 {
        let t = if secs > 0.0 { ((now - self.since) / secs).clamp(0.0, 1.0) as f32 } else { 1.0 };
        self.from + (self.to - self.from) * motion::ease_out(t)
    }

    /// Still on its way.
    fn gliding(&self, now: f64, secs: f64) -> bool {
        self.from != self.to && now - self.since < secs
    }
}

/// A galley's text with a newline where each of its rows ends, so another layout breaks the same way.
fn rows_text(galley: &egui::Galley) -> String {
    galley.rows.iter().map(|r| r.glyphs.iter().map(|g| g.chr).collect::<String>().trim_end().to_owned()).collect::<Vec<_>>().join("
")
}

/// A song's lyrics as far as Coda knows them.
#[derive(Clone)]
pub enum Lyrics {
    Loading,
    None,
    Lines { lines: Arc<Vec<LyricLine>>, synced: bool },
}

/// Lyrics fetched this run, by song.
pub type LyricsCache = HashMap<String, Lyrics>;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Lyrics,
    UpNext,
    Friends,
}

/// How long a too-long title or artist rests at each end, and how fast it slides (points a second),
/// and how long it fades back to its start.
const MARQUEE_REST: f64 = 2.0;
const MARQUEE_SPEED: f64 = 30.0;
const MARQUEE_FADE: f64 = 0.3;

/// Where a line `over` points too long has slid to, `t` seconds after it was first shown, and how
/// visible it is: it rests at its start, slides left until its end shows, rests, fades out and comes
/// back at its start. Returns (offset, opacity).
pub fn marquee_at(t: f64, over: f32) -> (f32, f32) {
    if over <= 0.0 {
        return (0.0, 1.0);
    }
    let slide = f64::from(over) / MARQUEE_SPEED;
    let cycle = MARQUEE_REST + slide + MARQUEE_REST;
    let ph = t.max(0.0) % cycle;
    let off = if ph < MARQUEE_REST { 0.0 } else { ((ph - MARQUEE_REST) * MARQUEE_SPEED).min(f64::from(over)) } as f32;
    // Fades out over the end of the last rest and back in over the start of the first.
    let alpha = if ph > cycle - MARQUEE_FADE { (cycle - ph) / MARQUEE_FADE } else if ph < MARQUEE_FADE && t >= cycle { ph / MARQUEE_FADE } else { 1.0 };
    (off, alpha.clamp(0.0, 1.0) as f32)
}

/// The big cover's side in a panel `w` wide whose cover can start at `top` and must leave `keep`
/// above `bottom` (after its own 18 under it): the panel's width less 32, smaller only when the panel
/// is too short; never under 80.
pub fn cover_side(w: f32, top: f32, bottom: f32, keep: f32) -> f32 {
    let full = (w - 2.0 * PAD).max(0.0);
    let room = bottom - keep - 18.0 - top;
    full.min(room).max(80.0f32.min(full)).round()
}

/// A lyric line's strength (its colour's opacity) by its place `i` to the sung line `li`: the sung
/// one full, the two after it 75 %, the ones just before it 50 %, the rest 30 %. Before the first
/// line starts the first two are "next".
pub fn lyric_alpha(i: usize, li: Option<usize>) -> f32 {
    let d = match li {
        Some(li) => i as i64 - li as i64,
        None => i as i64 + 1,
    };
    match d {
        0 => 1.0,
        1 | 2 => 0.75,
        -2 | -1 => 0.5,
        _ => 0.3,
    }
}

/// A horizontal fade over `rect`: `left` colour at its left edge to `right` at its right.
fn hgradient(painter: &egui::Painter, rect: Rect, left: Color32, right: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), left);
    mesh.colored_vertex(rect.right_top(), right);
    mesh.colored_vertex(rect.right_bottom(), right);
    mesh.colored_vertex(rect.left_bottom(), left);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// How long until a sliding line next moves (0 while it slides or fades), `t` seconds after it was
/// first shown, `over` points too long.
pub fn marquee_wait(t: f64, over: f32) -> f64 {
    if over <= 0.0 {
        return f64::INFINITY;
    }
    let slide = f64::from(over) / MARQUEE_SPEED;
    let cycle = MARQUEE_REST + slide + MARQUEE_REST;
    let ph = t.max(0.0) % cycle;
    if ph < MARQUEE_FADE && t >= cycle {
        0.0
    } else if ph < MARQUEE_REST {
        MARQUEE_REST - ph
    } else if ph < MARQUEE_REST + slide {
        0.0
    } else if ph < cycle - MARQUEE_FADE {
        cycle - MARQUEE_FADE - ph
    } else {
        0.0
    }
}

/// The class a lyric line gets from its distance to the line being sung (`li`, -1 before the first):
/// far (dim), plain (muted), next (text) or now (big).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineLook {
    Far,
    Plain,
    Next,
    Now,
}

pub fn line_look(i: usize, li: Option<usize>) -> LineLook {
    let Some(li) = li else {
        return if i < 2 { LineLook::Next } else if i < 3 { LineLook::Plain } else { LineLook::Far };
    };
    let d = i as i64 - li as i64;
    match d {
        d if d <= -3 => LineLook::Far,
        d if d < 0 => LineLook::Plain,
        0 => LineLook::Now,
        d if d <= 2 => LineLook::Next,
        3 => LineLook::Plain,
        _ => LineLook::Far,
    }
}

/// The line being sung at `pos_ms` (the last one that has started), if any.
pub fn line_at(lines: &[LyricLine], pos_ms: u32) -> Option<usize> {
    lines.iter().rposition(|l| l.start_ms <= pos_ms)
}

impl CodaApp {
    /// The playing song's lyrics: asked for once, the first time they are needed.
    pub(super) fn current_lyrics(&mut self) -> Option<Lyrics> {
        let uri = self.playback.track.as_ref().filter(|t| !t.is_local)?.uri.clone();
        if let Some(l) = self.lyrics.get(&uri) {
            return Some(l.clone());
        }
        self.lyrics.insert(uri.clone(), Lyrics::Loading);
        self.send(Command::Lyrics(uri));
        Some(Lyrics::Loading)
    }

    pub(super) fn side_panel(&mut self, ui: &mut Ui, _l: &Layout) {
        let r = ui.max_rect();
        let p = self.palette;
        // The big cover's place: the panel's width less 32, smaller only when the tabs' page would
        // keep under 220.
        let cover_top = r.top() + HEAD_H + 14.0;
        let side = cover_side(r.width(), cover_top, r.bottom(), TABS_ROW_H + 220.0);
        let cover = Rect::from_min_size(pos2(r.center().x - side / 2.0, cover_top), vec2(side, side));
        // The tint (Settings: Tint panel from cover), under the header and the cover: the cover's
        // colour fading into the panel's.
        let tint_h = (cover.bottom() + 18.0 - r.top()).min(r.height());
        let tint = self.panel_tint_color().map(|c| motion::color(ui.ctx(), Id::new("panel-tint"), c, 0.6));
        if let Some(top) = tint {
            fin::vgradient(ui.painter(), Rect::from_min_size(r.min, vec2(r.width(), tint_h)), top, p.sidebar_bg);
        }
        let bg_at = move |y: f32| tint.map_or(p.sidebar_bg, |top| motion::mix(top, p.sidebar_bg, ((y - r.top()) / tint_h).clamp(0.0, 1.0)));
        self.panel_head(ui, r, &bg_at);
        let below = if self.playback.track.is_some() {
            let url = self.playback.track.as_ref().and_then(|t| t.cover_large.clone().or_else(|| t.cover_small.clone()));
            if !self.images.paint(ui, url.as_deref(), cover, 8, p.placeholder) {
                svgicon::paint(ui.painter(), Rect::from_center_size(cover.center(), vec2(48.0, 48.0)), "note", p.text_weak, svgicon::STROKE);
            }
            cover.bottom() + 18.0
        } else {
            r.top() + HEAD_H
        };
        let tabs = Rect::from_min_size(pos2(r.left(), below), vec2(r.width(), TABS_ROW_H));
        self.panel_tabs(ui, tabs);
        let body = Rect::from_min_max(pos2(r.left(), tabs.bottom()), r.max);
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt("panel-body").max_rect(body));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        match self.frame.panel_tab {
            Tab::Lyrics => self.panel_lyrics(&mut child, body),
            Tab::UpNext => self.panel_up_next(&mut child, body),
            Tab::Friends => self.panel_friends(&mut child, body),
        }
        self.panel_rules_popup(ui, r, tabs.top());
    }

    /// The header's tint while Settings has it on and the playing song's cover has a colour: that
    /// colour a little into the panel's (less on the light theme).
    fn panel_tint_color(&self) -> Option<Color32> {
        if !self.prefs.panel_tint {
            return None;
        }
        let cover = self.playback.track.as_ref().and_then(|t| t.cover_large.as_deref().or(t.cover_small.as_deref()))?;
        let p = &self.palette;
        match self.images.swatch(cover) {
            super::images::Swatch::Color(c) => Some(motion::mix(p.sidebar_bg, c, if p.dark { 0.34 } else { 0.2 })),
            _ => None,
        }
    }

    /// Where the song plays from, as far as it is known: the list and its name.
    fn panel_source(&self) -> Option<(crate::model::Source, String, Option<String>)> {
        let s = self.playback.source.clone().or_else(|| self.deck.as_ref().map(|d| d.source.clone()))?;
        let name = self.source_title(&s);
        if name.trim().is_empty() {
            return None;
        }
        Some((s, name, None))
    }

    /// `text` on one line from `at`, `width` wide: as it is when it fits, else sliding slowly left
    /// to show its end and back ([`marquee_at`]), softly cut at the right edge (over `bg`). With
    /// fades only, cut with "…". Returns its height.
    #[allow(clippy::too_many_arguments)]
    fn marquee(&self, ui: &Ui, id: Id, text: &str, font: egui::FontId, color: Color32, at: egui::Pos2, width: f32, bg: Color32) -> f32 {
        let g = ui.painter().layout_no_wrap(text.to_owned(), font.clone(), color);
        let h = g.size().y;
        let over = g.size().x - width;
        if over <= 0.0 || !motion::moves() {
            let g = if over <= 0.0 { g } else { one_line(ui, text, font, color, width, false) };
            ui.painter().galley(at, g, color);
            return h;
        }
        // Timed from when this text was first shown here.
        let key = id.with(text);
        let now = ui.input(|i| i.time);
        let since = ui.data_mut(|d| *d.get_temp_mut_or_insert_with(key, || now));
        let t = now - since;
        let (off, alpha) = marquee_at(t, over);
        let rect = Rect::from_min_size(at, vec2(width, h));
        let clip = rect.intersect(ui.clip_rect());
        ui.painter().with_clip_rect(clip).galley_with_override_text_color(pos2(at.x - off, at.y), g, color.gamma_multiply(alpha));
        // The soft edge where the words are cut.
        if off < over {
            let edge = Rect::from_min_max(pos2(rect.right() - 18.0, rect.top()), rect.max);
            hgradient(ui.painter(), edge, bg.gamma_multiply(0.0), bg);
        }
        let wait = marquee_wait(t, over);
        if wait <= 0.0 {
            ui.ctx().request_repaint();
        } else {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait));
        }
        h
    }

    /// The header: the song's title (19, bold) and artists (13) on a line each, sliding when too long;
    /// More and Close on the right. More opens: Go to playlist (the list it plays from, greyed while
    /// it plays from none) and the shuffle rules. The song's own menu is its right-click.
    fn panel_head(&mut self, ui: &mut Ui, r: Rect, bg_at: &dyn Fn(f32) -> Color32) {
        let p = self.palette;
        let left = r.left() + PAD;
        let top = r.top() + 16.0;
        let btn_y = top + 11.5 - 14.0;
        let x_btn = Rect::from_min_size(pos2(r.right() - 8.0 - 28.0, btn_y), vec2(28.0, 28.0));
        let w = ui.ctx().content_rect().width();
        if fin::ib(ui, &p, x_btn, Id::new("panel-close"), "x", Look::Plain, "Close (Ctrl+P)").clicked() {
            self.toggle_side_panel(w);
        }
        let Some(track) = self.playback.track.clone() else {
            ui.painter().text(pos2(left, x_btn.center().y), Align2::LEFT_CENTER, "Nothing playing", regular(13.0), p.text_weak);
            return;
        };
        let more = x_btn.translate(vec2(-30.0, 0.0));
        let more_resp = fin::ib(ui, &p, more, Id::new("panel-more"), "more", Look::Plain, "More");
        // For a picture (`more`): the menu open.
        if self.shot_flag("more") {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&more_resp));
        }
        let can_go = self.playing_source().is_some();
        #[derive(Clone, Copy)]
        enum Pick {
            Source,
            Rules,
        }
        let mut pick = None;
        egui::Popup::menu(&more_resp).align(egui::RectAlign::BOTTOM_END).show(|ui| {
            fin::menu_width(ui);
            let go = fin::menu_item(ui, Some("lib"), "Go to playlist", None, false, can_go);
            let go = if can_go { go } else { go.on_hover_text("Not playing from a list") };
            if go.clicked() {
                pick = Some(Pick::Source);
                ui.close();
            }
            if fin::menu_item(ui, Some("shuffle"), "Shuffle rules", None, false, true).clicked() {
                pick = Some(Pick::Rules);
                ui.close();
            }
        });
        match pick {
            Some(Pick::Source) => {
                let ctx = ui.ctx().clone();
                self.go_to_playing_source(&ctx);
            }
            Some(Pick::Rules) => Self::set_panel_rules_open(ui.ctx(), true),
            None => {}
        }
        let tw = more.left() - 8.0 - left;
        let th = self.marquee(ui, Id::new("panel-title"), &track.name, heavy(19.0), p.text_strong, pos2(left, top), tw, bg_at(top + 10.0));
        let ay = top + th + 2.0;
        self.marquee(ui, Id::new("panel-artist"), &track.artist_line(), regular(13.0), p.text_weak, pos2(left, ay), tw, bg_at(ay + 8.0));
    }

    /// The plinth (`.plinth`): a dark gradient box, round 12, with the turntable in the middle, the start
    /// button and its light front left, and the 33 / 45 keys front right.
    pub(super) fn panel_plinth(&mut self, ui: &mut Ui, plinth: Rect, d: f32) {
        // The record player is dark in both themes.
        let p = self.palette.on_dark();
        let painter = ui.painter().clone();
        fin::gradient_rect(&painter, plinth, 12, Color32::from_rgb(26, 26, 29), Color32::from_rgb(17, 17, 19));
        painter.rect_stroke(plinth, CornerRadius::same(12), Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
        painter.hline((plinth.left() + 10.0)..=(plinth.right() - 10.0), plinth.top() + 1.5, Stroke::new(1.0, Color32::from_white_alpha(11)));

        let track = self.playback.track.clone();
        let url = track.as_ref().and_then(|t| t.cover_large.clone().or_else(|| t.cover_small.clone()));
        let label = url.as_deref().and_then(|u| self.images.get(u, d * 0.72)).map(|t| t.id);
        let spin = self.deck_spin(ui);
        let playing = self.playback.status == PlayStatus::Playing;
        let arm = motion::tonearm(ui.ctx(), Id::new("panel-arm"), self.is_playing(), self.song_done());
        let origin = pos2(plinth.center().x - d * 1.16 / 2.0, plinth.center().y - d / 2.0);
        fin::turntable(&painter, origin, d, label, spin, &arm);

        // Start / stop (18×12) and the light, 12 in and 10 up.
        let stb = Rect::from_min_size(pos2(plinth.left() + 12.0, plinth.bottom() - 10.0 - 12.0), vec2(18.0, 12.0));
        let resp = ui.interact(stb.expand(3.0), Id::new("plinth-start"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        painter.rect_filled(stb, CornerRadius::same(3), if resp.hovered() { p.widget_hover_bg } else { p.widget_bg });
        painter.rect_stroke(stb, CornerRadius::same(3), Stroke::new(1.0, Color32::from_rgb(52, 52, 58)), egui::StrokeKind::Inside);
        let tip = if self.listening() { "Listening along" } else { "Start / stop" };
        if resp.on_hover_text(tip).clicked() && track.is_some() && !self.listening() {
            self.send(Command::PlayPause);
        }
        let led = pos2(stb.right() + 7.0 + 3.0, stb.center().y);
        if playing {
            painter.circle_filled(led, 6.0, p.accent_ink.gamma_multiply(0.25));
            painter.circle_filled(led, 3.0, p.accent_ink);
        } else {
            painter.circle_filled(led, 3.0, p.text_faint);
        }
        // 33 and 45: 9.5 px, 5 either side, 4 apart, 12 in and 9 up.
        let font = regular(9.5);
        let mut x = plinth.right() - 12.0;
        for (text, on) in [("45", false), ("33", true)] {
            let g = ui.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font.clone(), if on { p.text } else { p.text_weak }));
            let key = Rect::from_min_size(pos2(x - g.size().x - 10.0, plinth.bottom() - 9.0 - g.size().y - 2.0), vec2(g.size().x + 10.0, g.size().y + 2.0));
            painter.rect_filled(key, CornerRadius::same(3), if on { p.widget_hover_bg } else { p.widget_bg });
            painter.galley(pos2(key.left() + 5.0, key.top() + 1.0), g, if on { p.text } else { p.text_weak });
            x = key.left() - 4.0;
        }
    }

    /// Lyrics, Up next and Friends as plain words 20 apart from 16 in: the open one bold in the strong
    /// colour with a 2 pt line under it, the others semibold and faint; a 1 pt line under the row. As
    /// the Songs / Blocked tabs: when another is picked the line slides there ([`motion::marker`] over
    /// [`motion::TAB`]) as the words change colour over the same time. With Friends, its layout button
    /// at the row's right end.
    pub(super) fn panel_tabs(&mut self, ui: &mut Ui, tabs: Rect) {
        let p = self.palette;
        let painter = ui.painter().clone();
        let base = tabs.bottom() - 1.0;
        painter.hline(tabs.left()..=tabs.right(), base + 0.5, Stroke::new(1.0, p.border));
        let all = [(Tab::Lyrics, "Lyrics"), (Tab::UpNext, "Up next"), (Tab::Friends, "Friends")];
        let mut x = tabs.left() + PAD;
        let line_top = base - 2.0;
        let mut line = None;
        for (k, (tab, name)) in all.into_iter().enumerate() {
            let on = self.frame.panel_tab == tab;
            let font = if on { heavy(13.0) } else { bold(13.0) };
            let g = ui.fonts_mut(|f| f.layout_no_wrap(name.to_owned(), font, Color32::PLACEHOLDER));
            let (gw, gh) = (g.size().x, g.size().y);
            // The words sit 7 over the line under them, which sits on the row's line.
            let ty = line_top - 7.0 - gh;
            let hit = Rect::from_min_max(pos2(x - 4.0, ty - 6.0), pos2(x + gw + 4.0, base));
            let resp = ui.interact(hit, Id::new(("panel-tab", k)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let ink = if on {
                p.text_strong
            } else if resp.hovered() {
                p.text_weak
            } else {
                p.text_faint
            };
            let ink = motion::color(ui.ctx(), resp.id.with("ink"), ink, motion::TAB);
            painter.galley_with_override_text_color(pos2(x, ty), g, ink);
            if on {
                line = Some((k, Rect::from_min_size(pos2(x, line_top), vec2(gw, 2.0))));
            }
            if resp.clicked() {
                self.frame.panel_tab = tab;
            }
            x += gw + 20.0;
        }
        motion::marker(ui.ctx(), Id::new("panel-tab-line"), tabs.left_top(), line, motion::TAB, |r, a| {
            painter.rect_filled(r, CornerRadius::same(1), p.text_strong.gamma_multiply(a));
        });
        if self.frame.panel_tab == Tab::Friends {
            let b = Rect::from_min_size(pos2(tabs.right() - 8.0 - 26.0, base - 7.0 - 26.0 + 4.0), vec2(26.0, 26.0));
            self.friends_layout_button(ui, b);
        }
    }

    /// The shuffle rules, from the header's More menu: a card over the panel under the header, closed
    /// by a click outside it or Esc.
    fn panel_rules_popup(&mut self, ui: &mut Ui, r: Rect, top: f32) {
        let ctx = ui.ctx().clone();
        let open_id = Id::new(RULES_OPEN);
        if !ctx.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false) {
            return;
        }
        let w = r.width() - 16.0;
        let area = egui::Area::new(Id::new("panel-rules-pop")).order(egui::Order::Foreground).fixed_pos(pos2(r.left() + 8.0, (top - 200.0).max(r.top() + 56.0))).show(&ctx, |ui| {
            egui::Frame::popup(ui.style()).inner_margin(0.0).show(ui, |ui| {
                // As tall as the card and Reshuffle under it, 14 below that.
                let at = ui.cursor().min;
                let bottom = self.panel_rules(ui, Rect::from_min_size(at, vec2(w, 1.0)), true);
                ui.allocate_exact_size(vec2(w, bottom - at.y + 14.0), Sense::hover());
            });
        });
        let (pressed, at, esc) = ctx.input(|i| (i.pointer.any_pressed(), i.pointer.interact_pos(), i.key_pressed(egui::Key::Escape)));
        if esc || (pressed && at.is_some_and(|a| !area.response.rect.contains(a))) {
            ctx.data_mut(|d| d.insert_temp(open_id, false));
        }
    }

    /// Opens or closes the shuffle rules card (for pictures: the `rules` flag).
    pub(super) fn set_panel_rules_open(ctx: &egui::Context, open: bool) {
        ctx.data_mut(|d| d.insert_temp(Id::new(RULES_OPEN), open));
    }

    /// The lyrics: 15 pt bold lines 12 apart in the strong colour, fainter the further from the sung
    /// line ([`lyric_alpha`]); the sung line 20 pt in full; it stays 30 % down the view. When it
    /// changes the list glides there and the new line grows as the last one shrinks back
    /// ([`LYRIC_GLIDE`]); with fades only everything jumps. A click on a line plays from there.
    pub(super) fn panel_lyrics(&mut self, ui: &mut Ui, body: Rect) {
        let p = self.palette;
        let (pad_top, gap, size, now_size) = (16.0, 12.0, 15.0, 20.0);
        let lyrics = self.current_lyrics();
        // What has just come for this song fades in.
        let fade_id = Id::new(("lyrics", self.playback.track.as_ref().map(|t| t.uri.clone())));
        let left = body.left() + PAD;
        let width = body.width() - PAD - 18.0;
        let lines = match lyrics {
            Some(Lyrics::Lines { lines, synced }) => (lines, synced),
            Some(Lyrics::Loading) => {
                // Nothing at first, then placeholder lines.
                let rows = Rect::from_min_size(pos2(left, body.top() + pad_top - 4.0), vec2(width, (size * 2.2) * 6.0));
                motion::loading(ui, Id::new("lyrics-loading"), rows, size * 2.2, false, &self.palette);
                return;
            }
            Some(Lyrics::None) | None => {
                let text = if self.playback.track.is_some() { "No lyrics for this song" } else { "Nothing playing" };
                let was = motion::content_in(ui, fade_id);
                ui.painter().text(pos2(left, body.top() + pad_top), Align2::LEFT_TOP, text, regular(13.0), p.text_weak);
                ui.set_opacity(was);
                return;
            }
        };
        let was = motion::content_in(ui, fade_id);
        let (lines, synced) = lines;
        let pos = self.seek_preview.map_or(self.playback.current_position_ms(), |v| v as u32);
        let li = if synced { line_at(&lines, pos) } else { None };
        let ctx = ui.ctx().clone();
        let layout = |ui: &Ui, text: String, px: f32, lh: f32, wrap: f32| {
            let format = egui::text::TextFormat { font_id: heavy(px), color: p.text_strong, line_height: Some((px * lh).round()), ..Default::default() };
            let mut job = egui::text::LayoutJob::single_section(text, format);
            job.wrap.max_width = wrap;
            ui.fonts_mut(|f| f.layout_job(job))
        };

        // Lay every line out to find where the sung one is. Each line is `w` of the way to being the
        // sung one: its size, line height and strength follow, so the line becoming sung grows as the
        // last one shrinks back.
        let mut galleys = Vec::with_capacity(lines.len());
        let mut y = 0.0;
        let mut now_top = None;
        for (i, line) in lines.iter().enumerate() {
            let look = if synced { line_look(i, li) } else { LineLook::Next };
            let w = if synced { motion::toward(&ctx, Id::new(("lyric-now", i)), look == LineLook::Now, LYRIC_GLIDE) } else { 0.0 };
            // In quarter-pixel steps: every size is a font of its own to egui, kept for the run.
            let px = ((size + (now_size - size) * w) * 4.0).round() / 4.0;
            let lh = 1.3 + (1.25 - 1.3) * w;
            // Every line breaks where it breaks when sung (laid out at that size), so it doesn't
            // re-wrap as it grows: those breaks go into the text at the smaller sizes.
            let sung = layout(ui, line.words.clone(), now_size, 1.25, width);
            let g = if w >= 1.0 { sung } else { layout(ui, rows_text(&sung), px, lh, width) };
            if look == LineLook::Now {
                now_top = Some(y);
            }
            let h = g.size().y;
            let alpha = if synced { lyric_alpha(i, li) } else { 1.0 };
            galleys.push((y, alpha, w, g, i));
            y += h + gap;
        }
        let content_h = y - gap + 140.0;
        let view_h = body.height() - pad_top;
        let want = now_top.map_or(0.0, |t| t - view_h * 0.3);
        let target = if want > view_h * 0.1 { want } else { 0.0 };
        // When the sung line changes the list glides to keep it in place (a jump with fades only, and
        // the first time); the wheel scrolls freely and ends a glide.
        let id = Id::new("lyrics-scroll");
        let secs = f64::from(motion::secs(LYRIC_GLIDE));
        let now = ctx.input(|i| i.time);
        let mut s = ui.data(|d| d.get_temp::<LyricScroll>(id)).unwrap_or_default();
        if s.li != li || !s.shown {
            let from = if s.shown && motion::moves() { s.at(now, secs) } else { target };
            s = LyricScroll { from, to: target, since: now, li, shown: true };
        }
        let hovered = ui.rect_contains_pointer(body);
        if hovered {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                let here = s.at(now, secs) - scroll;
                s.from = here;
                s.to = here;
            }
        }
        let most = (content_h - view_h).max(0.0);
        let offset = s.at(now, secs).clamp(0.0, most);
        if s.gliding(now, secs) {
            ctx.request_repaint();
        }
        ui.data_mut(|d| d.insert_temp(id, s));

        let top = body.top() + pad_top - offset;
        for (gy, alpha, w, g, i) in galleys {
            let at = pos2(left, top + gy);
            let rect = Rect::from_min_size(at, vec2(width, g.size().y));
            if rect.bottom() < body.top() || rect.top() > body.bottom() {
                continue;
            }
            let resp = ui.interact(rect, Id::new(("lyric", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let rest = if resp.hovered() { (alpha + 0.2).min(1.0) } else { alpha };
            let color = p.text_strong.gamma_multiply(rest + (1.0 - rest) * w);
            ui.painter().galley_with_override_text_color(at, g, color);
            if synced && !self.listening() && resp.on_hover_text(format!("Play from {}", fmt_ms(lines[i].start_ms))).clicked() {
                let ms = lines[i].start_ms;
                self.playback.position_ms = ms;
                self.playback.position_at = Some(std::time::Instant::now());
                self.send(Command::SeekMs(ms));
            }
        }
        ui.set_opacity(was);
        // The lines fade out over the bottom 15 %.
        let fade = Rect::from_min_max(pos2(body.left(), body.bottom() - body.height() * 0.15), body.max);
        fin::vgradient(ui.painter(), fade, Color32::TRANSPARENT, p.sidebar_bg);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }

    /// Up next: the songs to come, 46 tall (cover 38, title and artists). The ones the user queued
    /// come first, under "Queued" and over "Next from NAME" (only while there are some). A click
    /// plays a song, a right-click opens its menu; a row is dragged to a new place. The list fades
    /// out over its bottom 15 %.
    pub(super) fn panel_up_next(&mut self, ui: &mut Ui, body: Rect) {
        let p = self.palette;
        let list = self.up_next.clone().unwrap_or_default();
        let queued = self.queued.min(list.len());
        let left = body.left() + PAD;
        let width = body.width() - 2.0 * PAD;
        if list.is_empty() {
            let text = if self.playback.track.is_some() { "Nothing up next" } else { "Nothing playing" };
            ui.painter().text(pos2(left, body.top() + 10.0), Align2::LEFT_TOP, text, regular(13.0), p.text_weak);
            return;
        }
        let source = self.panel_source().map(|(_, name, _)| name);
        egui::ScrollArea::vertical().id_salt("upnext-scroll").auto_shrink(false).show(ui, |ui| {
            let mut y = ui.cursor().top() + 10.0;
            let label = |ui: &Ui, y: &mut f32, text: &str| {
                let g = one_line(ui, text, regular(11.5), p.text_faint, width, false);
                let h = g.size().y;
                ui.painter().galley(pos2(left, *y), g, p.text_faint);
                *y += h + 6.0;
            };
            if queued > 0 {
                label(ui, &mut y, "Queued");
            }
            let queued_top = y;
            y += queued as f32 * ROW;
            if queued > 0 {
                y += 8.0;
                let next = source.as_deref().map_or_else(|| "Next".to_owned(), |s| format!("Next from {s}"));
                label(ui, &mut y, &next);
            }
            let rest_top = y;
            y += (list.len() - queued) as f32 * ROW;
            // Each part's rows: only the ones in view are drawn (and the one being dragged).
            let clip = ui.clip_rect();
            let drag = ui.ctx().data(|d| d.get_temp::<QueueDrag>(Id::new(QUEUE_DRAG)));
            let mut menu: Option<(usize, egui::Pos2)> = None;
            let mut started: Option<usize> = None;
            let mut play: Option<usize> = None;
            for (part, top, range) in [(0, queued_top, 0..queued), (1, rest_top, queued..list.len())] {
                let shown = visible_rows(top, range.len(), clip.y_range());
                let dragged = drag.filter(|d| range.contains(&d.from)).map(|d| d.from - range.start);
                for r in shown.chain(dragged) {
                    let k = range.start + r;
                    let row = Rect::from_min_size(pos2(left - 6.0, top + r as f32 * ROW), vec2(width + 12.0, ROW));
                    let resp = self.queue_row(ui, row, &list[k], k);
                    if resp.drag_started_by(egui::PointerButton::Primary) {
                        started = Some(k);
                        if !list[k].is_local {
                            resp.dnd_set_drag_payload(super::dnd::SongsDrag::one(&list[k]));
                        }
                    }
                    if resp.clicked() {
                        play = Some(k);
                    }
                    if resp.secondary_clicked() && part == 1 {
                        menu = Some((k, resp.interact_pointer_pos().unwrap_or(row.center())));
                    }
                    if part == 0 {
                        let mut remove = false;
                        resp.context_menu(|ui| {
                            fin::menu_width(ui);
                            if fin::menu_item(ui, Some("x"), "Remove from queue", None, false, true).clicked() {
                                remove = true;
                                ui.close();
                            }
                        });
                        if remove {
                            self.send(Command::Unqueue(Some(k)));
                        }
                    }
                }
            }
            if let Some((k, at)) = menu {
                self.open_song_menu(&list[k], at, None);
            }
            if let Some(k) = play.filter(|_| !self.listening()) {
                // The first one is simply the next song; a later one plays from its place in the list.
                if k == 0 {
                    self.send(Command::Next);
                } else {
                    self.play_track_from_up_next(&list[k].uri);
                }
            }
            self.queue_drag(ui, started, &list, queued, (queued_top, rest_top), left..=(left + width), body);
            ui.allocate_space(vec2(width, (y - ui.cursor().top() + 16.0).max(0.0)));
        });
        // The list fades out over its bottom 15 %.
        let fade = Rect::from_min_max(pos2(body.left(), body.bottom() - body.height() * 0.15), body.max);
        fin::vgradient(ui.painter(), fade, Color32::TRANSPARENT, p.sidebar_bg);
    }

    /// A 46-tall row of Up next (place `k`): its cover (38, round 5), 11 to its title (13 semibold)
    /// and artists (11.5), each on one line. Dragged anywhere on it.
    fn queue_row(&mut self, ui: &mut Ui, rect: Rect, t: &TrackInfo, k: usize) -> egui::Response {
        let p = self.palette;
        let resp = ui.interact(rect, Id::new(("qrow", &t.uri, k)), Sense::click_and_drag());
        if resp.hovered() || resp.dragged() {
            ui.painter().rect_filled(rect, CornerRadius::same(6), p.hover_bg);
        }
        let cover = Rect::from_min_size(pos2(rect.left() + 6.0, rect.center().y - 19.0), vec2(38.0, 38.0));
        if !self.images.paint(ui, t.cover_small.as_deref(), cover, 5, p.placeholder) {
            svgicon::paint(ui.painter(), cover.shrink(10.0), "note", p.text_weak, svgicon::STROKE);
        }
        let x = cover.right() + 11.0;
        let tw = (rect.right() - 6.0 - x).max(20.0);
        let title = one_line(ui, &t.name, bold(13.0), p.text_strong, tw, false);
        let artist = one_line(ui, &t.artist_line(), regular(11.5), p.text_weak, tw, false);
        let th = title.size().y;
        let h = th + 2.0 + artist.size().y;
        let ty = rect.center().y - h / 2.0;
        ui.painter().galley(pos2(x, ty), title, p.text_strong);
        ui.painter().galley(pos2(x, ty + th + 2.0), artist, p.text_weak);
        if resp.dragged() { resp } else { resp.on_hover_cursor(CursorIcon::PointingHand) }
    }

    /// A row of Up next being dragged (`started` this pass): where it would go shows as a line, and
    /// let go over the list it moves there (MoveQueued); let go elsewhere (on a playlist) it was only
    /// dragged there as a song. Near the list's top or bottom edge, the list scrolls.
    #[allow(clippy::too_many_arguments)]
    fn queue_drag(&mut self, ui: &mut Ui, started: Option<usize>, list: &[TrackInfo], queued: usize, tops: (f32, f32), xs: std::ops::RangeInclusive<f32>, body: Rect) {
        let id = Id::new(QUEUE_DRAG);
        if let Some(from) = started {
            ui.ctx().data_mut(|d| d.insert_temp(id, QueueDrag { from }));
        }
        let Some(drag) = ui.ctx().data(|d| d.get_temp::<QueueDrag>(id)) else { return };
        let (down, released, pointer) = ui.input(|i| (i.pointer.primary_down(), i.pointer.any_released(), i.pointer.latest_pos()));
        let gone = drag.from >= list.len() || ui.input(|i| i.key_pressed(egui::Key::Escape));
        if gone || (!down && !released) {
            ui.ctx().data_mut(|d| d.remove::<QueueDrag>(id));
            return;
        }
        let Some(at) = pointer else { return };
        let (top, range) = if drag.from < queued { (tops.0, 0..queued) } else { (tops.1, queued..list.len()) };
        let over = body.contains(at);
        let to = range.start + drop_row(top, range.len(), at.y);
        if released {
            ui.ctx().data_mut(|d| d.remove::<QueueDrag>(id));
            if over && to != drag.from {
                self.send(Command::MoveQueued { from: drag.from, to });
                // Shown at once; the controller's new Up next follows.
                if let Some(next) = self.up_next.as_mut() {
                    let l = Arc::make_mut(next);
                    let t = l.remove(drag.from);
                    l.insert(to, t);
                }
            }
            return;
        }
        if !over {
            return;
        }
        // The line where it goes: under the row it takes the place of when moving down, else over it.
        let r = (to - range.start) as f32;
        let ly = if to > drag.from { top + (r + 1.0) * ROW } else { top + r * ROW };
        ui.painter().hline(xs, ly, Stroke::new(2.0, self.palette.accent_ink));
        // Near an edge, the list scrolls toward it.
        let clip = ui.clip_rect();
        let edge = 36.0;
        let dy = if at.y < clip.top() + edge { (clip.top() + edge - at.y) * 0.4 } else if at.y > clip.bottom() - edge { -(at.y - clip.bottom() + edge) * 0.4 } else { 0.0 };
        if dy != 0.0 {
            ui.scroll_with_delta(vec2(0.0, dy));
            ui.ctx().request_repaint();
        }
    }

    fn play_track_from_up_next(&mut self, uri: &str) {
        let Some(d) = self.deck.clone() else { return };
        if let Some(ti) = d.tracks.iter().position(|t| t.uri == uri) {
            self.send(Command::PlaySource { source: d.source.clone(), start_index: Some(ti), shuffle: d.shuffled });
        }
    }

    /// The rules card (`.rules`): True shuffle, then the three rules that shape the order (indented, dim
    /// while True shuffle is on), then Skip blocked, each a name and its switch on a 34-tall row;
    /// RESHUFFLE under it. Returns its bottom.
    pub(super) fn panel_rules(&mut self, ui: &mut Ui, body: Rect, full: bool) -> f32 {
        let p = self.palette;
        let left = body.left() + 16.0;
        let width = body.width() - 32.0;
        let mut rules = self.rules.clone();
        let truly = rules.truly_random;
        let rows: [(&str, bool, bool, u8); 5] = [
            ("True shuffle", truly, true, 0),
            ("No repeats", rules.no_repeat_until_exhausted, !truly, 1),
            ("Mix artists", rules.no_artist_repeat, !truly, 2),
            ("Rare first", rules.favour_rarely_played, !truly, 3),
            ("Skip blocked", rules.skip_blocked, true, 4),
        ];
        let font = if full { 12.0 } else { 11.5 };
        let card_top = body.top() + 4.0 + 10.0;
        let card_h = rows.len() as f32 * RULE_ROW + 2.0;
        let card = Rect::from_min_size(pos2(left, card_top), vec2(width, card_h));
        ui.painter().rect_filled(card, CornerRadius::same(super::kit::CARD_RADIUS), super::kit::card_bg(&p));
        let mut y = card.top() + 1.0;
        let mut changed: Option<(String, bool)> = None;
        for (k, (title, on, enabled, which)) in rows.into_iter().enumerate() {
            let h = RULE_ROW;
            let row = Rect::from_min_size(pos2(card.left(), y), vec2(card.width(), h));
            if k > 0 {
                ui.painter().hline((row.left() + 12.0)..=(row.right() - 12.0), row.top(), Stroke::new(1.0, p.border.gamma_multiply(0.7)));
            }
            let sub = (1..=3).contains(&which);
            let indent = if sub { if full { 26.0 } else { 20.0 } } else { 12.0 };
            let sw = Rect::from_min_size(pos2(row.right() - (if full { 10.0 } else { 8.0 }) - 36.0, row.center().y - 10.0), vec2(36.0, 20.0));
            let text_w = sw.left() - (if full { 10.0 } else { 6.0 }) - (row.left() + indent);
            let color = if enabled { p.text } else { p.text_faint };
            let tg = one_line(ui, title, regular(font), color, text_w, false);
            let th = tg.size().y;
            ui.painter().galley(pos2(row.left() + indent, row.center().y - th / 2.0), tg, color);
            if fin::switch(ui, &p, sw, Id::new(("rule", which)), on, enabled, title) {
                match which {
                    0 => rules.truly_random = !on,
                    1 => rules.no_repeat_until_exhausted = !on,
                    2 => rules.no_artist_repeat = !on,
                    3 => rules.favour_rarely_played = !on,
                    _ => rules.skip_blocked = !on,
                }
                changed = Some((title.to_owned(), !on));
            }
            y += h;
        }
        if let Some((title, now_on)) = changed {
            let before = self.rules.clone();
            self.set_rules(rules);
            self.note(format!("{title}: {}", if now_on { "on" } else { "off" }), Some(Undo::Rules(before)));
        }
        // RESHUFFLE, 12 under the card.
        let can = self.playback.track.is_some() && self.current_shuffle();
        let at = pos2(left, card.bottom() + 12.0);
        let resp = fin::text_button(ui, &p, at, Id::new("panel-reshuffle"), "Reshuffle", Some("refresh"), false, can);
        let bottom = resp.rect.bottom();
        if resp.on_hover_text("Shuffle the songs still to come again (R)").clicked() && can {
            self.reshuffle();
        }
        bottom
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lyrics_list_glides_to_the_sung_line() {
        let s = LyricScroll { from: 100.0, to: 300.0, since: 10.0, li: Some(3), shown: true };
        assert_eq!(s.at(10.0, 0.5), 100.0);
        assert_eq!(s.at(10.5, 0.5), 300.0);
        assert_eq!(s.at(11.0, 0.5), 300.0);
        let mid = s.at(10.25, 0.5);
        assert!(mid > 200.0 && mid < 300.0, "eased out: past halfway at half time, {mid}");
        assert!(s.gliding(10.2, 0.5) && !s.gliding(10.6, 0.5));
        // Stopped by the wheel: where it was, no longer on its way.
        let still = LyricScroll { from: 150.0, to: 150.0, ..s };
        assert!(!still.gliding(10.2, 0.5));
    }

    fn lines(starts: &[u32]) -> Vec<LyricLine> {
        starts.iter().map(|&s| LyricLine { start_ms: s, words: format!("at {s}") }).collect()
    }

    #[test]
    fn only_the_up_next_rows_in_view_are_drawn() {
        // 12,000 songs from y 100; the view shows 300..700.
        let view = egui::Rangef::new(300.0, 700.0);
        assert_eq!(visible_rows(100.0, 12_000, view), 4..15);
        assert_eq!(visible_rows(100.0, 3, view), 3..3, "all above the view");
        assert_eq!(visible_rows(900.0, 10, view), 0..0, "all below it");
        assert_eq!(visible_rows(650.0, 10, view), 0..3);
    }

    #[test]
    fn a_dragged_row_goes_to_the_row_under_the_pointer() {
        assert_eq!(drop_row(100.0, 10, 100.0), 0);
        assert_eq!(drop_row(100.0, 10, 179.0), 1);
        assert_eq!(drop_row(100.0, 10, 50.0), 0, "above the first: the first");
        assert_eq!(drop_row(100.0, 10, 5_000.0), 9, "below the last: the last");
        assert_eq!(drop_row(100.0, 0, 120.0), 0);
    }

    #[test]
    fn a_long_title_rests_slides_to_its_end_rests_and_fades_back() {
        // 60 points too long: 2 s still, 2 s sliding at 30 a second, 2 s still at the end.
        assert_eq!(marquee_at(0.0, 60.0), (0.0, 1.0));
        assert_eq!(marquee_at(1.9, 60.0).0, 0.0);
        assert_eq!(marquee_at(3.0, 60.0).0, 30.0);
        assert_eq!(marquee_at(4.5, 60.0), (60.0, 1.0));
        assert!(marquee_at(5.9, 60.0).1 < 0.5, "fading out before it goes back");
        assert_eq!(marquee_at(7.0, 60.0).0, 0.0, "back at its start");
        assert!(marquee_at(6.1, 60.0).1 < 1.0, "fading back in");
        // A line that fits never moves, and only a moving one asks to be drawn again at once.
        assert_eq!(marquee_at(3.0, 0.0), (0.0, 1.0));
        assert!((marquee_wait(0.5, 60.0) - 1.5).abs() < 1e-9);
        assert_eq!(marquee_wait(3.0, 60.0), 0.0);
        assert!(marquee_wait(3.0, 0.0).is_infinite());
    }

    #[test]
    fn the_cover_is_the_panel_wide_unless_the_panel_is_short() {
        // 286 wide: 254, at prip's height.
        assert_eq!(cover_side(286.0, 74.0, 900.0, 260.0), 254.0);
        // Short: smaller, so the tabs' page keeps its room; never under 80.
        assert_eq!(cover_side(286.0, 74.0, 500.0, 260.0), 148.0);
        assert_eq!(cover_side(286.0, 74.0, 300.0, 260.0), 80.0);
    }

    #[test]
    fn lyric_lines_fade_with_distance_from_the_sung_one() {
        let a: Vec<f32> = (0..8).map(|i| lyric_alpha(i, Some(4))).collect();
        assert_eq!(a, [0.3, 0.3, 0.5, 0.5, 1.0, 0.75, 0.75, 0.3]);
        assert_eq!((lyric_alpha(0, None), lyric_alpha(1, None), lyric_alpha(2, None)), (0.75, 0.75, 0.3));
    }

    #[test]
    fn the_sung_line_is_the_last_one_started() {
        let l = lines(&[1000, 5000, 9000]);
        assert_eq!(line_at(&l, 0), None);
        assert_eq!(line_at(&l, 1000), Some(0));
        assert_eq!(line_at(&l, 8999), Some(1));
        assert_eq!(line_at(&l, 60_000), Some(2));
    }

    #[test]
    fn lines_dim_with_distance_like_the_mockup() {
        let looks: Vec<LineLook> = (0..9).map(|i| line_look(i, Some(4))).collect();
        use LineLook::*;
        assert_eq!(looks, [Far, Far, Plain, Plain, Now, Next, Next, Plain, Far]);
        assert_eq!((line_look(0, None), line_look(1, None), line_look(2, None), line_look(3, None)), (Next, Next, Plain, Far));
    }
}
