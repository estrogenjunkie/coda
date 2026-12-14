//! A song's right-click menu in the Final design (`.menu.ctx`): the song on top, then Add to playlist
//! (a submenu with a search box, New playlist and every playlist, "Added" on the ones that have it),
//! Add to queue, Play next, Go to album, Go to artist, Go to playlist and Show lyrics (the playing
//! song's), Like, Block and Copy link, the ones with a shortcut showing it. In the Now playing view
//! the view's own rows follow: Pin on top and Back. The same keys work on the selected song (or the
//! playing one) without the menu.

use std::collections::HashSet;
use egui::{Align2, Color32, CornerRadius, CursorIcon, Id, Key, Modifiers, Order, Pos2, Rect, Sense, Shadow, Stroke, StrokeKind, Ui, pos2, vec2};

use super::fin;
use super::svgicon;
use super::theme::{bold, regular};
use super::tracks::{liked_color, one_line};
use super::util::spotify_web_link;
use super::CodaApp;
use crate::model::{Command, Source, TrackInfo};
use crate::text::{contains_folded, fold};

// Every menu's sizes, shared (`fin::MENU_*`): this menu and its Add to playlist submenu are drawn by
// hand, the others by `fin::menu_item`.
use super::fin::{MENU_HEAD as HEAD_H, MENU_ICON as ICON, MENU_ICON_X as ICON_X, MENU_KEY_R as KEY_R, MENU_PAD as PAD, MENU_ROW as ITEM_H, MENU_SEP as SEP_H, MENU_TEXT_X as TEXT_X, MENU_W};
/// Kept off the window's edges by this much.
const EDGE: f32 = 6.0;
/// The Add to playlist submenu: the same sizes; its search box a row and a little.
const SUB_W: f32 = MENU_W;
const SUB_PAD: f32 = PAD;
const SUB_ITEM_H: f32 = ITEM_H;
const SUB_SEP_H: f32 = SEP_H;
const FIND_H: f32 = 26.0;
/// The submenu's list shows this many playlists before it scrolls.
const SUB_ROWS: usize = 7;

/// An open song menu.
pub(super) struct SongMenu {
    track: TrackInfo,
    /// Every song it acts on (more than one: the picked songs of a list).
    tracks: Vec<TrackInfo>,
    at: Pos2,
    /// The list it was opened in (for "Remove from this playlist").
    from: Option<Source>,
    /// The Add to playlist submenu is open, and what is typed in its search box.
    sub: bool,
    find: String,
    /// The playlists (uris) known to hold every song it acts on, once the controller has answered
    /// ([`crate::model::Command::HeldBy`]): marked Added in the submenu.
    held: Option<HashSet<String>>,
    /// Passes drawn: the click that opened it must not close it.
    passes: u32,
    /// How far its rows are scrolled, when the window is too short for all of them.
    scroll: f32,
    /// The button it was opened from (the Now playing card's ··· or +): it stays beside it as the
    /// window is resized.
    button: Option<Id>,
}

/// What a menu row does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Item {
    AddTo,
    Queue,
    PlayNext,
    Album,
    Artist,
    Lyrics,
    Like,
    Block,
    Link,
    RemoveHere,
    /// YouTube sound: pick another video for the song.
    WrongSong,
    /// The playing song: the list it plays from (its playlist, album, artist, Liked Songs or mix).
    Source,
    /// The Now playing view: keep the window over every other window, or not.
    Pin,
    /// The Now playing view: back to the full window.
    Back,
    Sep,
}

impl CodaApp {
    /// Opens the menu for `track` at `at` (the pointer, usually).
    pub(super) fn open_song_menu(&mut self, track: &TrackInfo, at: Pos2, from: Option<Source>) {
        self.song_menu = Some(SongMenu { track: track.clone(), tracks: vec![track.clone()], at, from, sub: false, find: String::new(), held: None, passes: 0, scroll: 0.0, button: None });
        self.ask_held();
    }

    /// Marks the open menu as opened from `button`: [`keep_song_menu_at`](Self::keep_song_menu_at)
    /// keeps it beside it.
    pub(super) fn song_menu_from(&mut self, button: Id) {
        if let Some(m) = self.song_menu.as_mut() {
            m.button = Some(button);
        }
    }

    /// The open menu, if opened from `button`, goes on opening at `at` (the button's place this pass):
    /// a resized window moves the button, and the menu with it.
    pub(super) fn keep_song_menu_at(&mut self, button: Id, at: Pos2) {
        if let Some(m) = self.song_menu.as_mut().filter(|m| m.button == Some(button)) {
            m.at = at;
        }
    }

    /// Asks which playlists hold the open menu's songs (the answer comes as an event).
    fn ask_held(&mut self) {
        let Some(m) = &self.song_menu else { return };
        let uris: Vec<String> = m.tracks.iter().filter(|t| !t.is_local).map(|t| t.uri.clone()).collect();
        if !uris.is_empty() {
            self.send(Command::HeldBy(uris));
        }
    }

