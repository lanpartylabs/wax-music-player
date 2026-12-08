//! Getting about: the places the window shows, the way back and forward between them, and names that lead there.
//!
//! A place is a section of the sidebar, an album's page or an artist's. Going somewhere puts the place left behind
//! on the way back, with where its cursor and view stood; going back puts the place on the way forward, as a web
//! browser does. Places are kept by what stays the same when the index is read again (an album by its artist, name
//! and release, an artist by name), so the way back survives songs being dropped and the music folder rescanned.
//!
//! Names drawn as links are noted as they are painted, each with the place it leads to. A press and a release on one,
//! with no drag between, goes there.

use std::cell::RefCell;

use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

use super::*;
use crate::draw;

/// Places kept on the way back; the oldest go first.
const KEPT: usize = 200;
/// The buttons that go back and forward, at the left of the toolbar.
const BUTTON: f32 = 28.0;
const BUTTONS_LEFT: f32 = 14.0;
/// The room the buttons take, before the filters.
pub(super) const BUTTONS: f32 = BUTTONS_LEFT + 2.0 * BUTTON + 6.0;
/// How far the pointer may move between press and release for a press on a link to count as a click.
const CLICK_SLOP: f32 = 6.0;
/// A double click whose first click went somewhere does not count on the page it arrived at.
const SETTLING: Duration = Duration::from_millis(600);

/// Somewhere the window can show.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum Place {
    Section(Section),
    Album(AlbumKey),
    /// An artist, by name as the index writes it.
    Artist(String),
    /// Up Next: the queue.
    Queue,
}

/// An album as it is found again in an index read anew: its artist, its name, and its release where the index
/// names one.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct AlbumKey {
    pub artist: String,
    pub name: String,
    pub release: String,
}

/// Where a place's cursor and view stood: a list's cursor and first row, or a grid's cursor and scroll.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(super) struct Spot {
    pub cursor: usize,
    pub top: usize,
    pub scroll: f32,
}

/// A place as the way back keeps it: the place, the section the sidebar showed, and where it stood.
#[derive(Clone, Debug)]
pub(super) struct Visit {
    place: Place,
    section: Section,
    spot: Spot,
}

/// The way back and the way forward.
#[derive(Default)]
pub(super) struct Trail {
    back: Vec<Visit>,
    ahead: Vec<Visit>,
}

impl Trail {
    /// Going somewhere new: the place left goes on the way back, and the way forward is forgotten.
    fn leave(&mut self, here: Visit) {
        self.back.push(here);
        if self.back.len() > KEPT {
            self.back.remove(0);
        }
        self.ahead.clear();
    }

    fn back(&mut self, here: Visit) -> Option<Visit> {
        let to = self.back.pop()?;
        self.ahead.push(here);
        Some(to)
    }

    fn forward(&mut self, here: Visit) -> Option<Visit> {
        let to = self.ahead.pop()?;
        self.back.push(here);
        Some(to)
    }

    pub(super) fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub(super) fn can_go_forward(&self) -> bool {
        !self.ahead.is_empty()
    }
}

/// The links painted this frame, with where each leads; input reads them in the next frame.
#[derive(Default)]
pub(super) struct Links(RefCell<Vec<(Rect, Place)>>);

impl Links {
    pub(super) fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    fn add(&self, rect: Rect, place: Place) {
        self.0.borrow_mut().push((rect, place));
    }

    /// The place the link under `pos` leads to; the one painted last where links overlap.
    pub(super) fn at(&self, pos: Pos2) -> Option<Place> {
        self.0.borrow().iter().rev().find(|(rect, _)| rect.contains(pos)).map(|(_, place)| place.clone())
    }
}

/// Draws `text` as a link to `place`: noted for clicks, and underlined while the pointer is on it. Returns the width
/// used, as [`draw::text`] does.
#[allow(clippy::too_many_arguments)]
pub(super) fn link(
    p: &Painter,
    links: &Links,
    pointer: Option<Pos2>,
    pos: Pos2,
    anchor: Align2,
    max_width: f32,
    text: &str,
    font: &FontId,
    color: Color32,
    place: Place,
) -> f32 {
    let used = draw::text(p, pos, anchor, max_width, text, font, color);
    if used <= 0.0 {
        return used;
    }
    let height = p.layout_no_wrap("Hg".to_owned(), font.clone(), color).size().y;
    let rect = anchor.anchor_size(pos, vec2(used, height)).intersect(p.clip_rect());
    if rect.is_positive() {
        if pointer.is_some_and(|at| rect.contains(at)) {
            let y = rect.bottom() - 1.5;
            p.hline(rect.left()..=rect.right(), y, Stroke::new(1.0, color));
        }
        links.add(rect, place);
    }
    used
}

