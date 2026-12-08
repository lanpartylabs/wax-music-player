//! Up Next: the queue, opened from the now-playing display or with `q`. It lists the songs in the order they play: those
//! played already, faintly, then the one playing, then those to come. Enter or a double click plays a song of it, and
//! Delete takes one out; its artists and albums lead to their pages, as everywhere.

use eframe::egui::{Align2, Painter, Pos2, Rect, pos2, vec2};

use super::artists;
use super::nav::{self, Place, Spot};
use super::*;
use crate::draw;
use crate::format::{clock, count, span};

pub(super) const ROW: f32 = 46.0;
const THUMB: f32 = 34.0;
/// Above the rows: the name, and where the songs come from.
const HEADER: f32 = 104.0;
/// Songs played already shown above the one playing when the page opens.
const PLAYED_SHOWN: usize = 2;

pub(super) fn rows_rect(main: Rect) -> Rect {
    Rect::from_min_max(pos2(main.left() + artists::PAD - 10.0, main.top() + HEADER), pos2(main.right() - artists::PAD + 10.0, main.bottom()))
}

impl App {
    /// The index the queue's songs are of: the one on screen, or the other while it plays from that.
    pub(super) fn queue_lib(&self) -> &Library {
        match &self.shelved {
            Some(other) if self.playing_rest != self.rest_shown => &other.lib,
            _ => &self.lib,
        }
    }

    /// Whether the queue's songs are of the index on screen, so that they can lead to pages and be acted on.
    fn queue_here(&self) -> bool {
        self.playing_rest == self.rest_shown
    }

    /// The song of the queue at `row`, when it is of the index on screen and can be acted on there.
    pub(super) fn queued_song(&self, row: usize) -> Option<u32> {
        let id = *self.queue.order().get(row)?;
        (self.queue_here() && self.lib.is_archived(id) == self.in_archive()).then_some(id)
    }

    /// Opens Up Next, unless it is open.
    pub(super) fn open_up_next(&mut self) {
        if self.place != Place::Queue {
            self.open(Place::Queue);
        }
    }

    /// Where Up Next stands when it opens: on the song playing, a few of those played above it.
    pub(super) fn up_next_start(&mut self) -> Spot {
        let at = self.queue.at();
        Spot { cursor: at, top: at.saturating_sub(PLAYED_SHOWN), scroll: 0.0 }
    }

    /// Keys on Up Next: Enter plays the song under the cursor, Delete takes it out, Left goes back.
    pub(super) fn up_next_key(&mut self, key: Key, mv: Option<Move>) {
        let len = self.queue.order().len();
        match (key, mv) {
            (Key::Enter, _) => self.play_queued(self.up_next.cursor),
            (Key::Delete, _) => {
                self.queue.remove(self.up_next.cursor);
                self.up_next.set(self.up_next.cursor, self.queue.order().len());
                self.fetch_next();
            }
            (_, Some(Move::Left)) => self.leave_page(),
            (_, Some(mv)) => {
                self.up_next.go(mv, len);
            }
            _ => {}
        }
    }

    /// The row at `pos`, if one is there.
    pub(super) fn up_next_row_at(&self, pos: Pos2, main: Rect) -> Option<usize> {
        if self.playing.is_none() {
            return None;
        }
        self.up_next.hit(rows_rect(main), ROW, pos, self.queue.order().len())
    }

    /// A press on a row moves the cursor there.
    pub(super) fn up_next_press(&mut self, pos: Pos2, main: Rect) {
        if let Some(row) = self.up_next_row_at(pos, main) {
            self.up_next.set(row, self.queue.order().len());
        }
    }

    /// What is still to come: how many songs, how long, how large.
    pub(super) fn to_come(&self) -> (usize, u64, u64) {
        if self.playing.is_none() {
            return (0, 0, 0);
        }
        let lib = self.queue_lib();
        let order = self.queue.order();
        order.get(self.queue.at() + 1..).unwrap_or_default().iter().fold((0, 0, 0), |(n, ms, bytes), &id| {
            let track = &lib.tracks[id as usize];
            (n + 1, ms + u64::from(track.dur_ms), bytes + track.size)
        })
    }
}

