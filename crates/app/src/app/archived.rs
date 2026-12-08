//! The Archive section: the artists and albums put out of the way, the latest first, each with Restore beside it.
//!
//! Putting one away takes its songs out of everything else the window lists, and out of search and shuffle, at once;
//! Restore brings them back. An artist or album opened from here shows what of theirs is in the archive.

use eframe::egui::{Align2, Painter, Pos2, Rect, pos2, vec2};

use super::artists::{self, artist_id};
use super::buttons::Button;
use super::nav::{self, AlbumKey, Place};
use super::*;
use crate::archive::{self as kept, Entry};
use crate::draw;
use crate::format::count;

pub(super) const ROW: f32 = 56.0;
const THUMB: f32 = 40.0;
/// Above the rows: the name, and what is in it.
const HEADER: f32 = 104.0;
const RESTORE: (f32, f32) = (96.0, 30.0);

/// Something in the archive as its row shows it.
pub(super) struct ArchiveRow {
    pub entry: Entry,
    title: String,
    about: String,
    art: u64,
}

impl ArchiveRow {
    /// The page it opens.
    fn place(&self) -> Place {
        place_of(&self.entry)
    }
}

pub(super) fn place_of(entry: &Entry) -> Place {
    match entry {
        Entry::Artist(name) => Place::Artist(name.clone()),
        Entry::Album(album) => Place::Album(AlbumKey { artist: album.artist.clone(), name: album.name.clone(), release: album.release.clone() }),
    }
}

/// What a page is of, as the archive keeps it; None for a section.
pub(super) fn entry_of(place: &Place) -> Option<Entry> {
    match place {
        Place::Artist(name) => Some(Entry::Artist(name.clone())),
        Place::Album(key) => Some(Entry::Album(kept::Album { artist: key.artist.clone(), name: key.name.clone(), release: key.release.clone() })),
        Place::Section(_) | Place::Queue => None,
    }
}

fn name_of(entry: &Entry) -> &str {
    match entry {
        Entry::Artist(name) => name,
        Entry::Album(album) => &album.name,
    }
}

fn rows_rect(main: Rect) -> Rect {
    Rect::from_min_max(pos2(main.left() + artists::PAD - 10.0, main.top() + HEADER), pos2(main.right() - artists::PAD + 10.0, main.bottom()))
}

fn restore_rect(row: Rect) -> Rect {
    Rect::from_center_size(pos2(row.right() - 14.0 - RESTORE.0 / 2.0, row.center().y), vec2(RESTORE.0, RESTORE.1))
}

impl App {
    /// Which of the songs of the index on screen are in the archive: those of an album put away, and those of an
    /// artist put away, theirs as their page counts them.
    pub(super) fn archive_flags(&self) -> Vec<bool> {
        let lib = &self.lib;
        let mut flags = vec![false; lib.len()];
        if self.archive.entries.is_empty() {
            return flags;
        }
        let (mut albums, mut own, mut names) = (HashSet::new(), HashSet::new(), Vec::new());
        for entry in &self.archive.entries {
            match (entry, place_of(entry)) {
                (_, Place::Album(key)) => albums.extend(self.find_album(&key)),
                (Entry::Artist(name), _) => {
                    own.extend(artist_id(lib, name));
                    names.push(name.as_str());
                }
                _ => {}
            }
        }
        for (i, track) in lib.tracks.iter().enumerate() {
            flags[i] = albums.contains(&lib.album_of[i])
                || own.contains(&lib.artist_of[i])
                || (!track.artist.is_empty() && names.iter().any(|name| nav::credits(&track.artist, name)));
        }
        flags
    }