    /// The controller's answer: which playlists hold `uris`. Kept if the menu still acts on those songs.
    pub(super) fn held_came(&mut self, uris: Vec<String>, playlists: Vec<String>) {
        if let Some(m) = self.song_menu.as_mut()
            && m.tracks.iter().filter(|t| !t.is_local).map(|t| t.uri.as_str()).eq(uris.iter().map(String::as_str))
        {
            m.held = Some(playlists.into_iter().collect());
        }
    }

    /// The menu for `track` with its playlists (Add to playlist) already open: the Now playing card's +.
    pub(super) fn open_add_to(&mut self, track: &TrackInfo, at: Pos2, from: Option<Source>) {
        self.open_song_menu(track, at, from);
        if let Some(m) = self.song_menu.as_mut() {
            m.sub = true;
        }
    }

    /// Opens the menu for several songs (the picked ones).
    pub(super) fn open_songs_menu(&mut self, tracks: Vec<TrackInfo>, at: Pos2, from: Option<Source>) {
        let Some(first) = tracks.first().cloned() else { return };
        self.song_menu = Some(SongMenu { track: first, tracks, at, from, sub: false, find: String::new(), held: None, passes: 0, scroll: 0.0, button: None });
        self.ask_held();
    }

    /// A picture of the menu (a self-shot): the playing song's, with Add to playlist open.
    pub(super) fn shot_song_menu(&mut self, at: Pos2) {
        if self.song_menu.is_none()
            && let Some(t) = self.playback.track.clone()
        {
            self.song_menu = Some(SongMenu { track: t.clone(), tracks: vec![t], at, from: None, sub: true, find: String::new(), held: None, passes: 0, scroll: 0.0, button: None });
        }
    }

    /// The menu's rows for this song.
    fn menu_items(&self, m: &SongMenu) -> Vec<Item> {
        let removable = match &m.from {
            Some(Source::Playlist(uri)) => self.playlist(uri).is_some_and(|pl| pl.editable),
            _ => false,
        };
        let shape = MenuShape {
            many: m.tracks.len() > 1,
            current: self.playback.track.as_ref().is_some_and(|c| c.uri == m.track.uri),
            removable,
            wrong_song: self.sound_source() == crate::config::SoundSource::YouTube && likeable(&m.track),
            stage: self.stage.open,
        };
        menu_rows(shape)
    }

