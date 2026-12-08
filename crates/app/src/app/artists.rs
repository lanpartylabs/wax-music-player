//! Artists: the list of every artist, and each artist's page.
//!
//! The list names each artist beside the cover of their latest record, with how much of theirs the library holds;
//! choosing one opens their page. The page shows their albums, newest first, then their singles and EPs, then the
//! records of others they are credited on, and plays them in that order.

use eframe::egui::{Align2, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

use super::nav::{self, Place};
use super::paint::{Shelf, Under, album_tile};
use super::*;
use crate::draw;
use crate::format::{count, span};
use crate::list::{ShelfView, Shelves};

pub(super) const ARTIST_ROW: f32 = 52.0;
const ROW_THUMB: f32 = 38.0;
/// Lines the list up with the covers of the album grid.
pub(super) const PAD: f32 = 26.0;
/// The top of an artist's page, above their records: their name, what the library holds of theirs, Play and Shuffle.
pub(super) const PAGE_HEADER: f32 = buttons::HEADER;
const GROUPS: [&str; 3] = ["Albums", "Singles & EPs", "Appears On"];

/// An artist as the list shows them.
pub(super) struct ArtistRow {
    pub id: u32,
    pub albums: u32,
    pub songs: u32,
    /// The cover of their latest record that has one; 0 for none.
    pub art: u64,
}

/// An artist's page.
pub(super) struct ArtistPage {
    pub name: String,
    /// Their albums; their singles and EPs; records of others they are credited on. Each newest first.
    pub groups: [Vec<u32>; 3],
    pub view: ShelfView,
    /// Songs of theirs held, how long those play, and the room their files take.
    pub songs: usize,
    pub ms: u64,
    pub bytes: u64,
    /// Where the page was laid out at the last frame, for the keys to move by.
    pub area: Rect,
}

impl ArtistPage {
    pub fn len(&self) -> usize {
        self.groups.iter().map(Vec::len).sum()
    }

    /// The record at a place in the page, counting through the groups in turn.
    pub fn album(&self, index: usize) -> Option<u32> {
        self.groups.iter().flatten().nth(index).copied()
    }

    /// The group a place in the page is in.
    fn group_of(&self, index: usize) -> usize {
        let mut first = 0;
        for (group, albums) in self.groups.iter().enumerate() {
            if index < first + albums.len() {
                return group;
            }
            first += albums.len();
        }
        GROUPS.len() - 1
    }

    pub fn shelves(&self, area: Rect, tile: f32) -> Shelves {
        Shelves::new(area, tile, PAGE_HEADER, &self.groups.each_ref().map(Vec::len))
    }
}

/// The list's rows, inset to line up with the grids.
/// An artist's id in `lib`, by their name as written, else as written in other capitals.
pub(super) fn artist_id(lib: &Library, name: &str) -> Option<u32> {
    let found = lib.artists.iter().position(|a| a == name).or_else(|| lib.artists.iter().position(|a| a.eq_ignore_ascii_case(name)));
    found.map(|i| i as u32)
}

pub(super) fn index_rows(main: Rect) -> Rect {
    Rect::from_min_max(pos2(main.left() + PAD - 10.0, main.top() + 10.0), pos2(main.right() - PAD + 10.0, main.bottom()))
}

impl App {
    /// The artist list: every artist the search and the filters leave, each with the cover of their latest record
    /// and what the library holds of theirs.
    pub(super) fn artist_rows(&self) -> Vec<ArtistRow> {
        let mut rows: Vec<ArtistRow> = self.result.artists.iter().map(|facet| ArtistRow { id: facet.id, albums: 0, songs: facet.count, art: 0 }).collect();
        let at: HashMap<u32, usize> = rows.iter().enumerate().map(|(i, row)| (row.id, i)).collect();
        let mut latest = vec![0u32; rows.len()];
        for facet in &self.result.albums {
            let Some(&i) = at.get(&self.lib.albums[facet.id as usize].artist) else { continue };
            let info = &self.info[facet.id as usize];
            rows[i].albums += 1;
            if info.art != 0 && (rows[i].art == 0 || info.released >= latest[i]) {
                (rows[i].art, latest[i]) = (info.art, info.released);
            }
        }
        rows
    }

    /// An artist's page, of what the index on screen holds of theirs; None when it holds nothing of theirs.
    pub(super) fn artist_page(&self, name: &str) -> Option<ArtistPage> {
        let (lib, state, archived) = (&self.lib, self.state(), self.in_archive());
        let own = artist_id(lib, name);
        let mut groups: [Vec<u32>; 3] = Default::default();
        let (mut seen, mut songs, mut ms, mut bytes) = (HashSet::new(), 0, 0, 0);
        for (i, track) in lib.tracks.iter().enumerate() {
            if track.missing || state.is_some_and(|s| s != lib.state_of[i]) || lib.is_archived(i as u32) != archived {
                continue;
            }
            let theirs = own == Some(lib.artist_of[i]);
            if !theirs && !nav::credits(&track.artist, name) {
                continue;
            }
            songs += 1;
            ms += u64::from(track.dur_ms);
            bytes += track.size;
            let album = lib.album_of[i];
            if seen.insert(album) {
                let group = match (theirs, small_release(lib, &self.info[album as usize])) {
                    (false, _) => 2,
                    (true, Some(_)) => 1,
                    (true, None) => 0,
                };
                groups[group].push(album);
            }
        }
        if songs == 0 {
            return None;
        }
        for group in &mut groups {
            group.sort_unstable_by_key(|&id| {
                let album = &self.info[id as usize];
                (album.released == 0, std::cmp::Reverse(album.released), album.rank)
            });
        }
        Some(ArtistPage { name: name.to_owned(), groups, view: ShelfView::default(), songs, ms, bytes, area: Rect::ZERO })
    }

    /// The songs of an artist's page, in the order it shows them: each of their records through, then the songs they
    /// are credited with on others'.
    pub(super) fn artist_songs(&self, page: &ArtistPage) -> Vec<u32> {
        let mut songs = Vec::with_capacity(page.songs);
        for (group, albums) in page.groups.iter().enumerate() {
            for &album in albums {
                let tracks = album_tracks(&self.lib, album, &self.keep_to());
                songs.extend(tracks.into_iter().filter(|&id| {
                    let track = &self.lib.tracks[id as usize];
                    !track.missing && (group < 2 || nav::credits(&track.artist, &page.name))
                }));
            }
        }
        songs
    }

    /// Keys on the artist list: Enter or Right opens the artist's page.
    pub(super) fn artist_index_key(&mut self, key: Key, mv: Option<Move>) {
        match (key, mv) {
            (Key::Enter, _) | (_, Some(Move::Right)) => {
                if let Some(row) = self.artist_rows.get(self.artist_list.cursor) {
                    self.open(Place::Artist(self.lib.artists[row.id as usize].clone()));
                }
            }
            (_, Some(Move::Left)) => self.focus = Focus::Sidebar,
            (_, Some(mv)) => {
                self.artist_list.go(mv, self.artist_rows.len());
            }
            _ => {}
        }
    }

    /// A press on the artist list: on a row, it is chosen, and opened when the button comes up there.
    pub(super) fn artist_index_press(&mut self, pos: Pos2, main: Rect) {
        let rows = index_rows(main);
        if let Some(row) = self.artist_list.hit(rows, ARTIST_ROW, pos, self.artist_rows.len()) {
            self.artist_list.set(row, self.artist_rows.len());
            let name = self.lib.artists[self.artist_rows[row].id as usize].clone();
            self.clicking = Some((Place::Artist(name), pos));
        }
    }

    /// Keys on an artist's page: Enter opens the record under the cursor; Left from the first column goes back.
    pub(super) fn artist_page_key(&mut self, key: Key, mv: Option<Move>) {
        let tile = self.settings.cover;
        let Some(page) = &mut self.artist else { return };
        match (key, mv) {
            (Key::Enter, _) => {
                if let Some(album) = page.album(page.view.cursor) {
                    self.open(Place::Album(self.album_key(album)));
                }
            }
            (_, Some(mv)) => {
                let shelves = page.shelves(page.area, tile);
                if page.view.go(&shelves, mv) {
                    self.go_back();
                }
            }
            _ => {}
        }
    }

    /// The record under `pos` on an artist's page.
    pub(super) fn artist_page_hit(&self, pos: Pos2, main: Rect) -> Option<usize> {
        let page = self.artist.as_ref()?;
        page.shelves(main, self.settings.cover).hit(pos, page.view.scroll)
    }

    /// A press on an artist's page: on a record, it is chosen, and opened when the button comes up there.
    pub(super) fn artist_page_press(&mut self, pos: Pos2, main: Rect) {
        let Some(index) = self.artist_page_hit(pos, main) else { return };
        let Some(page) = &mut self.artist else { return };
        page.view.set(index, page.len());
        if let Some(album) = page.album(index) {
            self.clicking = Some((Place::Album(self.album_key(album)), pos));
        }
    }

    /// The songs of the record under `pos` on an artist's page.
    pub(super) fn artist_page_songs_at(&self, pos: Pos2, main: Rect) -> Vec<u32> {
        let page = self.artist.as_ref();
        let album = self.artist_page_hit(pos, main).and_then(|index| page?.album(index));
        album.map_or_else(Vec::new, |album| self.held_tracks(album))
    }
}

/// The artist list.
pub(super) fn paint_index(app: &mut App, p: &Painter, main: Rect) {
    let rows = index_rows(main);
    let p = &p.with_clip_rect(main);
    let focused = app.focus == Focus::Main;
    if app.artist_rows.is_empty() {
        let empty = app.empty_words("No artists");
        draw::text(p, main.center(), Align2::CENTER_CENTER, main.width(), empty, &app.fonts.body, theme::FAINT);
        return;
    }
    let App { lib, art, fonts, artist_rows, artist_list, pointer, .. } = app;
    for row in artist_list.shown(artist_rows.len()) {
        let artist = &artist_rows[row];
        let rect = row_rect(rows, row - artist_list.top, ARTIST_ROW).shrink2(vec2(0.0, 2.0));
        let selected = row == artist_list.cursor;
        let lit = selected && focused;
        if selected {
            p.rect_filled(rect, 8.0, if lit { theme::ACCENT } else { theme::IDLE });
        } else if pointer.is_some_and(|at| rect.contains(at)) {
            p.rect_filled(rect, 8.0, theme::STRIPE);
        }
        let mid = rect.center().y;
        let thumb = Rect::from_center_size(pos2(rect.left() + 10.0 + ROW_THUMB / 2.0, mid), vec2(ROW_THUMB, ROW_THUMB));
        draw::cover(p, thumb, art.get(artist.art), 4.0);
        let left = thumb.right() + 14.0;
        let width = rect.right() - 16.0 - left;
        let (ink, soft) = if lit { (theme::ON_ACCENT, theme::ON_ACCENT) } else { (theme::TEXT, theme::MUTED) };
        draw::text(p, pos2(left, mid - 1.0), Align2::LEFT_BOTTOM, width, artist_name(lib, artist.id), &fonts.strong, ink);
        let records = if artist.albums == 1 { "1 record".to_owned() } else { format!("{} records", count(artist.albums as usize)) };
        let songs = if artist.songs == 1 { "1 song".to_owned() } else { format!("{} songs", count(artist.songs as usize)) };
        draw::text(p, pos2(left, mid + 2.0), Align2::LEFT_TOP, width, &format!("{records}  ·  {songs}"), &fonts.small, soft);
    }
}

/// An artist's page.
pub(super) fn paint_page(app: &mut App, p: &Painter, main: Rect) {
    let p = &p.with_clip_rect(main);
    let focused = app.focus == Focus::Main;
    let playing = app.playing_here();
    let liked: &[bool] = &[];
    let App { lib, info, art, fonts, artist, settings, pointer, links, .. } = app;
    let Some(page) = artist.as_ref() else { return };
    let shelves = page.shelves(main, settings.cover);
    let scroll = page.view.scroll;

    let (left, width) = (main.left() + PAD, main.width() - 2.0 * PAD);
    let top = main.top() - scroll;
    let name = if page.name.is_empty() { "Unknown Artist" } else { &page.name };
    draw::text(p, pos2(left, top + buttons::NAME), Align2::LEFT_TOP, width, name, &fonts.big, theme::TEXT);
    let mut facts = Vec::new();
    for (group, albums) in page.groups.iter().enumerate() {
        let n = albums.len();
        match group {
            _ if n == 0 => {}
            0 => facts.push(if n == 1 { "1 album".to_owned() } else { format!("{} albums", count(n)) }),
            1 => facts.push(if n == 1 { "1 single or EP".to_owned() } else { format!("{} singles and EPs", count(n)) }),
            _ => facts.push(format!("on {} other {}", count(n), if n == 1 { "record" } else { "records" })),
        }
    }
    facts.push(if page.songs == 1 { "1 song".to_owned() } else { format!("{} songs", count(page.songs)) });
    facts.push(span(page.ms));
    draw::text(p, pos2(left, top + buttons::FACTS), Align2::LEFT_TOP, width, &facts.join("  ·  "), &fonts.body, theme::MUTED);

    for (group, title) in GROUPS.iter().enumerate() {
        if let Some(head) = shelves.heading(group, scroll) {
            draw::text(p, pos2(head.left(), head.bottom() - 12.0), Align2::LEFT_BOTTOM, head.width(), title, &fonts.heading, theme::TEXT);
        }
    }
    let mut shelf = Shelf { lib, info, art, fonts, playing, tile: shelves.tile(), liked, pointer: *pointer, empty: "", links };
    for index in shelves.shown(scroll) {
        let Some(album) = page.album(index) else { continue };
        let cover = shelves.cover(index, scroll);
        let ring = (index == page.view.cursor).then_some(if focused { theme::ACCENT } else { theme::IDLE });
        let under = if page.group_of(index) == 2 { Under::Artist } else { Under::Year };
        album_tile(p, &mut shelf, cover, album as usize, ring, under);
    }
}

/// A ring around a cover: the cursor's.
pub(super) fn ring(p: &Painter, cover: Rect, color: eframe::egui::Color32) {
    p.rect_stroke(cover.expand(5.0), 9.0, Stroke::new(3.0, color), StrokeKind::Inside);
}
