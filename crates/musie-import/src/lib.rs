//! Importação por links. Fica fora do núcleo: o restante do musie só recebe um
//! arquivo de áudio e não sabe de onde ele veio.
//!
//! O áudio sempre vem do YouTube, pelo yt-dlp. Do Spotify saem apenas título,
//! artista e duração, usados para procurar a mesma gravação.

mod link;
mod process;
mod search;
mod tools;

pub use link::Link;
pub use search::{Found, Playlist, Resolution, SongInfo, Track, Video, find, resolve};
pub use tools::{Downloaded, TOOLS_BYTES, Toolbox};