    /// Draws the open menu (once a pass, over everything) and does what was picked.
    pub(super) fn song_menu_ui(&mut self, ctx: &egui::Context) {
        let Some(mut m) = self.song_menu.take() else { return };
        let p = self.palette;
        m.passes += 1;
        let items = self.menu_items(&m);
        let h = menu_height(&items);
        let screen = ctx.content_rect();
        // Always inside the window, worked out again each pass (the window may be resized): scrolled
        // when the window is too short for all of it.
        let menu = place(m.at, h, screen);
        let most = (h - menu.height()).max(0.0);
        if ctx.input(|i| i.pointer.hover_pos()).is_some_and(|at| menu.contains(at)) {
            m.scroll -= ctx.input(|i| i.smooth_scroll_delta.y);
        }
        m.scroll = m.scroll.clamp(0.0, most);
        let top = menu.top() - m.scroll;
        let can_go = self.playing_source().is_some();
        let pinned = self.prefs.stage_on_top;
        // Several songs: liked (blocked) when all of them are.
        let liked = m.tracks.iter().filter(|t| likeable(t)).all(|t| self.liked.contains(&t.uri));
        let blocked = m.tracks.iter().all(|t| self.blocked.contains(&t.uri));
        let many = m.tracks.len();
        let mut picked: Option<Item> = None;
        let mut add_to: Option<Source> = None;
        let mut new_playlist = false;
        let mut sub_rect = None;
        let mut sub_hovered = false;

        egui::Area::new(Id::new("song-menu")).order(Order::Foreground).fixed_pos(menu.min).fade_in(false).interactable(true).show(ctx, |ui| {
            let (_, bg) = ui.allocate_exact_size(menu.size(), Sense::click());
            let _ = bg;
            paint_box(ui, menu);
            // What scrolled out of the box is cut off.
            let inside = menu.shrink(1.0);
            ui.set_clip_rect(inside.intersect(ui.clip_rect()));
            // The song: cover, name, artists and album.
            let head = Rect::from_min_size(pos2(menu.left() + PAD, top + PAD), vec2(MENU_W - PAD * 2.0, HEAD_H));
            let cover = Rect::from_min_size(pos2(head.left() + 7.0, head.center().y - 13.0), vec2(26.0, 26.0));
            if !self.images.paint(ui, m.track.cover_small.as_deref(), cover, 3, p.widget_bg) {
                svgicon::paint(ui.painter(), cover.shrink(7.0), "note", p.text_weak, svgicon::STROKE);
            }
            let tx = cover.right() + 10.0;
            let tw = head.right() - 7.0 - tx;
            let (name, sub) = if many > 1 {
                (format!("{many} songs"), "Picked in this list".to_owned())
            } else {
                (m.track.name.clone(), format!("{} · {}", m.track.artist_line(), m.track.album))
            };
            let t = one_line(ui, &name, bold(11.5), p.text_strong, tw, false);
            let s = one_line(ui, &sub, regular(10.0), p.text_weak, tw, false);
            let th = t.size().y;
            let block_h = th + 1.0 + s.size().y;
            let ty = cover.center().y - block_h / 2.0;
            ui.painter().galley(pos2(tx, ty), t, p.text_strong);
            ui.painter().galley(pos2(tx, ty + th + 1.0), s, p.text_weak);
            ui.painter().hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0, p.border));

            let mut iy = head.bottom() + 4.0;
            for item in &items {
                if *item == Item::Sep {
                    ui.painter().hline((menu.left() + PAD + fin::MENU_LINE_IN)..=(menu.right() - PAD - fin::MENU_LINE_IN), iy + SEP_H / 2.0, Stroke::new(1.0, p.border));
                    iy += SEP_H;
                    continue;
                }
                let row = Rect::from_min_size(pos2(menu.left() + PAD, iy), vec2(MENU_W - PAD * 2.0, ITEM_H));
                // Go to playlist stays, greyed, while nothing plays from a list (listening along).
                let enabled = *item != Item::Source || can_go;
                // Only its part in view takes the mouse.
                let hit = row.intersect(inside);
                let resp = ui.interact(hit, Id::new(("song-menu-item", *item as u8)), if enabled && hit.height() > 0.0 { Sense::click() } else { Sense::hover() });
                let resp = if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp.on_hover_text("Not playing from a list") };
                let open_sub = *item == Item::AddTo && m.sub;
                let hot = enabled && (resp.hovered() || open_sub);
                if hot {
                    ui.painter().rect_filled(row, CornerRadius::same(6), p.widget_hover_bg);
                }
                let (icon, label, key) = match item {
                    Item::AddTo => ("plus", "Add to playlist", ""),
                    Item::Queue => ("queue", "Add to queue", "Ctrl+Q"),
                    Item::PlayNext => ("playnext", "Play next", "Ctrl+N"),
                    Item::Album => ("album", "Go to album", ""),
                    Item::Artist => ("artist", "Go to artist", ""),
                    Item::Lyrics => ("lyrics", "Show lyrics", ""),
                    Item::Like => (if liked { "heartf" } else { "heart" }, if liked { "Unlike" } else { "Like" }, "Ctrl+S"),
                    Item::Block => ("block", if blocked { "Unblock song" } else { "Block song" }, "Ctrl+Del"),
                    Item::Link => ("link", if many > 1 { "Copy links" } else { "Copy link" }, "Ctrl+C"),
                    Item::RemoveHere => ("x", "Remove from this playlist", ""),
                    Item::WrongSong => ("refresh", "Wrong song? Pick another", ""),
                    Item::Source => ("lib", "Go to playlist", ""),
                    Item::Pin => ("pin", "Pin on top", ""),
                    Item::Back => ("chev", "Back", "Esc"),
                    Item::Sep => unreachable!(),
                };
                let icon_c = if !enabled { p.text_faint } else if hot { p.text } else { p.text_weak };
                let text_c = if !enabled { p.text_faint } else if hot { p.text_strong } else { p.text };
                let small = |x: f32| Rect::from_min_size(pos2(x, row.center().y - ICON / 2.0), vec2(ICON, ICON));
                svgicon::paint(ui.painter(), small(row.left() + ICON_X), icon, icon_c, svgicon::STROKE);
                ui.painter().text(pos2(row.left() + TEXT_X, row.center().y), Align2::LEFT_CENTER, label, regular(fin::MENU_TEXT), text_c);
                // Pin on top: a check while it is on.
                if *item == Item::Pin && pinned {
                    svgicon::paint(ui.painter(), small(row.right() - KEY_R - ICON), "check", p.accent_ink, svgicon::STROKE);
                }
                if *item == Item::AddTo {
                    svgicon::paint(ui.painter(), small(row.right() - KEY_R - ICON), "chevr", p.text_weak, svgicon::STROKE);
                    if resp.hovered() || resp.clicked() {
                        m.sub = true;
                    }
                } else {
                    if !key.is_empty() {
                        ui.painter().text(pos2(row.right() - KEY_R, row.center().y), Align2::RIGHT_CENTER, key, regular(fin::MENU_KEY), p.text_weak);
                    }
                    if resp.hovered() {
                        m.sub = false;
                    }
                    if resp.clicked() {
                        picked = Some(*item);
                    }
                }
                if *item == Item::AddTo {
                    sub_rect = Some(row);
                }
                iy += ITEM_H;
            }
        });

        // The Add to playlist submenu, beside its row (on the left when there is no room).
        if m.sub
            && let Some(row) = sub_rect
        {
            let playlists = self.sub_playlists(&m);
            let rows = playlists.len().min(SUB_ROWS);
            // Never taller than the window: its list scrolls.
            let sh = (SUB_PAD * 2.0 + 2.0 + FIND_H + 4.0 + SUB_ITEM_H + SUB_SEP_H + rows.max(1) as f32 * SUB_ITEM_H).min(screen.height() - 2.0 * EDGE);
            let right_side = menu.right() + 5.0 + SUB_W <= screen.right() - 6.0;
            let sx = if right_side { menu.right() + 5.0 } else { menu.left() - 5.0 - SUB_W };
            let sy = (row.top() - SUB_PAD - 3.0).min(screen.bottom() - 6.0 - sh).max(screen.top() + 6.0);
            let sub = Rect::from_min_size(pos2(sx, sy), vec2(SUB_W, sh));
            egui::Area::new(Id::new("song-menu-sub")).order(Order::Foreground).fixed_pos(sub.min).fade_in(false).interactable(true).show(ctx, |ui| {
                let (_, bg) = ui.allocate_exact_size(sub.size(), Sense::click());
                sub_hovered = bg.hovered() || ui.rect_contains_pointer(sub);
                paint_box(ui, sub);
                let find = Rect::from_min_size(sub.min + vec2(SUB_PAD + 2.0, SUB_PAD + 2.0), vec2(SUB_W - SUB_PAD * 2.0 - 4.0, FIND_H));
                fin::search_box(ui, &p, find, Id::new("song-menu-find"), &mut m.find, "Find playlist", "");
                let mut iy = find.bottom() + 4.0;
                let row = Rect::from_min_size(pos2(sub.left() + SUB_PAD, iy), vec2(SUB_W - SUB_PAD * 2.0, SUB_ITEM_H));
                let resp = ui.interact(row, Id::new("song-menu-new"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                if resp.hovered() {
                    ui.painter().rect_filled(row, CornerRadius::same(6), p.widget_hover_bg);
                }
                svgicon::paint(ui.painter(), Rect::from_min_size(pos2(row.left() + ICON_X, row.center().y - ICON / 2.0), vec2(ICON, ICON)), "plus", p.text_weak, svgicon::STROKE);
                ui.painter().text(pos2(row.left() + TEXT_X, row.center().y), Align2::LEFT_CENTER, "New playlist…", regular(fin::MENU_TEXT), p.text);
                if resp.clicked() {
                    new_playlist = true;
                }
                iy += SUB_ITEM_H;
                ui.painter().hline((sub.left() + SUB_PAD + fin::MENU_LINE_IN)..=(sub.right() - SUB_PAD - fin::MENU_LINE_IN), iy + SUB_SEP_H / 2.0, Stroke::new(1.0, p.border));
                iy += SUB_SEP_H;
                let list = Rect::from_min_max(pos2(sub.left() + SUB_PAD, iy), pos2(sub.right() - SUB_PAD, sub.bottom() - SUB_PAD));
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
                child.set_clip_rect(list);
                egui::ScrollArea::vertical().id_salt("song-menu-list").max_height(list.height()).auto_shrink(false).show(&mut child, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    if playlists.is_empty() {
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new("No playlists match").font(regular(fin::MENU_TEXT)).color(p.text_weak));
                    }
                    for (source, name, image, has, can) in &playlists {
                        let (r, resp) = ui.allocate_exact_size(vec2(list.width(), SUB_ITEM_H), if *can { Sense::click() } else { Sense::hover() });
                        if resp.hovered() && *can {
                            ui.painter().rect_filled(r, CornerRadius::same(6), p.widget_hover_bg);
                        }
                        // A 16 cover where the other rows have their icon; the name where their words start.
                        let pic = Rect::from_min_size(pos2(r.left() + 8.0, r.center().y - 8.0), vec2(16.0, 16.0));
                        if *source == Source::LikedSongs {
                            ui.painter().rect_filled(pic, CornerRadius::same(2), liked_color(&p));
                            svgicon::paint(ui.painter(), pic.shrink(4.0), "heartf", Color32::WHITE, svgicon::STROKE);
                        } else if !self.images.paint(ui, image.as_deref(), pic, 2, p.widget_bg) {
                            svgicon::paint(ui.painter(), pic.shrink(3.0), "note", p.text_weak, svgicon::STROKE);
                        }
                        let right = if *has { r.right() - 62.0 } else { r.right() - KEY_R };
                        let g = one_line(ui, name, regular(fin::MENU_TEXT), if *can { p.text } else { p.text_faint }, right - (r.left() + TEXT_X), false);
                        ui.painter().galley(pos2(r.left() + TEXT_X, r.center().y - g.size().y / 2.0), g, p.text);
                        if *has {
                            svgicon::paint(ui.painter(), Rect::from_min_size(pos2(r.right() - 56.0, r.center().y - ICON / 2.0), vec2(ICON, ICON)), "check", p.accent_ink, svgicon::STROKE);
                            ui.painter().text(pos2(r.right() - KEY_R, r.center().y), Align2::RIGHT_CENTER, "Added", regular(fin::MENU_KEY), p.accent_ink);
                        }
                        let resp = if *can { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp.on_hover_text("Local files can't be added to Spotify playlists") };
                        // A playlist marked Added still takes the click: the list on screen may be
                        // behind, and "Already in" asks from the playlist as Spotify has it.
                        if resp.clicked() && *can && !(*has && *source == Source::LikedSongs) {
                            add_to = Some(source.clone());
                        }
                    }
                });
            });
        }

        // Esc, or a click anywhere else, closes it.
        let (esc, pressed, pointer) = ctx.input(|i| (i.key_pressed(Key::Escape), i.pointer.any_pressed(), i.pointer.interact_pos()));
        let inside = pointer.is_some_and(|pt| menu.contains(pt)) || sub_hovered;
        let close = esc || (pressed && !inside && m.passes > 1);
        let track = m.track.clone();
        let tracks = m.tracks.clone();
        let from = m.from.clone();
        if picked.is_none() && add_to.is_none() && !new_playlist && !close {
            self.song_menu = Some(m);
        }
        if let Some(item) = picked {
            self.songs_action(item, &tracks, from.as_ref(), ctx);
        }
        let _ = track;
        if let Some(target) = add_to {
            let uris: Vec<String> = tracks.iter().filter(|t| !t.is_local).map(|t| t.uri.clone()).collect();
            match target {
                Source::LikedSongs => {
                    let new: Vec<String> = uris.into_iter().filter(|u| !self.liked.contains(u)).collect();
                    self.like_songs(new, true);
                }
                Source::Playlist(uri) if !uris.is_empty() => self.add_songs_to(uri, uris),
                _ => {}
            }
        }
        if new_playlist {
            self.new_playlist = Some(String::new());
        }
    }

    /// Liked Songs and the user's playlists for the submenu, matching its search: (source, name,
    /// picture, has the song, can take it).
    fn sub_playlists(&self, m: &SongMenu) -> Vec<(Source, String, Option<String>, bool, bool)> {
        let find = fold(m.find.trim());
        let matches = |name: &str| contains_folded(name, &find);
        // "Added" on the lists known to hold them all: the open one, those the controller found in the
        // lists it has, and Liked Songs when all are liked.
        let open = self
            .view
            .as_ref()
            .filter(|v| v.tracks.as_ref().is_some_and(|t| m.tracks.iter().all(|s| t.iter().any(|t| t.uri == s.uri))))
            .map(|v| v.source.clone());
        let any_spotify = m.tracks.iter().any(|t| !t.is_local);
        let mut out = Vec::new();
        if matches("Liked Songs") && any_spotify {
            let all_liked = m.tracks.iter().filter(|t| likeable(t)).all(|t| self.liked.contains(&t.uri));
            out.push((Source::LikedSongs, "Liked Songs".to_owned(), None, all_liked, true));
        }
        for pl in self.playlists.iter().filter(|pl| pl.editable && matches(&pl.name)) {
            let source = Source::Playlist(pl.uri.clone());
            let has = open.as_ref() == Some(&source) || m.held.as_ref().is_some_and(|h| h.contains(&pl.uri));
            out.push((source, pl.name.clone(), pl.image_url.clone(), has, any_spotify));
        }
        out
    }

    /// Likes or unlikes several songs at once (sent to Spotify in a few batches). Anything that
    /// can't be liked (local files, episodes) is skipped.
    pub(super) fn like_songs(&mut self, uris: Vec<String>, like: bool) {
        let uris: Vec<String> = uris.into_iter().filter(|u| u.starts_with("spotify:track:") && self.liked.contains(u) != like).collect();
        match uris.len() {
            0 => {}
            1 => self.like_song(&uris[0], like),
            _ => {
                self.artist_likes.stale();
                let set = std::sync::Arc::make_mut(&mut self.liked);
                for uri in &uris {
                    if like {
                        set.insert(uri.clone());
                    } else {
                        set.remove(uri);
                    }
                }
                self.send(Command::SetLikedMany { uris, liked: like });
            }
        }
    }

    /// Likes or unlikes a song (the heart, the menu, Ctrl+S).
    pub(super) fn like_song(&mut self, uri: &str, like: bool) {
        self.artist_likes.stale();
        let set = std::sync::Arc::make_mut(&mut self.liked);
        if like {
            set.insert(uri.to_owned());
        } else {
            set.remove(uri);
        }
        self.send(Command::SetLiked { uri: uri.to_owned(), liked: like });
    }

    /// What a menu row (or its shortcut) does to several songs: each the same way (liked or blocked
    /// all together; queued in their order).
    fn songs_action(&mut self, item: Item, tracks: &[TrackInfo], from: Option<&Source>, ctx: &egui::Context) {
        let [one] = tracks else {
            match item {
                Item::Queue => {
                    for t in tracks {
                        self.send(Command::Queue { track: Box::new(t.clone()), next: false });
                    }
                }
                // Each one first in line, from the last: they play in their order.
                Item::PlayNext => {
                    for t in tracks.iter().rev() {
                        self.send(Command::Queue { track: Box::new(t.clone()), next: true });
                    }
                }
                Item::Like => {
                    let like = !tracks.iter().filter(|t| likeable(t)).all(|t| self.liked.contains(&t.uri));
                    let uris = tracks.iter().filter(|t| likeable(t)).map(|t| t.uri.clone()).collect();
                    self.like_songs(uris, like);
                }
                Item::Block => {
                    let block = !tracks.iter().all(|t| self.blocked.contains(&t.uri));
                    self.set_blocked_many(tracks.iter().map(|t| t.uri.clone()).collect(), block);
                }
                Item::Link => {
                    let links: Vec<String> = tracks.iter().filter_map(|t| spotify_web_link(&t.uri)).collect();
                    if !links.is_empty() {
                        ctx.copy_text(links.join("\n"));
                        self.note(format!("{} links copied", links.len()), None);
                    }
                }
                Item::RemoveHere => {
                    if let Some(Source::Playlist(uri)) = from {
                        let uris = tracks.iter().map(|t| t.uri.clone()).collect();
                        self.send(Command::RemoveFromPlaylist { playlist_uri: uri.clone(), uris });
                    }
                }
                _ => {}
            }
            return;
        };
        self.song_action(item, one, from, ctx);
    }

    /// What a menu row (or its shortcut) does to `track`.
    fn song_action(&mut self, item: Item, track: &TrackInfo, from: Option<&Source>, ctx: &egui::Context) {
        match item {
            Item::Queue => self.send(Command::Queue { track: Box::new(track.clone()), next: false }),
            Item::PlayNext => self.send(Command::Queue { track: Box::new(track.clone()), next: true }),
            // A page to go to: out of the Now playing view, which would hide it.
            Item::Album => {
                if track.album_uri.starts_with("spotify:album:") {
                    self.close_stage(ctx);
                    self.open_source(Source::Album(track.album_uri.clone()), false);
                }
            }
            Item::Artist => {
                if let Some(a) = track.artists.iter().find(|a| a.uri.starts_with("spotify:artist:")) {
                    self.close_stage(ctx);
                    self.open_source(Source::Artist(a.uri.clone()), false);
                }
            }
            // In the Now playing view, its own lyrics come back.
            Item::Lyrics if self.stage.open => self.stage.lyrics_off = false,
            Item::Lyrics => {
                self.frame.panel_tab = super::panel::Tab::Lyrics;
                let w = ctx.content_rect().width();
                if self.frame_layout(w).panel_w <= 0.0 {
                    self.toggle_side_panel(w);
                }
            }
            Item::Like => {
                let liked = self.liked.contains(&track.uri);
                self.like_song(&track.uri, !liked);
            }
            Item::Block => {
                let blocked = self.blocked.contains(&track.uri);
                self.set_blocked(track.uri.clone(), !blocked);
            }
            Item::Link => {
                if let Some(link) = spotify_web_link(&track.uri) {
                    ctx.copy_text(link);
                    self.note("Link copied", None);
                }
            }
            Item::RemoveHere => {
                if let Some(Source::Playlist(uri)) = from {
                    self.send(Command::RemoveFromPlaylist { playlist_uri: uri.clone(), uris: vec![track.uri.clone()] });
                }
            }
            Item::WrongSong => self.open_yt_pick(track),
            Item::Source => self.go_to_playing_source(ctx),
            Item::Pin => self.set_stage_on_top(ctx, !self.prefs.stage_on_top),
            Item::Back => self.close_stage(ctx),
            Item::AddTo | Item::Sep => {}
        }
    }

    /// The menu's shortcuts, on the selected song of the open list (else the playing song; always it
    /// in the Now playing view, which hides the list).
    pub(super) fn song_shortcuts(&mut self, ui: &Ui) {
        let Some(item) = song_key(ui) else { return };
        let on_list = !self.stage.open && matches!(self.middle_tab, super::MiddleTab::Songs | super::MiddleTab::Blocked);
        let songs = key_songs(self.view.as_ref().filter(|_| on_list), self.playback.track.as_ref());
        let from = self.view.as_ref().map(|v| v.source.clone());
        let ctx = ui.ctx().clone();
        if !songs.is_empty() {
            self.songs_action(item, &songs, from.as_ref(), &ctx);
        }
    }
}