    /// The archive's rows, the latest put away first.
    pub(super) fn archive_rows(&self) -> Vec<ArchiveRow> {
        let lib = &self.lib;
        let songs = |n: usize| if n == 1 { "1 song".to_owned() } else { format!("{} songs", count(n)) };
        self.archive
            .entries
            .iter()
            .rev()
            .map(|entry| {
                let (about, art) = match (entry, place_of(entry)) {
                    (Entry::Artist(name), _) => {
                        let own = artist_id(lib, name);
                        let theirs = |i: usize| !lib.tracks[i].missing && (own == Some(lib.artist_of[i]) || nav::credits(&lib.tracks[i].artist, name));
                        let found: Vec<usize> = (0..lib.len()).filter(|&i| theirs(i)).collect();
                        let records: HashSet<u32> = found.iter().map(|&i| lib.album_of[i]).collect();
                        let latest = records.iter().map(|&id| &self.info[id as usize]).filter(|info| info.art != 0).max_by_key(|info| info.released);
                        let n = records.len();
                        let records = if n == 1 { "1 record".to_owned() } else { format!("{} records", count(n)) };
                        (format!("Artist  ·  {records}  ·  {}", songs(found.len())), latest.map_or(0, |info| info.art))
                    }
                    (Entry::Album(album), Place::Album(key)) => match self.find_album(&key) {
                        Some(id) => {
                            let info = &self.info[id as usize];
                            let held = (0..lib.len()).filter(|&i| lib.album_of[i] == id && !lib.tracks[i].missing).count();
                            let year = if info.year > 0 { format!("  ·  {}", info.year) } else { String::new() };
                            (format!("Album by {}{year}  ·  {}", album.artist, songs(held)), info.art)
                        }
                        None => (format!("Album by {}  ·  not in this library", album.artist), 0),
                    },
                    _ => (String::new(), 0),
                };
                ArchiveRow { entry: entry.clone(), title: name_of(entry).to_owned(), about, art }
            })
            .collect()
    }

    /// The archive changed, or the index it is of: the songs in it leave every list, and those brought back return.
    pub(super) fn archive_changed(&mut self) {
        let flags = self.archive_flags();
        self.lib.set_archived(flags);
        self.archive_rows = self.archive_rows();
        self.archive_list.set(self.archive_list.cursor, self.archive_rows.len());
    }

    /// Puts an artist or an album in the archive. The page of it, open over a list, gives way to the list.
    pub(super) fn put_away(&mut self, entry: Entry) {
        if self.rest_shown {
            return;
        }
        if let Err(why) = self.archive.add(entry.clone()) {
            self.notice = Some((why, Instant::now()));
            return;
        }
        let before: Vec<bool> = (0..self.lib.len() as u32).map(|id| self.lib.is_archived(id)).collect();
        self.relist_keeping_place(|app| {
            app.archive_changed();
            app.likes_changed();
        });
        // What was just put away does not come up next.
        let lib = &self.lib;
        if self.playing_rest == self.rest_shown {
            self.queue.forget_upcoming(|id| lib.is_archived(id) && !before[id as usize]);
            self.fetch_next();
        }
        let lib = &self.lib;
        let hidden = (0..lib.len() as u32).filter(|&id| lib.is_archived(id) && !before[id as usize] && !lib.tracks[id as usize].missing).count();
        let songs = if hidden == 1 { "1 song".to_owned() } else { format!("{} songs", count(hidden)) };
        self.notice = Some((format!("{} is in the Archive now: {songs} put away. Restore it from there.", name_of(&entry)), Instant::now()));
    }

    /// Takes an artist or an album out of the archive, back into the library.
    pub(super) fn bring_back(&mut self, entry: &Entry) {
        if let Err(why) = self.archive.remove(entry) {
            self.notice = Some((why, Instant::now()));
            return;
        }
        self.relist_keeping_place(|app| {
            app.archive_changed();
            app.likes_changed();
        });
        self.notice = Some((format!("{} is back in the library", name_of(entry)), Instant::now()));
    }

    /// Lists everything afresh after `change`, standing where it stood; a page left empty gives way to its list.
    fn relist_keeping_place(&mut self, change: impl FnOnce(&mut App)) {
        let mark = self.bookmark();
        change(self);
        self.search_changed();
        self.reopen(mark);
    }

    /// Keys on the Archive: Enter or Right opens the artist or album under the cursor.
    pub(super) fn archive_key(&mut self, key: Key, mv: Option<Move>) {
        match (key, mv) {
            (Key::Enter, _) | (_, Some(Move::Right)) => {
                if let Some(row) = self.archive_rows.get(self.archive_list.cursor) {
                    self.open(row.place());
                }
            }
            (_, Some(Move::Left)) => self.focus = Focus::Sidebar,
            (_, Some(mv)) => {
                self.archive_list.go(mv, self.archive_rows.len());
            }
            _ => {}
        }
    }

    /// The row at `pos`, if one is there.
    pub(super) fn archive_row_at(&self, pos: Pos2, main: Rect) -> Option<usize> {
        self.archive_list.hit(rows_rect(main), ROW, pos, self.archive_rows.len())
    }

