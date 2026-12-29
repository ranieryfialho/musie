//! Biblioteca de músicas em SQLite.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use musie_domain::{Analysis, Lyrics, Mix};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Cada item leva a biblioteca de uma versão à seguinte. Nunca altere os antigos.
const MIGRATIONS: [&str; 7] = [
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
    "CREATE TABLE playlists (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL
    ) STRICT;
    CREATE TABLE playlist_items (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        playlist INTEGER NOT NULL REFERENCES playlists (id) ON DELETE CASCADE,
        source TEXT NOT NULL,
        title TEXT NOT NULL,
        artist TEXT,
        duration REAL,
        song TEXT REFERENCES songs (id) ON DELETE CASCADE
    ) STRICT;
    CREATE INDEX playlist_items_playlist ON playlist_items (playlist);
    CREATE INDEX playlist_items_song ON playlist_items (song);",
    // O reconhecimento de batidas e acordes mudou: cada música é analisada de novo ao abrir.
    "UPDATE songs SET analysis = NULL",
    // Novo modelo de acordes.
    "UPDATE songs SET analysis = NULL",
];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: Option<String>,
    pub duration: f64,
    pub model: String,
    /// Tem guitarra e teclado em faixas próprias. Quem sabe é a pasta da música.
    pub split: bool,
}

/// Música de uma playlist, na ordem da lista.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Item {
    pub id: i64,
    /// `youtube:ID` ou `spotify:track:ID`.
    #[serde(skip)]
    pub source: String,
    pub title: String,
    pub artist: Option<String>,
    pub duration: Option<f64>,
    /// Música da biblioteca. Ausente enquanto não for separada.
    pub song: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub items: Vec<Item>,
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
        connection.pragma_update(None, "foreign_keys", true)?;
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

    /// Mais recentes primeiro.
    pub fn playlists(&self) -> Result<Vec<Playlist>> {
        let mut query = self
            .0
            .prepare("SELECT id, name FROM playlists ORDER BY id DESC")?;
        let lists = query
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        lists
            .into_iter()
            .map(|(id, name)| {
                Ok(Playlist {
                    id,
                    name,
                    items: self.items(id)?,
                })
            })
            .collect()
    }

    pub fn items(&self, playlist: i64) -> Result<Vec<Item>> {
        let mut query = self.0.prepare(
            "SELECT id, source, title, artist, duration, song FROM playlist_items
             WHERE playlist = ?1 ORDER BY id",
        )?;
        let items = query
            .query_map([playlist], |row| {
                Ok(Item {
                    id: row.get(0)?,
                    source: row.get(1)?,
                    title: row.get(2)?,
                    artist: row.get(3)?,
                    duration: row.get(4)?,
                    song: row.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(items)
    }

    /// Cria uma playlist e devolve o identificador. `id` e `song` dos itens são ignorados.
    pub fn add_playlist(&mut self, name: &str, items: &[Item]) -> Result<i64> {
        let transaction = self.0.transaction()?;
        transaction.execute("INSERT INTO playlists (name) VALUES (?1)", [name])?;
        let id = transaction.last_insert_rowid();
        for item in items {
            transaction.execute(
                "INSERT INTO playlist_items (playlist, source, title, artist, duration)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, item.source, item.title, item.artist, item.duration],
            )?;
        }
        transaction.commit()?;
        Ok(id)
    }

    pub fn rename_playlist(&self, id: i64, name: &str) -> Result<()> {
        let sql = "UPDATE playlists SET name = ?2 WHERE id = ?1";
        self.0.execute(sql, params![id, name])?;
        Ok(())
    }

    /// As músicas continuam na biblioteca.
    pub fn remove_playlist(&self, id: i64) -> Result<()> {
        self.0
            .execute("DELETE FROM playlists WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Músicas que só estão nesta playlist.
    pub fn exclusive_songs(&self, playlist: i64) -> Result<Vec<String>> {
        let mut query = self.0.prepare(
            "SELECT DISTINCT song FROM playlist_items WHERE playlist = ?1 AND song IS NOT NULL
             AND song NOT IN (SELECT song FROM playlist_items
                              WHERE playlist <> ?1 AND song IS NOT NULL)",
        )?;
        let songs = query
            .query_map([playlist], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(songs)
    }

    /// Liga um item à música separada. Não faz nada se o item não existir mais.
    pub fn set_item_song(&self, item: i64, song: &str) -> Result<()> {
        let sql = "UPDATE playlist_items SET song = ?2 WHERE id = ?1";
        self.0.execute(sql, params![item, song])?;
        Ok(())
    }

    pub fn remove_item(&self, item: i64) -> Result<()> {
        self.0
            .execute("DELETE FROM playlist_items WHERE id = ?1", [item])?;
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
        split: false,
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
                split: false,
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
    fn playlists_keep_order_and_follow_the_songs() {
        let mut store = Store::in_memory().unwrap();
        for id in ["a", "b"] {
            let song = Song {
                id: id.into(),
                title: id.into(),
                artist: None,
                duration: 1.0,
                model: "m".into(),
                split: false,
            };
            store.add(&song, None).unwrap();
        }
        let item = |title: &str| Item {
            id: 0,
            source: format!("youtube:{title}"),
            title: title.into(),
            artist: None,
            duration: Some(2.0),
            song: None,
        };
        let first = store
            .add_playlist("Ensaio", &[item("z"), item("a"), item("m")])
            .unwrap();
        let second = store.add_playlist("Show", &[item("a")]).unwrap();
        store.rename_playlist(first, "Ensaio geral").unwrap();

        let items = store.items(first).unwrap();
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(titles, ["z", "a", "m"]);
        store.set_item_song(items[0].id, "a").unwrap();
        store.set_item_song(items[1].id, "b").unwrap();
        let shared = store.items(second).unwrap()[0].id;
        store.set_item_song(shared, "b").unwrap();
        assert_eq!(store.exclusive_songs(first).unwrap(), ["a"]);

        store.remove("a").unwrap();
        store.remove_item(items[2].id).unwrap();
        let lists = store.playlists().unwrap();
        assert_eq!(lists[1].name, "Ensaio geral");
        assert_eq!(lists[1].items.len(), 1);
        assert_eq!(lists[1].items[0].song.as_deref(), Some("b"));

        store.remove_playlist(first).unwrap();
        assert!(store.items(first).unwrap().is_empty());
        assert!(store.song("b").unwrap().is_some());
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