/// How tall a menu with `items` is, all of it shown.
fn menu_height(items: &[Item]) -> f32 {
    PAD * 2.0 + HEAD_H + 4.0 + items.iter().map(|i| if *i == Item::Sep { SEP_H } else { ITEM_H }).sum::<f32>()
}

/// Where a menu `h` tall opened at `at` goes in `screen`: below and right of `at`, else above or to
/// its left, always [`EDGE`] inside the window; as tall as the window allows (its rows then scroll).
fn place(at: Pos2, h: f32, screen: Rect) -> Rect {
    let room = (screen.height() - 2.0 * EDGE).max(ITEM_H * 3.0);
    let h = h.min(room);
    let x = if at.x + MENU_W > screen.right() - EDGE { at.x - MENU_W } else { at.x };
    let y = if at.y + h > screen.bottom() - EDGE { at.y - h } else { at.y };
    let x = x.min(screen.right() - EDGE - MENU_W).max(screen.left() + EDGE);
    let y = y.min(screen.bottom() - EDGE - h).max(screen.top() + EDGE);
    Rect::from_min_size(pos2(x, y), vec2(MENU_W, h))
}

/// The Now playing view's own rows, after a song's.
const STAGE_ITEMS: [Item; 3] = [Item::Sep, Item::Pin, Item::Back];

