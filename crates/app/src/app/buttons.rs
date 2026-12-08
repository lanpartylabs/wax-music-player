//! The buttons of a page: Play and Shuffle on an album's page, under its cover, and at the top of an artist's page and a
//! playlist's; Random album at the right end of the toolbar over the albums; Restore on each row of the Archive.

use eframe::egui::{Align2, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

use super::*;
use crate::draw;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Button {
    Play,
    Shuffle,
    RandomAlbum,
    /// Brings the Archive's row back into the library.
    Restore(usize),
}

impl Button {
    fn label(self) -> &'static str {
        match self {
            Button::Play => "Play",
            Button::Shuffle => "Shuffle",
            Button::RandomAlbum => "Random album",
            Button::Restore(_) => "Restore",
        }
    }
}

/// Play's and Shuffle's height.
const HEIGHT: f32 = 34.0;
const WIDTH: f32 = 112.0;
const GAP: f32 = 10.0;
/// Random album's button in the toolbar: its height there, as the filters', and its width written out, or as its die
/// alone where the toolbar is too short for that.
const RANDOM: (f32, f32) = (28.0, 142.0);
/// The shortest toolbar Random album is written out in.
const RANDOM_WRITTEN: f32 = 1060.0;

/// Where things go at the top of an artist's page and a playlist's, below the top of the page: the name, a line of
/// facts, then Play and Shuffle.
pub(super) const NAME: f32 = 24.0;
pub(super) const FACTS: f32 = 66.0;
const ROW: f32 = 98.0;
/// That top, down to what the page lists.
pub(super) const HEADER: f32 = ROW + HEIGHT + 20.0;

/// Play and Shuffle side by side, from the top left `at`, as wide together as `width` or as they are.
fn pair(at: Pos2, width: f32) -> [(Button, Rect); 2] {
    let each = ((width - GAP) / 2.0).min(WIDTH);
    let play = Rect::from_min_size(at, vec2(each, HEIGHT));
    [(Button::Play, play), (Button::Shuffle, play.translate(vec2(each + GAP, 0.0)))]
}

/// Random album's place at the right end of the toolbar, written out where the toolbar has room for that.
pub(super) fn random_rect(toolbar: Rect, right_pad: f32) -> Rect {
    let width = if toolbar.width() >= RANDOM_WRITTEN { RANDOM.1 } else { RANDOM.0 };
    Rect::from_min_size(pos2(toolbar.right() - right_pad - width, toolbar.center().y - RANDOM.0 / 2.0), vec2(width, RANDOM.0))
}

/// Play and Shuffle at the top of a page whose top, as scrolled, is at `top`.
pub(super) fn header_pair(left: f32, top: f32) -> [(Button, Rect); 2] {
    pair(pos2(left, top + ROW), 2.0 * WIDTH + GAP)
}

impl App {
    /// The buttons on screen this frame and where each is.
    pub(super) fn buttons(&self, l: &Layout) -> Vec<(Button, Rect)> {
        let mut shown = Vec::new();
        if l.random.width() > 0.0 {
            shown.push((Button::RandomAlbum, l.random));
        }
        let pair = match self.form() {
            Form::Album if self.album.is_some() => {
                let cover = detail_rects(l.main).cover;
                Some(pair(pos2(cover.left(), cover.bottom() + 18.0), cover.width()))
            }
            Form::Artist => self.artist.as_ref().map(|page| header_pair(l.main.left() + artists::PAD, l.main.top() - page.view.scroll)),
            Form::Table if self.listing().is_some() => Some(header_pair(l.main.left() + LIST_PAD, l.main.top())),
            Form::Archive => {
                shown.extend(self.restore_buttons(l.main));
                None
            }
            _ => None,
        };
        shown.extend(pair.into_iter().flatten().filter(|(_, rect)| rect.intersects(l.main)));
        shown
    }

    /// The button at `pos`, if one is there.
    pub(super) fn button_at(&self, pos: Pos2, l: &Layout) -> Option<Button> {
        let content = l.main.union(l.toolbar);
        let (button, _) = self.buttons(l).into_iter().find(|(_, rect)| rect.contains(pos) && content.contains(pos))?;
        Some(button)
    }

    pub(super) fn press_button(&mut self, button: Button) {
        match button {
            Button::Play => self.play_page(false),
            Button::Shuffle => self.play_page(true),
            Button::RandomAlbum => self.play_random_album(),
            Button::Restore(row) => {
                if let Some(entry) = self.archive_rows.get(row).map(|row| row.entry.clone()) {
                    self.bring_back(&entry);
                }
            }
        }
    }
}

/// Play stands out, filled; the others are drawn in outline. Each is a little darker under the pointer.
pub(super) fn paint(app: &App, p: &Painter, l: &Layout) {
    let p = &p.with_clip_rect(l.main.union(l.toolbar));
    for (button, rect) in app.buttons(l) {
        let hot = app.pointer.is_some_and(|at| rect.contains(at));
        let round = rect.height() / 2.0;
        let ink = if button == Button::Play {
            p.rect_filled(rect, round, if hot { theme::ACCENT_DEEP } else { theme::ACCENT });
            theme::ON_ACCENT
        } else {
            p.rect_filled(rect, round, if hot { theme::IDLE } else { theme::WELL });
            p.rect_stroke(rect, round, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
            theme::TEXT
        };
        // The mark, then the word beside it, together in the middle; the mark alone where there is no room for both.
        let mark = match button {
            Button::Shuffle => 20.0,
            Button::Restore(_) => 0.0,
            _ => 14.0,
        };
        let space = if mark > 0.0 { 8.0 } else { 0.0 };
        let word = draw::width(p, button.label(), &app.fonts.strong);
        let written = rect.width() >= mark + word + 30.0;
        let whole = if written { mark + space + word } else { mark };
        let mid = pos2(rect.center().x - whole / 2.0 + mark / 2.0, rect.center().y);
        match button {
            Button::Play => draw::triangle(p, pos2(mid.x + 1.0, mid.y), 12.0, ink),
            Button::Shuffle => draw::shuffle(p, mid, 1.0, ink),
            Button::RandomAlbum => draw::die(p, mid, ink),
            Button::Restore(_) => {}
        }
        if written {
            draw::text(p, pos2(mid.x + mark / 2.0 + space, mid.y), Align2::LEFT_CENTER, word + 2.0, button.label(), &app.fonts.strong, ink);
        }
    }
}