/// Whether a track's credited artist names `artist`: the very name, or the name with others credited after it
/// ("Name feat. Other", "Name & Other").
pub(super) fn credits(credited: &str, artist: &str) -> bool {
    const AFTER: [&str; 10] = [" feat", " ft.", " featuring", " & ", " and ", " with ", ", ", " x ", " vs", " + "];
    if credited.eq_ignore_ascii_case(artist) {
        return true;
    }
    let (credited, artist) = (credited.to_lowercase(), artist.to_lowercase());
    !artist.is_empty() && credited.strip_prefix(artist.as_str()).is_some_and(|rest| AFTER.iter().any(|joint| rest.starts_with(joint)))
}

impl App {
    /// The back and forward buttons.
    pub(super) fn nav_buttons(toolbar: Rect) -> (Rect, Rect) {
        let mid = toolbar.center().y;
        let back = Rect::from_min_size(pos2(toolbar.left() + BUTTONS_LEFT, mid - BUTTON / 2.0), vec2(BUTTON, BUTTON));
        (back, back.translate(vec2(BUTTON + 2.0, 0.0)))
    }

    /// Goes to a place, leaving the place on screen on the way back. An album or an artist opens over the section on
    /// screen, which the sidebar goes on showing.
    pub(super) fn open(&mut self, place: Place) {
        let section = match &place {
            Place::Section(section) => *section,
            _ => self.section_under_pages(),
        };
        if place == self.place && section == self.section {
            return;
        }
        let here = self.visit();
        self.trail.leave(here);
        self.arrive(place, section, None);
    }

    /// Goes to a section in place of the one on screen, without adding a step to the way back: the arrow keys in the
    /// sidebar, stepping from section to section.
    pub(super) fn step_to(&mut self, section: Section) {
        if matches!(self.place, Place::Section(_)) {
            self.arrive(Place::Section(section), section, None);
        } else {
            self.open(Place::Section(section));
        }
    }

    pub(super) fn go_back(&mut self) {
        let here = self.visit();
        if let Some(to) = self.trail.back(here) {
            self.arrive(to.place, to.section, Some(to.spot));
        }
    }

    pub(super) fn go_forward(&mut self) {
        let here = self.visit();
        if let Some(to) = self.trail.forward(here) {
            self.arrive(to.place, to.section, Some(to.spot));
        }
    }

    /// The section an album or artist opens over: the one on screen, unless that is not of the music.
    fn section_under_pages(&self) -> Section {
        match self.section {
            Section::Settings | Section::NewPlaylist => Section::Albums,
            section => section,
        }
    }

    fn visit(&self) -> Visit {
        Visit { place: self.place.clone(), section: self.section, spot: self.spot() }
    }

    /// Whether a section is still there to go to: a playlist may have been deleted, an unfinished state emptied.
    fn still_there(&self, section: Section) -> bool {
        match section {
            Section::Playlist(id) => self.store.playlist(id).is_some(),
            Section::Rest(id) => self.settings.developer && self.rest.iter().any(|state| state.id == id),
            _ => true,
        }
    }

    /// Shows a place, over `section`, standing where `spot` says or else at its start. A place no longer there
    /// gives way to its section, and a section no longer there to the albums.
    pub(super) fn arrive(&mut self, place: Place, section: Section, spot: Option<Spot>) {
        let (place, section) = match (place, self.still_there(section)) {
            (place, true) => (place, section),
            (Place::Section(_), false) => (Place::Section(Section::Albums), Section::Albums),
            (place, false) => (place, Section::Albums),
        };
        self.actions = None;
        self.menu = None;
        self.carry = None;
        self.clicking = None;
        if self.focus == Focus::Filters {
            self.focus = Focus::Main;
        }
        self.arrived = Instant::now();
        self.switch_section(section);
        self.album = None;
        self.artist = None;
        self.place = match place {
            // An album or an artist put in the archive is found only from the Archive, and the archive's only there.
            Place::Album(key) => match self.find_album(&key).map(|id| Detail::open(&self.lib, id, &self.keep_to())) {
                Some(detail) if !detail.tracks.is_empty() => {
                    self.album = Some(detail);
                    Place::Album(key)
                }
                found => {
                    let said = match found {
                        Some(_) if self.in_archive() => format!("{} is not in the Archive any more", key.name),
                        Some(_) => format!("{} is in the Archive", key.name),
                        None => format!("{} is not in the library any more", key.name),
                    };
                    self.notice = Some((said, Instant::now()));
                    Place::Section(self.section)
                }
            },
            Place::Artist(name) => match self.artist_page(&name) {
                Some(page) => {
                    self.artist = Some(page);
                    Place::Artist(name)
                }
                None => {
                    let said = match self.in_archive() {
                        true => format!("Nothing by {name} is in the Archive"),
                        false if self.archive.holds(&Entry::Artist(name.clone())) => format!("{name} is in the Archive"),
                        false => format!("Nothing by {name} is in the library"),
                    };
                    self.notice = Some((said, Instant::now()));
                    Place::Section(self.section)
                }
            },
            place => place,
        };
        match spot {
            Some(spot) => self.set_spot(spot),
            None => self.set_spot(Spot::default()),
        }
    }

