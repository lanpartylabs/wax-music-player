//! The queue: the songs that play one after another. It keeps the list they came from, in that list's own order, and
//! the order they play in, which is the list's own or one that shuffle dealt from it.
//!
//! Enter plays from the list on screen, in a random order while the shuffle button (`x`) is on. A page's Play button
//! plays it from the top and turns shuffle off; its Shuffle button turns shuffle on and plays it shuffled. Random album
//! (`r`, over the albums) plays the albums shown in a random order, each one through. Turning shuffle on or off deals
//! afresh what follows the song playing.

use super::*;
use crate::history;
use crate::shuffle::{self, Mode};

#[derive(Default)]
pub(super) struct Queue {
    /// Which list the songs came from, as shuffle keeps its rounds: "library?jazz||||", "playlist/3?||||", "album/…".
    list: String,
    /// The list's songs in the order it shows them: what shuffle deals from, and what turning it off goes back to.
    source: Vec<u32>,
    /// The order they play in.
    order: Vec<u32>,
    at: usize,
    /// When the song at `at` started, in Unix milliseconds.
    started: i64,
    /// Whether it plays album by album in a random order with shuffle off: Random album's queue.
    albums: bool,
    /// What the list is, in words: "Liked Songs", an album's name, an artist's.
    title: String,
}

/// A queue known by its songs' files, to be found again in another index.
pub(super) struct Carried {
    list: String,
    source: Vec<String>,
    order: Vec<String>,
    at: usize,
    started: i64,
    albums: bool,
    title: String,
}

impl Queue {
    fn new(list: String, source: Vec<u32>) -> Self {
        Queue { list, source, ..Queue::default() }
    }

    pub(super) fn carry(&self, lib: &Library) -> Carried {
        let paths = |songs: &[u32]| songs.iter().map(|&id| lib.tracks[id as usize].path.clone()).collect();
        let (list, at, started, albums, title) = (self.list.clone(), self.at, self.started, self.albums, self.title.clone());
        Carried { list, source: paths(&self.source), order: paths(&self.order), at, started, albums, title }
    }
}

impl Queue {
    /// The songs in the order they play.
    pub(super) fn order(&self) -> &[u32] {
        &self.order
    }

    /// Where the song playing is in [`Self::order`], or would be.
    pub(super) fn at(&self) -> usize {
        self.at
    }

    pub(super) fn title(&self) -> &str {
        &self.title
    }

    pub(super) fn albums(&self) -> bool {
        self.albums
    }

    /// Takes the song at `index` of the order out of it, unless it is the one playing.
    pub(super) fn remove(&mut self, index: usize) {
        if index == self.at || index >= self.order.len() {
            return;
        }
        self.order.remove(index);
        if index < self.at {
            self.at -= 1;
        }
    }

    /// Leaves out the songs `gone` names from what is still to come; the song playing and those before it stay.
    pub(super) fn forget_upcoming(&mut self, gone: impl Fn(u32) -> bool) {
        let played = (self.at + 1).min(self.order.len());
        let mut upcoming = self.order.split_off(played);
        upcoming.retain(|&id| !gone(id));
        self.order.extend(upcoming);
        let playing = self.order.get(self.at).copied();
        self.source.retain(|&id| Some(id) == playing || !gone(id));
    }
}

impl Carried {
    /// The queue in `lib`: songs it does not have drop out, and the place moves with them.
    pub(super) fn find(self, lib: &Library) -> Queue {
        let place: HashMap<&str, u32> = lib.tracks.iter().enumerate().map(|(i, track)| (track.path.as_str(), i as u32)).collect();
        let source = self.source.iter().filter_map(|path| place.get(path.as_str()).copied()).collect();
        let (mut order, mut at) = (Vec::with_capacity(self.order.len()), 0);
        for (i, path) in self.order.iter().enumerate() {
            if let Some(&id) = place.get(path.as_str()) {
                at += usize::from(i < self.at);
                order.push(id);
            }
        }
        Queue { list: self.list, source, order, at, started: self.started, albums: self.albums, title: self.title }
    }
}

impl App {
    /// The list on screen, which Enter and the buttons play from: the name shuffle keeps its round by,
    /// and the songs in the order shown, but for those the collection lacks.
    fn listed(&self) -> Option<(String, Vec<u32>)> {
        let lib = &self.lib;
        if matches!(self.form(), Form::Settings | Form::Archive | Form::Queue) {
            return None;
        }
        let f = &self.filters;
        let narrowed = format!(
            "?{}|{}|{}|{}|{}",
            self.search,
            f.genre.as_deref().unwrap_or(""),
            f.kind.as_deref().unwrap_or(""),
            f.sound.map_or("", |sound| sound.label()),
            f.decade.map_or(String::new(), |decade| decade.to_string()),
        );
        let (name, songs) = if let (Form::Album, Some(detail)) = (self.form(), &self.album) {
            let album = &lib.albums[detail.album as usize];
            let release = detail.tracks.first().map_or("", |&id| lib.tracks[id as usize].mb_release.as_str());
            (format!("album/{}/{}/{release}", lib.artists[album.artist as usize], album.name), detail.tracks.clone())
        } else if let (Form::Artist, Some(page)) = (self.form(), &self.artist) {
            (format!("artist/{}", page.name), self.artist_songs(page))
        } else {
            // Albums, Artists and Songs all list the library, as far as the search and the filters let them.
            let name = match self.section {
                Section::Albums | Section::Artists | Section::Songs => "library".to_owned(),
                Section::Liked => "liked".to_owned(),
                Section::Playlist(id) => format!("playlist/{id}"),
                section => self.label(section).to_owned(),
            };
            (name + &narrowed, self.result.rows.clone())
        };
        let part = if self.rest_shown { "unfinished/" } else { "" };
        let songs = songs.into_iter().filter(|&id| !lib.tracks[id as usize].missing).collect();
        Some((format!("{part}{name}"), songs))
    }

