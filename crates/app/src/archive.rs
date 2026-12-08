//! The archive: artists and albums put out of the way. Their songs leave the albums, the artists, the songs, search and
//! shuffle, and wait in the Archive until they are brought back. Nothing happens to their files.
//!
//! It is kept in `archive.json` in wax's state folder, each artist by name and each album by its artist, name and
//! release, so that it holds when the index is read anew. The latest put away comes last.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Album {
    pub artist: String,
    pub name: String,
    /// The release the index names for it; empty where it names none.
    #[serde(default)]
    pub release: String,
}

/// Something in the archive.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Entry {
    /// Everything of an artist's: their albums, and the songs credited to them on others'.
    Artist(String),
    Album(Album),
}

pub struct Archive {
    file: PathBuf,
    pub entries: Vec<Entry>,
}

impl Archive {
    pub fn load() -> Self {
        Self::at(crate::state::file("archive.json"))
    }

    /// The archive kept in `file`; an empty one when there is none. One that cannot be read is set aside, as
    /// `archive.json.unreadable`, rather than written over.
    pub fn at(file: PathBuf) -> Self {
        let entries = match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                let _ = std::fs::rename(&file, file.with_extension("json.unreadable"));
                Vec::new()
            }),
            Err(_) => Vec::new(),
        };
        Archive { file, entries }
    }

    pub fn holds(&self, entry: &Entry) -> bool {
        self.entries.contains(entry)
    }

    /// Puts `entry` in the archive, and writes it down. Says why not when it cannot be written.
    pub fn add(&mut self, entry: Entry) -> Result<(), String> {
        if !self.holds(&entry) {
            self.entries.push(entry);
        }
        self.save()
    }

    /// Takes `entry` out of the archive, and writes it down.
    pub fn remove(&mut self, entry: &Entry) -> Result<(), String> {
        self.entries.retain(|kept| kept != entry);
        self.save()
    }

    /// Through a temporary file, so that a failure leaves the last archive whole.
    fn save(&self) -> Result<(), String> {
        let written = (|| -> std::io::Result<()> {
            if let Some(folder) = self.file.parent() {
                std::fs::create_dir_all(folder)?;
            }
            let tmp = self.file.with_extension("json.tmp");
            std::fs::write(&tmp, serde_json::to_vec_pretty(&self.entries).unwrap_or_default())?;
            std::fs::rename(&tmp, &self.file)
        })();
        written.map_err(|e| format!("the archive cannot be saved to {}: {e}", self.file.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_put_away_is_kept_between_runs_until_brought_back() {
        let folder = std::env::temp_dir().join(format!("wax-archive-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let file = folder.join("archive.json");
        let owls = Entry::Artist("The Night Owls".into());
        let moon = Entry::Album(Album { artist: "Mila Brook".into(), name: "Under the Moon".into(), release: String::new() });

        let mut archive = Archive::at(file.clone());
        assert!(archive.entries.is_empty(), "none at first");
        archive.add(owls.clone()).unwrap();
        archive.add(moon.clone()).unwrap();
        archive.add(owls.clone()).unwrap();
        assert_eq!(Archive::at(file.clone()).entries, [owls.clone(), moon.clone()], "once each, the latest last");

        archive.remove(&owls).unwrap();
        let again = Archive::at(file.clone());
        assert!(!again.holds(&owls) && again.holds(&moon));

        std::fs::write(&file, b"not an archive").unwrap();
        assert!(Archive::at(file.clone()).entries.is_empty());
        assert!(file.with_extension("json.unreadable").exists(), "an unreadable archive is set aside, not lost");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