    /// Where the window is, to come back to once the index on screen has been read anew: see [`App::reopen`].
    pub(super) fn bookmark(&self) -> (Place, Spot) {
        (self.place.clone(), self.spot())
    }

    /// After the index on screen has been read anew: the place the bookmark names, found again in it and standing
    /// where it stood, over the section the sidebar now shows.
    pub(super) fn reopen(&mut self, (place, spot): (Place, Spot)) {
        let place = match place {
            Place::Section(_) => Place::Section(self.section),
            place => place,
        };
        self.arrive(place, self.section, Some(spot));
    }

    /// Where the place on screen stands.
    fn spot(&self) -> Spot {
        let list = |list: &List| Spot { cursor: list.cursor, top: list.top, scroll: 0.0 };
        match self.form() {
            Form::Grid => Spot { cursor: self.albums_grid.cursor, top: 0, scroll: self.albums_grid.scroll },
            Form::Artists => list(&self.artist_list),
            Form::Archive => list(&self.archive_list),
            Form::Queue => list(&self.up_next),
            Form::Table => list(&self.songs),
            Form::Album => self.album.as_ref().map_or_else(Spot::default, |album| list(&album.list)),
            Form::Artist => self.artist.as_ref().map_or_else(Spot::default, |page| Spot { cursor: page.view.cursor, top: 0, scroll: page.view.scroll }),
            Form::Settings => Spot { cursor: self.setting, ..Spot::default() },
        }
    }

    /// Puts the place on screen where `spot` says.
    fn set_spot(&mut self, spot: Spot) {
        let list = |list: &mut List, len: usize| {
            list.set(spot.cursor, len);
            list.top = spot.top;
        };
        match self.form() {
            Form::Grid => {
                self.albums_grid.set(spot.cursor, self.albums.len());
                self.albums_grid.scroll = spot.scroll;
            }
            Form::Artists => list(&mut self.artist_list, self.artist_rows.len()),
            Form::Archive => list(&mut self.archive_list, self.archive_rows.len()),
            Form::Queue => {
                let spot = if spot == Spot::default() { self.up_next_start() } else { spot };
                self.up_next.set(spot.cursor, self.queue.order().len());
                self.up_next.top = spot.top;
            }
            Form::Table => {
                list(&mut self.songs, self.result.rows.len());
                self.picked.clear();
                self.anchor = self.songs.cursor;
            }
            Form::Album => {
                if let Some(album) = &mut self.album {
                    if spot == Spot::default() {
                        album.go(Move::Top);
                    } else {
                        list(&mut album.list, album.lines.len());
                    }
                    album.anchor = album.list.cursor;
                }
            }
            Form::Artist => {
                if let Some(page) = &mut self.artist {
                    page.view.set(spot.cursor, page.len());
                    page.view.scroll = spot.scroll;
                }
            }
            Form::Settings => self.setting = spot.cursor,
        }
    }

    /// The album an id names, as it would be found again in an index read anew.
    pub(super) fn album_key(&self, album: u32) -> AlbumKey {
        let (lib, info) = (&self.lib, &self.info[album as usize]);
        let of = &lib.albums[album as usize];
        let release = lib.tracks.get(info.first as usize).map_or(String::new(), |track| track.mb_release.clone());
        AlbumKey { artist: lib.artists[of.artist as usize].clone(), name: of.name.clone(), release }
    }

    /// The album a key names in the index on screen: by its release where that is there, else by its artist and name.
    pub(super) fn find_album(&self, key: &AlbumKey) -> Option<u32> {
        let lib = &self.lib;
        let named = |id: &usize| lib.albums[*id].name == key.name && lib.artists[lib.albums[*id].artist as usize] == key.artist;
        let release = |id: &usize| lib.tracks.get(self.info[*id].first as usize).is_some_and(|track| track.mb_release == key.release);
        let mut found = (0..lib.albums.len()).filter(named);
        let first = found.next()?;
        Some(std::iter::once(first).chain(found).find(release).unwrap_or(first) as u32)
    }

    /// Where a track's album is.
    pub(super) fn album_of(&self, track: u32) -> Place {
        Place::Album(self.album_key(self.lib.album_of[track as usize]))
    }

