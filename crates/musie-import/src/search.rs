use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::link::Link;
use crate::tools::{MAX_TRACKS, Toolbox};
use musie_net as web;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SongInfo {
    pub title: String,
    pub artist: Option<String>,
    pub duration: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Video {
    pub id: String,
    pub title: String,
    pub channel: Option<String>,
    pub duration: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Resolution {
    /// Dados que a música terá na biblioteca.
    pub song: SongInfo,
    /// Do mais provável ao menos provável. Um link do YouTube tem só um.
    pub videos: Vec<Video>,
    /// Veio de uma busca, então o usuário deve conferir a gravação.
    pub searched: bool,
}

/// Música de uma playlist, ainda não importada.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// `youtube:ID` ou `spotify:track:ID`.
    pub source: String,
    pub title: String,
    pub artist: Option<String>,
    pub duration: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Playlist {
    pub name: String,
    pub tracks: Vec<Track>,
    /// O site pode ter mais músicas do que as listadas.
    pub partial: bool,
}

/// O que há em um link.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Found {
    Song(Resolution),
    Playlist(Playlist),
}

/// A página de incorporação do Spotify não mostra mais que isto.
const SPOTIFY_LIMIT: usize = 100;

pub fn resolve(link: &Link, tools: &Toolbox) -> Result<Found> {
    Ok(match link {
        Link::YouTube(id) => Found::Song(youtube(id)?),
        Link::Spotify(id) => {
            let song = spotify(id)?;
            let videos = find(&song, tools)?;
            Found::Song(Resolution {
                song,
                videos,
                searched: true,
            })
        }
        Link::YouTubeList(id) => Found::Playlist(youtube_list(&tools.playlist(id)?)?),
        Link::SpotifyList(kind, id) => {
            let page = web::text(&format!("https://open.spotify.com/embed/{kind}/{id}"))
                .context("não encontrei essa playlist no Spotify")?;
            let list = parse_spotify_list(&page)
                .context("o Spotify não mostrou essa playlist; confira se ela é pública")?;
            Found::Playlist(list)
        }
    })
}

/// Gravações de uma música no YouTube, da mais provável à menos provável.
pub fn find(song: &SongInfo, tools: &Toolbox) -> Result<Vec<Video>> {
    let query = match &song.artist {
        Some(artist) => format!("{artist} {}", song.title),
        None => song.title.clone(),
    };
    let mut videos = parse_search(&tools.search(&query, 8)?)?;
    ensure!(!videos.is_empty(), "não encontrei essa música no YouTube");
    rank(&mut videos, song);
    videos.truncate(5);
    Ok(videos)
}

fn youtube_list(json: &str) -> Result<Playlist> {
    let data: Value = serde_json::from_str(json).context("resposta inesperada do YouTube")?;
    let mut seen = std::collections::HashSet::new();
    let tracks: Vec<_> = parse_search(json)?
        .into_iter()
        // Vídeos privados ou apagados continuam na lista, sem duração.
        .filter(|video| video.duration.is_some() && seen.insert(video.id.clone()))
        .map(|video| Track {
            source: format!("youtube:{}", video.id),
            title: video.title,
            artist: video.channel,
            duration: video.duration,
        })
        .collect();
    ensure!(
        !tracks.is_empty(),
        "essa playlist não tem músicas disponíveis"
    );
    let total = data["playlist_count"].as_u64().unwrap_or_default();
    Ok(Playlist {
        name: data["title"].as_str().unwrap_or("Playlist").to_owned(),
        partial: total > MAX_TRACKS as u64,
        tracks,
    })
}

fn youtube(id: &str) -> Result<Resolution> {
    let url = format!(
        "https://www.youtube.com/oembed?format=json&url=https%3A%2F%2Fwww.youtube.com%2Fwatch%3Fv%3D{id}"
    );
    let answer = match web::text(&url) {
        Ok(answer) => answer,
        Err(error) => match error.downcast_ref::<web::Error>() {
            Some(web::Error::StatusCode(400..=404)) => bail!("esse vídeo não existe ou é privado"),
            _ => return Err(error.context("não foi possível consultar o YouTube")),
        },
    };
    let data: Value = serde_json::from_str(&answer).context("resposta inesperada do YouTube")?;
    let title = data["title"]
        .as_str()
        .context("vídeo sem título")?
        .to_owned();
    let channel = data["author_name"].as_str().map(channel_name);
    Ok(Resolution {
        song: SongInfo {
            title: title.clone(),
            artist: channel.clone(),
            duration: None,
        },
        videos: vec![Video {
            id: id.to_owned(),
            title,
            channel,
            duration: None,
        }],
        searched: false,
    })
}

/// O YouTube cria canais automáticos chamados "Artista - Topic".
fn channel_name(name: &str) -> String {
    name.strip_suffix(" - Topic").unwrap_or(name).to_owned()
}

fn spotify(id: &str) -> Result<SongInfo> {
    let page = web::text(&format!("https://open.spotify.com/embed/track/{id}"));
    if let Some(song) = page.as_deref().ok().and_then(parse_spotify) {
        return Ok(song);
    }
    // A página pode mudar; o endereço oficial de incorporação dá ao menos o título.
    let url = format!("https://open.spotify.com/oembed?url=https://open.spotify.com/track/{id}");
    let answer = web::text(&url).context("não encontrei essa música no Spotify")?;
    let data: Value = serde_json::from_str(&answer).context("resposta inesperada do Spotify")?;
    let title = data["title"]
        .as_str()
        .context("música sem título no Spotify")?
        .to_owned();
    Ok(SongInfo {
        title,
        artist: None,
        duration: None,
    })
}

/// Dados do item mostrado em uma página de incorporação.
fn spotify_entity(page: &str) -> Option<Value> {
    let (_, rest) = page.split_once("id=\"__NEXT_DATA__\"")?;
    let (_, rest) = rest.split_once('>')?;
    let (json, _) = rest.split_once("</script>")?;
    let mut data: Value = serde_json::from_str(json).ok()?;
    data.pointer_mut("/props/pageProps/state/data/entity")
        .map(Value::take)
}

fn parse_spotify_list(page: &str) -> Option<Playlist> {
    let entity = spotify_entity(page)?;
    let list = entity["trackList"].as_array()?;
    let mut seen = std::collections::HashSet::new();
    let tracks: Vec<_> = list
        .iter()
        .filter_map(|track| {
            let source = track["uri"].as_str()?;
            if !source.starts_with("spotify:track:") || !seen.insert(source) {
                return None;
            }
            // Os nomes dos artistas vêm separados por espaços inseparáveis.
            let artist = track["subtitle"]
                .as_str()
                .map(|names| names.replace('\u{a0}', " "));
            Some(Track {
                source: source.to_owned(),
                title: track["title"].as_str()?.to_owned(),
                artist: artist.filter(|names| !names.is_empty()),
                duration: track["duration"].as_f64().map(|time| time / 1000.0),
            })
        })
        .collect();
    (!tracks.is_empty()).then(|| Playlist {
        name: entity["name"].as_str().unwrap_or("Playlist").to_owned(),
        partial: list.len() >= SPOTIFY_LIMIT,
        tracks,
    })
}

fn parse_spotify(page: &str) -> Option<SongInfo> {
    let entity = spotify_entity(page)?;
    let artists: Vec<&str> = entity["artists"]
        .as_array()?
        .iter()
        .filter_map(|artist| artist["name"].as_str())
        .collect();
    Some(SongInfo {
        title: entity["name"].as_str()?.to_owned(),
        artist: (!artists.is_empty()).then(|| artists.join(", ")),
        duration: entity["duration"]
            .as_f64()
            .map(|milliseconds| milliseconds / 1000.0),
    })
}

fn parse_search(json: &str) -> Result<Vec<Video>> {
    let data: Value = serde_json::from_str(json).context("resposta inesperada da busca")?;
    let entries = data["entries"].as_array().context("busca sem resultados")?;
    Ok(entries
        .iter()
        .filter(|entry| {
            entry["live_status"]
                .as_str()
                .is_none_or(|status| status == "not_live")
        })
        .filter_map(|entry| {
            Some(Video {
                id: entry["id"]
                    .as_str()
                    .filter(|id| crate::link::valid_video_id(id))?
                    .to_owned(),
                title: entry["title"].as_str()?.to_owned(),
                channel: entry["channel"].as_str().map(channel_name),
                duration: entry["duration"].as_f64(),
            })
        })
        .collect())
}

/// Indícios de outra gravação, quando o título original não os contém.
const OTHER_VERSIONS: [&str; 16] = [
    "ao vivo",
    "live",
    "cover",
    "karaoke",
    "karaokê",
    "instrumental",
    "remix",
    "acoustic",
    "acústico",
    "8d",
    "slowed",
    "sped up",
    "nightcore",
    "reaction",
    "playback",
    "tutorial",
];

fn rank(videos: &mut [Video], song: &SongInfo) {
    let wanted = words(&song.title);
    let artist = song.artist.as_deref().map(words).unwrap_or_default();
    let score = |video: &Video| {
        let title = words(&video.title);
        let mut penalty = match (video.duration, song.duration) {
            (Some(found), Some(expected)) => (found - expected).abs().min(60.0),
            _ => 20.0,
        };
        for version in OTHER_VERSIONS {
            if contains(&title, version) && !contains(&wanted, version) {
                penalty += 40.0;
            }
        }
        let missing = wanted
            .split(' ')
            .filter(|word| !contains(&title, word))
            .count();
        penalty += missing as f64 * 10.0;
        let from_artist = video
            .channel
            .as_deref()
            .map(words)
            .is_some_and(|channel| !channel.is_empty() && artist.contains(channel.as_str()));
        if from_artist { penalty - 5.0 } else { penalty }
    };
    videos.sort_by(|a, b| score(a).total_cmp(&score(b)));
}

/// Minúsculas, com pontuação virando espaço, para comparar palavras inteiras.
fn words(text: &str) -> String {
    let clean: String = text
        .to_lowercase()
        .chars()
        .map(|letter| {
            if letter.is_alphanumeric() {
                letter
            } else {
                ' '
            }
        })
        .collect();
    clean.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn contains(text: &str, phrase: &str) -> bool {
    format!(" {text} ").contains(&format!(" {phrase} "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(id: &str, title: &str, channel: &str, duration: f64) -> Video {
        Video {
            id: id.into(),
            title: title.into(),
            channel: Some(channel.into()),
            duration: Some(duration),
        }
    }

    #[test]
    fn prefers_the_same_recording() {
        let song = SongInfo {
            title: "Alive (Remastered)".into(),
            artist: Some("Banda".into()),
            duration: Some(200.0),
        };
        let mut videos = vec![
            video("ao-vivo", "Banda - Alive (Live at Rio)", "Banda", 201.0),
            video("cover", "Alive cover", "Fulano", 200.0),
            video("longo", "Banda - Alive (clipe)", "Banda", 260.0),
            video("certo", "Alive (Remastered)", "Banda", 200.0),
        ];
        rank(&mut videos, &song);
        assert_eq!(videos[0].id, "certo");
    }

    #[test]
    fn live_songs_accept_live_videos() {
        let song = SongInfo {
            title: "Canção - Ao Vivo".into(),
            artist: None,
            duration: Some(300.0),
        };
        let mut videos = vec![
            video("estudio", "Canção", "X", 240.0),
            video("vivo", "Canção (Ao Vivo)", "X", 302.0),
        ];
        rank(&mut videos, &song);
        assert_eq!(videos[0].id, "vivo");
    }

    #[test]
    fn reads_the_spotify_page() {
        let page = r#"<script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":
            {"entity":{"name":"Canção","artists":[{"name":"A"},{"name":"B"}],"duration":213560}}}}}}</script>"#;
        let expected = SongInfo {
            title: "Canção".into(),
            artist: Some("A, B".into()),
            duration: Some(213.56),
        };
        assert_eq!(parse_spotify(page), Some(expected));
        assert_eq!(parse_spotify("<html></html>"), None);
    }

    #[test]
    fn reads_a_spotify_playlist() {
        let page = r#"<script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":
            {"entity":{"name":"Ensaio","trackList":[
              {"uri":"spotify:track:a","title":"Canção","subtitle":"A,\u00a0B","duration":1500},
              {"uri":"spotify:episode:b","title":"Podcast"},
              {"uri":"spotify:track:a","title":"Canção"}]}}}}}}</script>"#;
        let track = Track {
            source: "spotify:track:a".into(),
            title: "Canção".into(),
            artist: Some("A, B".into()),
            duration: Some(1.5),
        };
        let expected = Playlist {
            name: "Ensaio".into(),
            tracks: vec![track],
            partial: false,
        };
        assert_eq!(parse_spotify_list(page), Some(expected));
    }

    #[test]
    fn reads_a_youtube_playlist() {
        let json = r#"{"title":"Lista","playlist_count":300,"entries":[
            {"id":"aaaaaaaaaaa","title":"[Private video]"},
            {"id":"bbbbbbbbbbb","title":"Música","channel":"Banda - Topic","duration":10}]}"#;
        let list = youtube_list(json).unwrap();
        assert_eq!(list.name, "Lista");
        assert!(list.partial);
        assert_eq!(list.tracks.len(), 1);
        assert_eq!(list.tracks[0].source, "youtube:bbbbbbbbbbb");
        assert_eq!(list.tracks[0].artist.as_deref(), Some("Banda"));
    }

    #[test]
    fn search_skips_live_streams() {
        let json = r#"{"entries":[
            {"id":"aaaaaaaaaaa","title":"Rádio","live_status":"is_live"},
            {"id":"bbbbbbbbbbb","title":"Música","channel":"Banda - Topic","duration":10,"live_status":null}]}"#;
        assert_eq!(
            parse_search(json).unwrap(),
            [video("bbbbbbbbbbb", "Música", "Banda", 10.0)]
        );
    }
}
