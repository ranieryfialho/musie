use anyhow::{Result, bail};
use url::Url;

/// Link já reduzido ao identificador, que é o único trecho usado adiante.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    YouTube(String),
    Spotify(String),
    YouTubeList(String),
    /// `album` ou `playlist`, e o identificador.
    SpotifyList(&'static str, String),
}

impl Link {
    pub fn parse(text: &str) -> Result<Self> {
        let text = text.trim();
        if let Some(id) = text.strip_prefix("spotify:track:") {
            return spotify(id);
        }
        let with_scheme = if text.contains("://") {
            text.to_owned()
        } else {
            format!("https://{text}")
        };
        let Ok(url) = Url::parse(&with_scheme) else {
            bail!(UNKNOWN)
        };
        if !matches!(url.scheme(), "http" | "https") {
            bail!(UNKNOWN);
        }
        let host = url.host_str().unwrap_or_default();
        let host = host.strip_prefix("www.").unwrap_or(host);
        let path: Vec<&str> = url
            .path_segments()
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect();
        match host {
            "youtu.be" => youtube(path.first().copied()),
            "youtube.com" | "m.youtube.com" | "music.youtube.com" => match path.as_slice() {
                ["watch"] => {
                    let id = url
                        .query_pairs()
                        .find(|(key, _)| key == "v")
                        .map(|(_, id)| id.into_owned());
                    youtube(id.as_deref())
                }
                ["shorts" | "live" | "embed", id, ..] => youtube(Some(id)),
                ["playlist"] => {
                    let id = url
                        .query_pairs()
                        .find(|(key, _)| key == "list")
                        .map(|(_, id)| id.into_owned());
                    match id {
                        Some(id) if valid_list_id(&id) => Ok(Link::YouTubeList(id)),
                        _ => bail!("esse link do YouTube não é de uma playlist"),
                    }
                }
                _ => bail!("esse link do YouTube não é de um vídeo"),
            },
            "open.spotify.com" => {
                let path = match path.as_slice() {
                    [locale, rest @ ..] if locale.starts_with("intl-") => rest,
                    all => all,
                };
                match path {
                    ["track", id, ..] => spotify(id),
                    ["album", id, ..] if valid_spotify_id(id) => {
                        Ok(Link::SpotifyList("album", (*id).to_owned()))
                    }
                    ["playlist", id, ..] if valid_spotify_id(id) => {
                        Ok(Link::SpotifyList("playlist", (*id).to_owned()))
                    }
                    ["artist", ..] => {
                        bail!(
                            "artistas não são aceitos; cole o link de uma música, álbum ou playlist"
                        )
                    }
                    _ => bail!("esse link do Spotify não é de uma música"),
                }
            }
            "spotify.link" => {
                bail!("abra esse link curto no navegador e cole o endereço completo")
            }
            _ => bail!(UNKNOWN),
        }
    }
}

const UNKNOWN: &str = "cole um link do YouTube ou do Spotify";

fn youtube(id: Option<&str>) -> Result<Link> {
    match id {
        Some(id) if valid_video_id(id) => Ok(Link::YouTube(id.to_owned())),
        _ => bail!("esse link do YouTube não é de um vídeo"),
    }
}

fn spotify(id: &str) -> Result<Link> {
    if valid_spotify_id(id) {
        Ok(Link::Spotify(id.to_owned()))
    } else {
        bail!("esse link do Spotify não é de uma música")
    }
}

fn valid_spotify_id(id: &str) -> bool {
    id.len() == 22 && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn valid_list_id(id: &str) -> bool {
    (2..=64).contains(&id.len())
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
}

pub fn valid_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_usual_formats() {
        for text in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL123&t=10s",
            " youtu.be/dQw4w9WgXcQ?si=abc ",
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://m.youtube.com/shorts/dQw4w9WgXcQ",
        ] {
            assert_eq!(
                Link::parse(text).unwrap(),
                Link::YouTube("dQw4w9WgXcQ".into()),
                "{text}"
            );
        }
        for text in [
            "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC?si=x",
            "https://open.spotify.com/intl-pt/track/4uLU6hMCjMI75M1A2tKUQC",
            "spotify:track:4uLU6hMCjMI75M1A2tKUQC",
        ] {
            assert_eq!(
                Link::parse(text).unwrap(),
                Link::Spotify("4uLU6hMCjMI75M1A2tKUQC".into())
            );
        }
    }

    #[test]
    fn accepts_playlists_and_albums() {
        let parse = |text: &str| Link::parse(text).unwrap();
        assert_eq!(
            parse("https://music.youtube.com/playlist?list=PL123_a-b&si=x"),
            Link::YouTubeList("PL123_a-b".into())
        );
        let id = "4uLU6hMCjMI75M1A2tKUQC";
        assert_eq!(
            parse(&format!(
                "https://open.spotify.com/intl-pt/playlist/{id}?si=x"
            )),
            Link::SpotifyList("playlist", id.into())
        );
        assert_eq!(
            parse(&format!("https://open.spotify.com/album/{id}")),
            Link::SpotifyList("album", id.into())
        );
    }

    #[test]
    fn rejects_everything_else() {
        for text in [
            "",
            "--exec=rm",
            "file:///etc/passwd",
            "https://youtube.com.evil.com/watch?v=dQw4w9WgXcQ",
            "https://www.youtube.com/watch?v=--exec",
            "https://www.youtube.com/playlist?list=--exec",
            "https://www.youtube.com/playlist",
            "https://open.spotify.com/album/../x",
            "https://open.spotify.com/artist/4uLU6hMCjMI75M1A2tKUQC",
            "https://open.spotify.com/track/../../x",
        ] {
            assert!(Link::parse(text).is_err(), "{text}");
        }
    }
}