    /// Where a track's artist is: the album's artist when the track credits them, so that "Name feat. Other" leads
    /// to Name; else the artist the track is credited to.
    pub(super) fn artist_of(&self, track: u32) -> Place {
        let lib = &self.lib;
        let (credited, group) = (&lib.tracks[track as usize].artist, &lib.artists[lib.artist_of[track as usize] as usize]);
        Place::Artist(if credited.is_empty() || credits(credited, group) { group.clone() } else { credited.clone() })
    }

    /// A press: on a link, it is noted, to be followed when the button comes up near where it went down.
    pub(super) fn press_link(&mut self, pos: Pos2) {
        self.clicking = self.links.at(pos).map(|place| (place, pos));
    }

    /// Every frame: the button up after a press on a link, near where it went down, goes where the link leads.
    pub(super) fn follow_click(&mut self, pos: Option<Pos2>, down: bool) {
        if down {
            return;
        }
        if let (Some((place, start)), Some(pos)) = (self.clicking.take(), pos) {
            if pos.distance(start) <= CLICK_SLOP {
                self.open(place);
            }
        }
    }

    /// Whether a double click should be let through: not when its first click went somewhere just now.
    pub(super) fn settled(&self) -> bool {
        self.arrived.elapsed() >= SETTLING
    }

    /// Whether the pointer is on something that goes somewhere when clicked.
    pub(super) fn over_link(&self) -> bool {
        self.pointer.is_some_and(|pos| self.links.at(pos).is_some())
    }
}

/// The toolbar across the top of the content: the back and forward buttons, then the filters where they show.
pub(super) fn paint_toolbar(app: &App, p: &Painter, toolbar: Rect) {
    p.rect_filled(toolbar, 0.0, theme::BG);
    p.hline(toolbar.x_range(), toolbar.bottom() - 0.5, Stroke::new(1.0, theme::LINE));
    let (back, forward) = App::nav_buttons(toolbar);
    for (rect, can, left) in [(back, app.trail.can_go_back(), true), (forward, app.trail.can_go_forward(), false)] {
        let hot = can && app.pointer.is_some_and(|at| rect.contains(at));
        if hot {
            p.rect_filled(rect, BUTTON / 2.0, theme::IDLE);
        }
        p.rect_stroke(rect, BUTTON / 2.0, Stroke::new(1.0, if can { theme::LINE } else { theme::STRIPE }), StrokeKind::Inside);
        chevron(p, rect.center(), left, if can { theme::TEXT } else { theme::FAINT });
    }
}

/// A chevron pointing left or right.
fn chevron(p: &Painter, center: Pos2, left: bool, color: Color32) {
    let dx = if left { 2.0 } else { -2.0 };
    let stroke = Stroke::new(1.8, color);
    let tip = pos2(center.x - dx, center.y);
    p.line_segment([pos2(center.x + dx, center.y - 5.0), tip], stroke);
    p.line_segment([tip, pos2(center.x + dx, center.y + 5.0)], stroke);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visit(section: Section) -> Visit {
        Visit { place: Place::Section(section), section, spot: Spot::default() }
    }

    #[test]
    fn the_way_back_and_forward_works_as_in_a_browser() {
        let mut trail = Trail::default();
        assert!(!trail.can_go_back() && !trail.can_go_forward());
        trail.leave(visit(Section::Albums));
        trail.leave(visit(Section::Artists));
        // On Songs now.
        let to = trail.back(visit(Section::Songs)).unwrap();
        assert_eq!(to.section, Section::Artists);
        assert!(trail.can_go_forward());
        let to = trail.back(to).unwrap();
        assert_eq!(to.section, Section::Albums);
        assert!(trail.back(to.clone()).is_none(), "nothing before the first place");
        let ahead = trail.forward(to).unwrap();
        assert_eq!(ahead.section, Section::Artists);
        trail.leave(ahead);
        assert!(!trail.can_go_forward(), "going somewhere new forgets the way forward");
        for _ in 0..KEPT + 10 {
            trail.leave(visit(Section::Songs));
        }
        assert_eq!(trail.back.len(), KEPT, "the oldest go first");
    }

    #[test]
    fn a_track_credits_an_artist_by_their_very_name_or_with_others_after_it() {
        assert!(credits("Juniper Static", "Juniper Static"));
        assert!(credits("juniper static", "Juniper Static"));
        assert!(credits("Juniper Static feat. Marta Quell", "Juniper Static"));
        assert!(credits("Juniper Static & Willa Fenn", "Juniper Static"));
        assert!(!credits("Juniper Statics", "Juniper Static"), "a longer name is another artist");
        assert!(!credits("Willa Fenn & Juniper Static", "Juniper Static"), "credited first is someone else");
        assert!(!credits("Anything", ""));
    }
}