/// What decides a song menu's rows.
#[derive(Clone, Copy, Default)]
struct MenuShape {
    /// Several songs (the picked ones of a list).
    many: bool,
    /// The song playing now: Go to playlist and Show lyrics.
    current: bool,
    /// Opened in one of the user's own playlists: Remove from this playlist.
    removable: bool,
    /// YouTube sound: Wrong song?
    wrong_song: bool,
    /// The Now playing view is open: its rows follow.
    stage: bool,
}

/// A song menu's rows.
fn menu_rows(s: MenuShape) -> Vec<Item> {
    if s.many {
        // Several songs: what can be done to all of them.
        let mut items = vec![Item::AddTo, Item::Queue, Item::PlayNext, Item::Sep, Item::Like, Item::Block, Item::Link];
        if s.removable {
            items.extend([Item::Sep, Item::RemoveHere]);
        }
        return items;
    }
    let mut items = vec![Item::AddTo, Item::Queue, Item::PlayNext, Item::Sep, Item::Album, Item::Artist];
    if s.current {
        items.extend([Item::Source, Item::Lyrics]);
    }
    items.extend([Item::Sep, Item::Like, Item::Block, Item::Link]);
    if s.wrong_song {
        items.push(Item::WrongSong);
    }
    if s.removable {
        items.extend([Item::Sep, Item::RemoveHere]);
    }
    if s.stage {
        items.extend(STAGE_ITEMS);
    }
    items
}