    /// A press on a row chooses it, and opens it when the button comes up there.
    pub(super) fn archive_press(&mut self, pos: Pos2, main: Rect) {
        if let Some(row) = self.archive_row_at(pos, main) {
            self.archive_list.set(row, self.archive_rows.len());
            self.clicking = Some((self.archive_rows[row].place(), pos));
        }
    }

    /// The Restore buttons of the rows shown.
    pub(super) fn restore_buttons(&self, main: Rect) -> Vec<(Button, Rect)> {
        let rows = rows_rect(main);
        let list = &self.archive_list;
        list.shown(self.archive_rows.len()).map(|row| (Button::Restore(row), restore_rect(row_rect(rows, row - list.top, ROW)))).collect()
    }

    /// The Archive's songs, as its status line counts them: those of the index on screen.
    pub(super) fn archive_totals(&self) -> (usize, u64, u64) {
        let lib = &self.lib;
        let held = (0..lib.len() as u32).filter(|&id| lib.is_archived(id) && !lib.tracks[id as usize].missing);
        held.fold((0, 0, 0), |(n, ms, bytes), id| {
            let track = &lib.tracks[id as usize];
            (n + 1, ms + u64::from(track.dur_ms), bytes + track.size)
        })
    }
}

/// Whole rows the Archive shows at once.
pub(super) fn rows_visible(main: Rect) -> usize {
    rows_in(rows_rect(main), ROW)
}

/// Where the Archive's rows are, for its scrollbar.
pub(super) fn rows_area(main: Rect) -> Rect {
    rows_rect(main)
}

pub(super) fn paint(app: &mut App, p: &Painter, main: Rect) {
    let p = &p.with_clip_rect(main);
    let (songs, _, _) = app.archive_totals();
    let focused = app.focus == Focus::Main;
    let App { fonts, art, archive_rows, archive_list: list, pointer, .. } = app;
    let (left, width) = (main.left() + artists::PAD, main.width() - 2.0 * artists::PAD);
    draw::text(p, pos2(left, main.top() + buttons::NAME), Align2::LEFT_TOP, width, "Archive", &fonts.big, theme::TEXT);
    let facts = match songs {
        0 => "Artists and albums put here leave your albums, artists, songs, search and shuffle. Their files stay as they are.".to_owned(),
        n => {
            let songs = if n == 1 { "1 song".to_owned() } else { format!("{} songs", count(n)) };
            format!("{songs}, out of your albums, artists, songs, search and shuffle until restored. Their files stay as they are.")
        }
    };
    draw::text(p, pos2(left, main.top() + buttons::FACTS), Align2::LEFT_TOP, width, &facts, &fonts.body, theme::MUTED);

    let rows = rows_rect(main);
    if archive_rows.is_empty() {
        let empty = "Nothing here yet: right-click an artist or an album, or press p on it, and choose Archive";
        draw::text(p, pos2(rows.center().x, rows.top() + 60.0), Align2::CENTER_CENTER, rows.width(), empty, &fonts.body, theme::FAINT);
        return;
    }
    for row in list.shown(archive_rows.len()) {
        let shown = &archive_rows[row];
        let rect = row_rect(rows, row - list.top, ROW).shrink2(vec2(0.0, 2.0));
        let selected = row == list.cursor;
        let lit = selected && focused;
        if selected {
            p.rect_filled(rect, 8.0, if lit { theme::ACCENT } else { theme::IDLE });
        } else if pointer.is_some_and(|at| rect.contains(at)) {
            p.rect_filled(rect, 8.0, theme::STRIPE);
        }
        let mid = rect.center().y;
        let thumb = Rect::from_center_size(pos2(rect.left() + 10.0 + THUMB / 2.0, mid), vec2(THUMB, THUMB));
        draw::cover(p, thumb, art.get(shown.art), 4.0);
        let text_left = thumb.right() + 14.0;
        let room = restore_rect(rect).left() - 16.0 - text_left;
        let (ink, soft) = if lit { (theme::ON_ACCENT, theme::ON_ACCENT) } else { (theme::TEXT, theme::MUTED) };
        draw::text(p, pos2(text_left, mid - 1.0), Align2::LEFT_BOTTOM, room, &shown.title, &fonts.strong, ink);
        draw::text(p, pos2(text_left, mid + 2.0), Align2::LEFT_TOP, room, &shown.about, &fonts.small, soft);
    }
}
