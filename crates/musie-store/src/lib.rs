//! Biblioteca de músicas em SQLite.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use musie_domain::{Analysis, Lyrics, Mix};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Cada item leva a biblioteca de uma versão à seguinte. Nunca altere os antigos.
const MIGRATIONS: [&str; 4] = [
    "CREATE TABLE songs (
        id TEXT PRIMARY KEY,
        title TEXT NOT NULL,
        artist TEXT,
        duration REAL NOT NULL,
        model TEXT NOT NULL,
        mix TEXT,
        created_at INTEGER NOT NULL DEFAULT (unixepoch('subsec') * 1000)
    ) STRICT",
    "ALTER TABLE songs ADD COLUMN source TEXT",
    "ALTER TABLE songs ADD COLUMN analysis TEXT",
    "ALTER TABLE songs ADD COLUMN lyrics TEXT",
];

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
        let version: u32 = transaction.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        ensure!(
            version as usize <= MIGRATIONS.len(),
            "a biblioteca foi criada por uma versão mais nova do musie"
        );
        for migration in &MIGRATIONS[version as usize..] {
            transaction.execute_batch(migration)?;
        }
        transaction.pragma_update(None, "user_version", MIGRATIONS.len() as u32)?;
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

    /// Música importada de um link, identificado por `source`.
    pub fn song_from(&self, source: &str) -> Result<Option<Song>> {
        let sql = "SELECT id, title, artist, duration, model FROM songs WHERE source = ?1";
        Ok(self.0.query_row(sql, [source], song).optional()?)
    }

    pub fn add(&self, song: &Song, source: Option<&str>) -> Result<()> {
        self.0.execute(
            "INSERT INTO songs (id, title, artist, duration, model, source)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                song.id,
                song.title,
                song.artist,
                song.duration,
                song.model,
                source
            ],
        )?;
        Ok(())
    }

    /// De onde a música veio: `youtube:ID` ou `file:/caminho`.
    pub fn source(&self, id: &str) -> Result<Option<String>> {
        let sql = "SELECT source FROM songs WHERE id = ?1";
        Ok(self
            .0
            .query_row(sql, [id], |row| row.get(0))
            .optional()?
            .flatten())
    }

    /// Registra que as faixas foram refeitas por outro modelo.
    pub fn set_model(&self, id: &str, model: &str) -> Result<()> {
        let sql = "UPDATE songs SET model = ?2 WHERE id = ?1";
        self.0.execute(sql, [id, model])?;
        Ok(())
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        self.0.execute("DELETE FROM songs WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Ajustes salvos, ou os padrões se não houver ou não forem mais legíveis.
    pub fn mix(&self, id: &str) -> Result<Mix> {
        Ok(self.json(id, "mix")?.unwrap_or_default())
    }

    /// Batidas e acordes; `None` se a música ainda não foi analisada.
    pub fn analysis(&self, id: &str) -> Result<Option<Analysis>> {
        self.json(id, "analysis")
    }

    /// `None` se a letra ainda não foi reconhecida.
    pub fn lyrics(&self, id: &str) -> Result<Option<Lyrics>> {
        self.json(id, "lyrics")
    }

    fn json<T: DeserializeOwned>(&self, id: &str, column: &'static str) -> Result<Option<T>> {
        let sql = format!("SELECT {column} FROM songs WHERE id = ?1");
        let saved: Option<String> = self
            .0
            .query_row(&sql, [id], |row| row.get(0))
            .optional()?
            .flatten();
        Ok(saved.and_then(|json| serde_json::from_str(&json).ok()))
    }

    pub fn save_lyrics(&self, id: &str, lyrics: &Lyrics) -> Result<()> {
        self.save_json(id, "lyrics", lyrics)
    }

    pub fn save_analysis(&self, id: &str, analysis: &Analysis) -> Result<()> {
        self.save_json(id, "analysis", analysis)
    }

    pub fn save_mix(&self, id: &str, mix: &Mix) -> Result<()> {
        self.save_json(id, "mix", mix)
    }

    fn save_json(&self, id: &str, column: &'static str, value: &impl Serialize) -> Result<()> {
        let sql = format!("UPDATE songs SET {column} = ?2 WHERE id = ?1");
        self.0
            .execute(&sql, params![id, serde_json::to_string(value)?])?;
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
    use musie_domain::{Language, Transcriber};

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
            store.add(&song, Some(&format!("youtube:{id}"))).unwrap();
            assert_eq!(
                store.song_from(&format!("youtube:{id}")).unwrap(),
                Some(song.clone())
            );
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

        assert_eq!(store.source("a").unwrap().as_deref(), Some("youtube:a"));
        store.set_model("a", "n").unwrap();
        assert_eq!(store.song("a").unwrap().unwrap().model, "n");
        assert_eq!(store.mix("a").unwrap(), mix);

        assert_eq!(store.analysis("a").unwrap(), None);
        let analysis = Analysis {
            bpm: Some(120.0),
            ..Analysis::default()
        };
        store.save_analysis("a", &analysis).unwrap();
        assert_eq!(store.analysis("a").unwrap(), Some(analysis));

        assert_eq!(store.lyrics("a").unwrap(), None);
        let lyrics = Lyrics {
            language: Language::Pt,
            model: Transcriber::Small,
            lines: Vec::new(),
        };
        store.save_lyrics("a", &lyrics).unwrap();
        assert_eq!(store.lyrics("a").unwrap(), Some(lyrics));

        store.remove("a").unwrap();
        assert_eq!(store.song("a").unwrap(), None);
    }

    #[test]
    fn upgrades_the_first_version() {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch(MIGRATIONS[0]).unwrap();
        connection
            .execute_batch(
                "INSERT INTO songs (id, title, duration, model) VALUES ('a', 'Antiga', 1.0, 'm');
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        let store = Store::prepare(connection).unwrap();
        assert_eq!(store.songs().unwrap()[0].title, "Antiga");
        assert_eq!(store.song_from("youtube:x").unwrap(), None);
    }
}