/// The menu row whose key was pressed: Ctrl+S, Ctrl+Q, Ctrl+N or Ctrl+Del (taken, so nothing else
/// sees them), or Ctrl+C (egui's copy). None while a text box is typed in: the keys are its own.
fn song_key(ui: &Ui) -> Option<Item> {
    if ui.ctx().text_edit_focused() {
        return None;
    }
    ui.input_mut(|i| {
        if super::keys::take(i, Modifiers::CTRL, Key::S) {
            Some(Item::Like)
        } else if super::keys::take(i, Modifiers::CTRL, Key::Q) {
            Some(Item::Queue)
        } else if super::keys::take(i, Modifiers::CTRL, Key::N) {
            Some(Item::PlayNext)
        } else if super::keys::take(i, Modifiers::CTRL, Key::Delete) {
            Some(Item::Block)
        } else if i.events.iter().any(|e| matches!(e, egui::Event::Copy)) {
            Some(Item::Link)
        } else {
            None
        }
    })
}

/// The songs a key acts on: the songs picked in the list shown (`view`, when it is on screen) if
/// it shows more than one of them, else its selected song if it shows it (not filtered out), else
/// the playing one.
fn key_songs(view: Option<&super::tracks::TrackView>, playing: Option<&TrackInfo>) -> Vec<TrackInfo> {
    if let Some(v) = view {
        let tracks = v.tracks.as_deref().map(Vec::as_slice).unwrap_or_default();
        let shown = |i: usize| v.filtered.contains(&(i as u32));
        let many: Vec<TrackInfo> = v.picked.iter().filter(|&&i| shown(i)).filter_map(|&i| tracks.get(i).cloned()).collect();
        if many.len() > 1 {
            return many;
        }
        if let Some(t) = v.selected.filter(|&i| shown(i)).and_then(|i| tracks.get(i)) {
            return vec![t.clone()];
        }
    }
    playing.cloned().into_iter().collect()
}