pub(super) fn paint(app: &mut App, p: &Painter, main: Rect) {
    let p = &p.with_clip_rect(main);
    let (left, width) = (main.left() + artists::PAD, main.width() - 2.0 * artists::PAD);
    draw::text(p, pos2(left, main.top() + buttons::NAME), Align2::LEFT_TOP, width, "Up Next", &app.fonts.big, theme::TEXT);
    let rows = rows_rect(main);
    if app.playing.is_none() {
        let empty = "Nothing is playing. Play a song, an album or a playlist, and what comes after it shows here.";
        draw::text(p, pos2(left, main.top() + buttons::FACTS), Align2::LEFT_TOP, width, empty, &app.fonts.body, theme::MUTED);
        return;
    }
    // Where the songs come from, and how they are put in order.
    let how = if app.settings.shuffle {
        ", shuffled"
    } else if app.queue.albums() {
        ", a random album at a time"
    } else {
        ""
    };
    let (n, ms, _) = app.to_come();
    let to_come = match n {
        0 => "nothing after this song".to_owned(),
        1 => format!("1 song to come  ·  {}", span(ms)),
        n => format!("{} songs to come  ·  {}", count(n), span(ms)),
    };
    let from = if app.queue.title().is_empty() { String::new() } else { format!("From {}{how}  ·  ", app.queue.title()) };
    draw::text(p, pos2(left, main.top() + buttons::FACTS), Align2::LEFT_TOP, width, &format!("{from}{to_come}"), &app.fonts.body, theme::MUTED);

    let focused = app.focus == Focus::Main;
    let here = app.playing_rest == app.rest_shown;
    let at = app.queue.at();
    let rows_shown: Vec<usize> = app.up_next.shown(app.queue.order().len()).collect();
    // Where each song's artist and album lead, worked out before the covers are borrowed.
    let leads: Vec<Option<(Place, Place)>> = rows_shown.iter().map(|&row| app.queued_song(row).map(|id| (app.artist_of(id), app.album_of(id)))).collect();
    let (lib, art) = match &mut app.shelved {
        Some(other) if !here => (&other.lib, &mut other.art),
        _ => (&app.lib, &mut app.art),
    };
    let (fonts, list, links, pointer) = (&app.fonts, &app.up_next, &app.links, app.pointer);
    for (&row, lead) in rows_shown.iter().zip(leads) {
        let Some(&id) = app.queue.order().get(row) else { continue };
        let track = &lib.tracks[id as usize];
        let rect = row_rect(rows, row - list.top, ROW).shrink2(vec2(0.0, 2.0));
        let selected = row == list.cursor;
        let lit = selected && focused;
        if selected {
            p.rect_filled(rect, 8.0, if lit { theme::ACCENT } else { theme::IDLE });
        } else if pointer.is_some_and(|at| rect.contains(at)) {
            p.rect_filled(rect, 8.0, theme::STRIPE);
        }
        let mid = rect.center().y;
        let (ink, soft) = match (lit, row.cmp(&at)) {
            (true, _) => (theme::ON_ACCENT, theme::ON_ACCENT),
            (false, std::cmp::Ordering::Less) => (theme::FAINT, theme::FAINT),
            (false, std::cmp::Ordering::Equal) => (theme::ACCENT, theme::MUTED),
            (false, std::cmp::Ordering::Greater) => (theme::TEXT, theme::MUTED),
        };
        // The song playing is marked; the others are numbered from it, those to come 1, 2, 3.
        let mark = pos2(rect.left() + 26.0, mid);
        if row == at {
            draw::triangle(p, mark, 10.0, ink);
        } else if row > at {
            draw::text(p, mark, Align2::CENTER_CENTER, 36.0, &(row - at).to_string(), &fonts.small, soft);
        }
        let thumb = Rect::from_center_size(pos2(rect.left() + 48.0 + THUMB / 2.0, mid), vec2(THUMB, THUMB));
        draw::cover(p, thumb, art.get(cover_id(&track.art)), 3.0);
        let text_left = thumb.right() + 14.0;
        let time = draw::text(p, pos2(rect.right() - 14.0, mid), Align2::RIGHT_CENTER, 60.0, &clock(track.dur_ms), &fonts.small, soft);
        let room = rect.right() - 14.0 - time - 24.0 - text_left;
        draw::text(p, pos2(text_left, mid - 1.0), Align2::LEFT_BOTTOM, room, &track.title, &fonts.strong, ink);
        // "Artist — Album", each leading to its page where the song is of the index on screen.
        let under = pos2(text_left, mid + 2.0);
        let artist = if track.artist.is_empty() { &track.album_artist } else { &track.artist };
        match lead {
            Some((to_artist, to_album)) if !lit => {
                let used = nav::link(p, links, pointer, under, Align2::LEFT_TOP, room * 0.5, artist, &fonts.small, soft, to_artist);
                let dash = draw::text(p, pos2(under.x + used, under.y), Align2::LEFT_TOP, room, "  —  ", &fonts.small, soft);
                let x = under.x + used + dash;
                nav::link(p, links, pointer, pos2(x, under.y), Align2::LEFT_TOP, text_left + room - x, &track.album, &fonts.small, soft, to_album);
            }
            _ => {
                draw::text(p, under, Align2::LEFT_TOP, room, &format!("{artist}  —  {}", track.album), &fonts.small, soft);
            }
        }
    }
}