    /// The list on screen, in words, as Up Next says where its songs come from.
    fn listed_title(&self) -> String {
        let named = match (self.form(), &self.album, &self.artist) {
            (Form::Album, Some(detail), _) => {
                let name = &self.lib.albums[detail.album as usize].name;
                return if name.is_empty() { "Unknown Album".to_owned() } else { name.clone() };
            }
            (Form::Artist, _, Some(page)) => return page.name.clone(),
            _ => self.label(self.section).to_owned(),
        };
        if self.search.is_empty() { named } else { format!("{named} matching “{}”", self.search) }
    }

    /// Plays the song at `index` of the queue's order: a song chosen in Up Next.
    pub(super) fn play_queued(&mut self, index: usize) {
        if index < self.queue.order().len() {
            self.play_at(index);
        }
    }

    /// Plays a song of what is on screen. The songs listed after it follow; with shuffle on, the list is dealt from it.
    pub(super) fn play(&mut self, track: u32) {
        if self.lib.tracks[track as usize].missing {
            self.notice = Some(("This song is not in the collection; it is listed to show the album is missing it".to_owned(), Instant::now()));
            return;
        }
        let (list, songs) = self
            .listed()
            .filter(|(_, songs)| songs.contains(&track))
            .unwrap_or_else(|| (format!("song/{}", self.lib.tracks[track as usize].path), vec![track]));
        let title = if songs.len() == 1 { self.lib.tracks[track as usize].title.clone() } else { self.listed_title() };
        self.start(Queue { title, ..Queue::new(list, songs) }, Some(track));
    }

    /// A page's Play button (`shuffled` false), which plays it from the top with shuffle off, or its Shuffle button,
    /// which turns shuffle on and plays it shuffled.
    pub(super) fn play_page(&mut self, shuffled: bool) {
        self.set_shuffle(shuffled);
        match self.listed().filter(|(_, songs)| !songs.is_empty()) {
            Some((list, songs)) => self.start(Queue { title: self.listed_title(), ..Queue::new(list, songs) }, None),
            None => self.notice = Some(("Nothing here to play".to_owned(), Instant::now())),
        }
    }

    /// Random album: the albums shown, in a random order, each played through. Shuffle goes off, so that they do.
    pub(super) fn play_random_album(&mut self) {
        let Some((list, songs)) = self.listed().filter(|(_, songs)| !songs.is_empty()) else {
            self.notice = Some(("No albums here to choose from".to_owned(), Instant::now()));
            return;
        };
        self.set_shuffle(false);
        self.start(Queue { albums: true, title: self.listed_title(), ..Queue::new(list, songs) }, None);
    }

    /// Plays `queue`, from `first` or from the top, in the order it asks for.
    fn start(&mut self, queue: Queue, first: Option<u32>) {
        self.queue = queue;
        self.playing_rest = self.rest_shown;
        let over = self.arrange(first, 0, history::now());
        self.play_at(self.queue.at);
        if over {
            self.notice = Some(("Everything here has played this round, so the shuffle begins a new one".to_owned(), Instant::now()));
        }
    }

    fn set_shuffle(&mut self, on: bool) {
        if self.settings.shuffle != on {
            self.settings.shuffle = on;
            self.settings.save();
        }
    }

    /// The shuffle button, and `x`: turns shuffle on or off. What is playing plays on, and what follows it is dealt
    /// afresh.
    pub(super) fn toggle_shuffle(&mut self) {
        let was = self.order_mode();
        self.set_shuffle(!self.settings.shuffle);
        let mut said = if self.settings.shuffle { "Shuffle on".to_owned() } else { "Shuffle off".to_owned() };
        if let Some(playing) = self.playing {
            // The songs before the place are kept for going back to, when they were dealt; a list played in its own
            // order has its earlier songs still to come.
            let kept = if was == Mode::Off { 0 } else { self.queue.at };
            if self.arrange(Some(playing), kept, self.queue.started) {
                said += "; everything here has played this round, so a new one begins";
            }
            self.fetch_next();
        }
        self.notice = Some((said, Instant::now()));
    }

    /// The order the queue plays in: its songs shuffled while shuffle is on, else its albums for Random album, else
    /// its own.
    fn order_mode(&self) -> Mode {
        match (self.settings.shuffle, self.queue.albums) {
            (true, _) => Mode::Songs,
            (false, true) => Mode::Albums,
            (false, false) => Mode::Off,
        }
    }