/// The menu's box: `--panel` with a 1 px line, round 8, and its deep shadow.
fn paint_box(ui: &Ui, rect: Rect) {
    let p = crate::ui::theme::palette(ui.ctx());
    let shadow = Shadow { offset: [0, 16], blur: 44, spread: 0, color: Color32::from_black_alpha(166) };
    ui.painter().add(shadow.as_shape(rect, CornerRadius::same(10)));
    ui.painter().rect_filled(rect, CornerRadius::same(10), p.raised_bg);
    ui.painter().rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0, p.border), StrokeKind::Inside);
}

/// A song that can go in Liked Songs: a Spotify song, not a local file or an episode.
pub(super) fn likeable(t: &TrackInfo) -> bool {
    !t.is_local && t.uri.starts_with("spotify:track:")
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::ui::kit::headless::pass;
    use crate::ui::tracks::TrackView;

    fn song(id: &str) -> TrackInfo {
        TrackInfo {
            uri: format!("spotify:track:{id}"),
            name: id.into(),
            artists: Vec::new(),
            album: String::new(),
            album_uri: String::new(),
            cover_small: None,
            cover_large: None,
            duration_ms: 1000,
            playable: true,
            is_local: false,
            added_at: 0,
        }
    }

    fn press(key: Key, modifiers: Modifiers) -> Vec<egui::Event> {
        vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]
    }

    /// One pass of the song keys before the page (with a text box when `typing`, which takes the
    /// focus): the row asked for, and whether the key was left for others.
    fn keyed(ctx: &egui::Context, events: Vec<egui::Event>, typing: bool) -> (Option<Item>, bool) {
        let mut out = (None, false);
        let mut text = String::new();
        pass(ctx, events, |ui| {
            out.0 = song_key(ui);
            out.1 = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { .. })));
            if typing {
                ui.add(egui::TextEdit::singleline(&mut text).id(Id::new("typing"))).request_focus();
            }
        });
        out
    }

    #[test]
    fn go_to_playlist_is_on_the_playing_songs_menu_only() {
        let rows = |s: MenuShape| menu_rows(s);
        assert!(rows(MenuShape { current: true, ..Default::default() }).contains(&Item::Source));
        assert!(!rows(MenuShape::default()).contains(&Item::Source), "another song: where the music plays from isn't its");
        assert!(!rows(MenuShape { many: true, current: true, ..Default::default() }).contains(&Item::Source));
        // In the Now playing view: Pin on top and Back close the menu, after a line.
        let stage = rows(MenuShape { current: true, stage: true, ..Default::default() });
        assert_eq!(stage[stage.len() - 3..], [Item::Sep, Item::Pin, Item::Back]);
        assert!(!rows(MenuShape { current: true, ..Default::default() }).contains(&Item::Pin));
    }

    #[test]
    fn the_compact_menu_fits_a_small_now_playing_window() {
        // The Now playing menu of a playing song in your own playlist: 13 rows, 4 lines, the song on top.
        let items = menu_rows(MenuShape { current: true, removable: true, stage: true, ..Default::default() });
        assert_eq!(menu_height(&items), 375.0);
        // 768 x 480 at the interface size of 1.1 is 698 x 436 points: opened over the card's ···, it
        // goes up from there, all of it shown, from the window's top edge when that is too little room.
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(698.0, 436.0));
        let at = pos2(210.0, 300.0);
        let r = place(at, 375.0, screen);
        assert_eq!((r.height(), r.top(), r.left()), (375.0, EDGE, 210.0));
        // A taller window: right above the button.
        let tall = Rect::from_min_size(Pos2::ZERO, vec2(698.0, 700.0));
        assert_eq!(place(pos2(210.0, 560.0), 375.0, tall).bottom(), 560.0);
        // Made shorter: still inside, as tall as the window allows (its rows scroll).
        let short = Rect::from_min_size(Pos2::ZERO, vec2(698.0, 300.0));
        let r = place(at, 375.0, short);
        assert!(short.shrink(EDGE - 0.01).contains_rect(r), "{r:?}");
        assert_eq!(r.height(), 300.0 - 2.0 * EDGE);
        // Narrowed past the button: moved in from the right edge.
        let narrow = Rect::from_min_size(Pos2::ZERO, vec2(300.0, 436.0));
        assert!(place(pos2(290.0, 300.0), 375.0, narrow).right() <= 300.0 - EDGE);
    }

    fn uris(songs: Vec<TrackInfo>) -> Vec<String> {
        songs.into_iter().map(|t| t.uri).collect()
    }

    #[test]
    fn ctrl_n_and_ctrl_q_queue_the_selected_song_and_nothing_quits() {
        let ctx = egui::Context::default();
        // Ctrl as Windows sends it (Ctrl and Command).
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        assert_eq!(keyed(&ctx, press(Key::N, ctrl), false), (Some(Item::PlayNext), false));
        assert_eq!(keyed(&ctx, press(Key::Q, ctrl), false), (Some(Item::Queue), false));
        assert_eq!(keyed(&ctx, press(Key::S, ctrl), false), (Some(Item::Like), false));
        assert_eq!(keyed(&ctx, press(Key::Delete, ctrl), false), (Some(Item::Block), false));
        // The old keys do nothing now, nor do the same with Shift or Alt too (AMD's and Discord's
        // keys, AltGr).
        for (key, held) in [
            (Key::E, ctrl),
            (Key::E, Modifiers { shift: true, ..ctrl }),
            (Key::A, Modifiers::ALT),
            (Key::R, Modifiers::ALT),
            (Key::N, Modifiers { shift: true, ..ctrl }),
            (Key::Q, Modifiers { alt: true, ..ctrl }),
            (Key::S, Modifiers { shift: true, ..ctrl }),
            (Key::N, Modifiers::NONE),
        ] {
            assert_eq!(keyed(&ctx, press(key, held), false), (None, true), "{key:?} with {held:?}");
        }
        // While a text box is typed in, the keys are its own.
        keyed(&ctx, Vec::new(), true);
        for key in [Key::N, Key::Q, Key::S, Key::Delete] {
            assert_eq!(keyed(&ctx, press(key, ctrl), true), (None, true), "{key:?} while typing");
        }
    }

    #[test]
    fn the_keys_act_on_the_picked_or_selected_song_else_the_playing_one() {
        let mut v = TrackView::new(Source::LikedSongs);
        v.set_tracks(Arc::new(vec![song("a"), song("b"), song("c")]));
        let playing = song("x");
        v.selected = Some(1);
        assert_eq!(uris(key_songs(Some(&v), Some(&playing))), ["spotify:track:b"]);
        // Several picked: all of them, in their order; one picked: the selected one.
        v.picked = [2, 0].into_iter().collect();
        assert_eq!(uris(key_songs(Some(&v), Some(&playing))), ["spotify:track:a", "spotify:track:c"]);
        v.picked = [2].into_iter().collect();
        assert_eq!(uris(key_songs(Some(&v), None)), ["spotify:track:b"]);
        // Filtered out: as if not there.
        v.picked = [0, 1].into_iter().collect();
        v.filtered = vec![0, 2];
        assert_eq!(uris(key_songs(Some(&v), Some(&playing))), ["spotify:track:x"]);
        // No list on screen, or nothing selected in it: the playing song, else none.
        assert_eq!(uris(key_songs(None, Some(&playing))), ["spotify:track:x"]);
        let empty = TrackView::new(Source::LikedSongs);
        assert_eq!(uris(key_songs(Some(&empty), Some(&playing))), ["spotify:track:x"]);
        assert!(key_songs(Some(&empty), None).is_empty() && key_songs(None, None).is_empty());
    }
}
