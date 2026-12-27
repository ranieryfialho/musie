//! Biblioteca de músicas em SQLite.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use musie_domain::Mix;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;

const VERSION: i64 = 1;
const SCHEMA: &str = "
    CREATE TABLE songs (
        id TEXT PRIMARY KEY,
        title TEXT NOT NULL,
        artist TEXT,
        duration REAL NOT NULL,
        model TEXT NOT NULL,
        mix TEXT,
        created_at INTEGER NOT NULL DEFAULT (unixepoch('subsec') * 1000)
    ) STRICT;
    PRAGMA user_version = 1;
";

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: Option<String>,
    pub duration: f64,
    pub model: String,
}

pub struct Store(Connection);

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::prepare(
            Connection::open(path)
                .with_context(|| format!("não foi possível abrir {}", path.display()))?,
        )
    }

    pub fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(mut connection: Connection) -> Result<Self> {
        let transaction = connection.transaction()?;
        let version: i64 = transaction.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        ensure!(
            version <= VERSION,
            "a biblioteca foi criada por uma versão mais nova do musie"
        );
        if version == 0 {
            transaction.execute_batch(SCHEMA)?;
        }
        transaction.commit()?;
        Ok(Self(connection))
    }

    /// Mais recentes primeiro.
    pub fn songs(&self) -> Result<Vec<Song>> {
        let mut query = self.0.prepare(
            "SELECT id, title, artist, duration, model FROM songs ORDER BY created_at DESC, rowid DESC",
        )?;
        let songs = query
            .query_map([], song)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(songs)
    }

    pub fn song(&self, id: &str) -> Result<Option<Song>> {
        let sql = "SELECT id, title, artist, duration, model FROM songs WHERE id = ?1";
        Ok(self.0.query_row(sql, [id], song).optional()?)
    }

    pub fn add(&self, song: &Song) -> Result<()> {
        self.0.execute(
            "INSERT INTO songs (id, title, artist, duration, model) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![song.id, song.title, song.artist, song.duration, song.model],
        )?;
        Ok(())
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        self.0.execute("DELETE FROM songs WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Ajustes salvos, ou os padrões se não houver ou não forem mais legíveis.
    pub fn mix(&self, id: &str) -> Result<Mix> {
        let sql = "SELECT mix FROM songs WHERE id = ?1";
        let saved: Option<String> = self
            .0
            .query_row(sql, [id], |row| row.get(0))
            .optional()?
            .flatten();
        Ok(saved
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default())
    }

    pub fn save_mix(&self, id: &str, mix: &Mix) -> Result<()> {
        self.0.execute(
            "UPDATE songs SET mix = ?2 WHERE id = ?1",
            params![id, serde_json::to_string(mix)?],
        )?;
        Ok(())
    }
}

fn song(row: &Row<'_>) -> rusqlite::Result<Song> {
    Ok(Song {
        id: row.get(0)?,
        title: row.get(1)?,
        artist: row.get(2)?,
        duration: row.get(3)?,
        model: row.get(4)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn songs_and_mix_survive_a_round_trip() {
        let store = Store::in_memory().unwrap();
        for id in ["a", "b"] {
            let song = Song {
                id: id.into(),
                title: "Canção".into(),
                artist: None,
                duration: 12.5,
                model: "m".into(),
            };
            store.add(&song).unwrap();
            assert_eq!(store.song(id).unwrap(), Some(song));
        }
        let ids: Vec<_> = store
            .songs()
            .unwrap()
            .into_iter()
            .map(|song| song.id)
            .collect();
        assert_eq!(ids, ["b", "a"]);

        assert_eq!(store.mix("a").unwrap(), Mix::default());
        let mix = Mix {
            speed: 0.75,
            ..Mix::default()
        };
        store.save_mix("a", &mix).unwrap();
        assert_eq!(store.mix("a").unwrap(), mix);

        store.remove("a").unwrap();
        assert_eq!(store.song("a").unwrap(), None);
    }
}