    /// Puts the queue in the order it plays in (see [`Self::order_mode`]), from `first` on, keeping the `kept` songs
    /// before the place for going back to. A round that has to begin anew begins at `now`: when the song playing
    /// started, or now. Returns whether one did.
    fn arrange(&mut self, first: Option<u32>, kept: usize, now: i64) -> bool {
        let mode = self.order_mode();
        let queue = &mut self.queue;
        if mode == Mode::Off {
            queue.order = queue.source.clone();
            queue.at = first.and_then(|first| queue.order.iter().position(|&id| id == first)).unwrap_or(0);
            return false;
        }
        // The queue's songs may be in the index that is not on screen.
        let lib = match &self.shelved {
            Some(other) if self.playing_rest != self.rest_shown => &other.lib,
            _ => &self.lib,
        };
        let list = format!("{}:{}", mode.word(), queue.list);
        let began = self.rounds.began(&list, now);
        let history = &self.history;
        let heard = |id: u32| history.last(&lib.tracks[id as usize]).is_some_and(|at| at >= began);
        let mut dealt = shuffle::deal(lib, mode, first, &queue.source, heard, &mut self.dice);
        let mut over = false;
        if dealt.fresh == 0 {
            let again = shuffle::deal(lib, mode, first, &queue.source, |_| false, &mut self.dice);
            if again.fresh > 0 {
                self.rounds.renew(&list, now);
                (dealt, over) = (again, true);
            }
        }
        if let Err(why) = self.rounds.save() {
            self.notice = Some((why, Instant::now()));
        }
        let mut order = queue.order[..kept.min(queue.order.len())].to_vec();
        queue.at = order.len();
        order.extend(dealt.order);
        queue.order = order;
        over
    }

    /// Plays the queue's song `at`, and has the one after it fetched meanwhile.
    fn play_at(&mut self, at: usize) {
        let Some(&track) = self.queue.order.get(at) else { return };
        let lib = match &self.shelved {
            Some(other) if self.playing_rest != self.rest_shown => &other.lib,
            _ => &self.lib,
        };
        let track_of = &lib.tracks[track as usize];
        let now = history::now();
        let complaint = self.history.played(track_of, now);
        let request = Request { path: track_of.path.clone(), size: track_of.size };
        self.queue.at = at;
        self.queue.started = now;
        self.playing = Some(track);
        self.paused = false;
        self.seek_target = None;
        self.serial = self.player.play(request);
        self.fetch_next();
        if let Some(complaint) = complaint {
            self.notice = Some((complaint, Instant::now()));
        }
    }

    /// Has the song after the one playing fetched, so that it starts without a wait.
    pub(super) fn fetch_next(&mut self) {
        let lib = match &self.shelved {
            Some(other) if self.playing_rest != self.rest_shown => &other.lib,
            _ => &self.lib,
        };
        if let Some(&next) = self.queue.order.get(self.queue.at + 1) {
            let track = &lib.tracks[next as usize];
            self.player.prefetch(Request { path: track.path.clone(), size: track.size });
        }
    }

    /// The next song of the queue (`by` 1) or the one before (-1).
    pub(super) fn skip(&mut self, by: isize) {
        if self.playing.is_some() {
            self.play_at(self.queue.at.saturating_add_signed(by));
        }
    }

    /// Reads where the player stands; a song that has ended hands over to the next.
    pub(super) fn follow_player(&mut self) {
        self.status = self.player.status();
        if self.status.serial == self.serial && self.status.state == player::State::Ended && self.playing.is_some() {
            if self.queue.at + 1 < self.queue.order.len() {
                self.play_at(self.queue.at + 1);
            } else {
                self.playing = None;
            }
        }
    }

    pub(super) fn play_song_cursor(&mut self) {
        if let Some(&track) = self.result.rows.get(self.songs.cursor) {
            self.play(track);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Queue;

    #[test]
    fn songs_put_away_leave_what_is_to_come_but_not_what_has_played_or_plays() {
        let mut queue = Queue { source: vec![1, 2, 3, 4, 5], order: vec![3, 1, 5, 2, 4], at: 1, ..Queue::default() };
        queue.forget_upcoming(|id| id % 2 == 1);
        assert_eq!(queue.order, [3, 1, 2, 4], "3 has played and 1 plays; 5 is left out");
        assert_eq!((queue.at, queue.source), (1, vec![1, 2, 4]), "the song playing stays in the list it came from");
    }

    #[test]
    fn a_song_taken_out_of_up_next_leaves_the_one_playing_where_it_is() {
        let mut queue = Queue { order: vec![10, 11, 12, 13], at: 2, ..Queue::default() };
        queue.remove(3);
        assert_eq!((queue.order(), queue.at()), (&[10, 11, 12][..], 2));
        queue.remove(0);
        assert_eq!((queue.order(), queue.at()), (&[11, 12][..], 1), "one played before it is gone, and the place moves with it");
        queue.remove(1);
        assert_eq!(queue.order(), [11, 12], "the song playing stays");
    }
}
