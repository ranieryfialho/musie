//! Instala os modelos a partir dos pesos publicados pelos autores.
//!
//! O aplicativo não distribui os pesos. Ele leva só uma receita, criada por
//! `tools/export-models/make_recipe.py`, com o grafo ONNX e a posição de cada
//! tensor. O arquivo montado é conferido e sai sempre idêntico ao original.

mod graphics;

use std::fs::{self, File};
use std::io::{BufWriter, Cursor, Read, Seek, SeekFrom, Write};
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use half::f16;
use musie_domain::{Model, Transcriber};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use zip::ZipArchive;

pub use graphics::LIBRARY as GRAPHICS_LIBRARY;

/// Parte da barra de progresso reservada ao download.
const DOWNLOAD_SHARE: f64 = 0.95;

/// Modelo que o aplicativo baixa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Package {
    Separation(Model),
    Beats,
    Chords,
    Lyrics(Transcriber),
    /// Componente do ONNX Runtime que usa a placa de vídeo, de qualquer marca.
    Graphics,
}

impl Package {
    /// Necessários para usar o aplicativo.
    pub const ESSENTIAL: [Self; 4] = [
        Self::Separation(Model::Htdemucs),
        Self::Beats,
        Self::Chords,
        Self::Lyrics(Transcriber::Small),
    ];
    pub const OPTIONAL: [Self; 3] = [
        Self::Separation(Model::Instruments),
        Self::Separation(Model::ScnetXl),
        Self::Lyrics(Transcriber::Turbo),
    ];

    /// Ausente nos sistemas em que o componente não existe.
    pub const GRAPHICS: Option<Self> = if graphics::PUBLISHED.is_some() {
        Some(Self::Graphics)
    } else {
        None
    };

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ESSENTIAL
            .into_iter()
            .chain(Self::OPTIONAL)
            .chain(Self::GRAPHICS)
            .find(|package| package.name() == name)
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Separation(model) => model.name(),
            Self::Beats => "beats",
            Self::Chords => "chords-cnn",
            Self::Lyrics(Transcriber::Small) => "whisper-small",
            Self::Lyrics(Transcriber::Turbo) => "whisper-turbo",
            Self::Graphics => "graphics",
        }
    }

    /// Arquivo ou pasta na pasta de modelos.
    pub fn file_name(self) -> String {
        match self {
            Self::Lyrics(_) => self.name().to_owned(),
            Self::Graphics => graphics::FOLDER.to_owned(),
            _ => format!("{}.onnx", self.name()),
        }
    }

    /// Tamanho do download.
    pub const fn bytes(self) -> u64 {
        match self {
            Self::Separation(Model::Htdemucs) => 84_141_911,
            Self::Separation(Model::ScnetXl) => 214_063_778,
            Self::Separation(Model::Instruments) => 54_996_327,
            Self::Beats => 8_451_101,
            Self::Chords => 28_730_939,
            Self::Lyrics(model) => {
                let [encoder, decoder, tokenizer] = &lyrics_files(model).1;
                encoder.bytes + decoder.bytes + tokenizer.bytes
            }
            Self::Graphics => match graphics::PUBLISHED {
                Some((_, bytes, _)) => bytes,
                None => 0,
            },
        }
    }

    /// `None` se os arquivos publicados já servem como estão.
    fn recipe(self) -> Option<&'static [u8]> {
        Some(match self {
            Self::Separation(Model::Htdemucs) => include_bytes!("../htdemucs.recipe.zip"),
            Self::Separation(Model::ScnetXl) => include_bytes!("../scnet-xl.recipe.zip"),
            Self::Separation(Model::Instruments) => {
                include_bytes!("../htdemucs-6s.recipe.zip")
            }
            Self::Beats => include_bytes!("../beats.recipe.zip"),
            Self::Chords => include_bytes!("../chords-cnn.recipe.zip"),
            Self::Lyrics(_) | Self::Graphics => return None,
        })
    }
}

struct Published {
    path: &'static str,
    name: &'static str,
    bytes: u64,
    sha256: &'static str,
}

/// Endereço da versão convertida pela comunidade ONNX e seus arquivos.
const fn lyrics_files(model: Transcriber) -> (&'static str, [Published; 3]) {
    const fn encoder(bytes: u64, sha256: &'static str) -> Published {
        Published {
            path: "onnx/encoder_model_int8.onnx",
            name: "encoder.onnx",
            bytes,
            sha256,
        }
    }
    const fn decoder(bytes: u64, sha256: &'static str) -> Published {
        Published {
            path: "onnx/decoder_model_merged_int8.onnx",
            name: "decoder.onnx",
            bytes,
            sha256,
        }
    }
    const fn tokenizer(bytes: u64, sha256: &'static str) -> Published {
        Published {
            path: "tokenizer.json",
            name: "tokenizer.json",
            bytes,
            sha256,
        }
    }
    match model {
        Transcriber::Small => (
            "https://huggingface.co/onnx-community/whisper-small_timestamped/resolve/65caa70f294b46e1c33ff820aae6b16d048ab818",
            [
                encoder(
                    92_240_465,
                    "496dac83b9392d70cc6f5d54a0abf0d6965e3fbf429910377e8c30dfecb2e1a7",
                ),
                decoder(
                    156_795_750,
                    "c831996a6d5a535cf17447b0d7ecc36da6b72696e6fb906852ba6136b9199abb",
                ),
                tokenizer(
                    2_480_466,
                    "27fc476bfe7f17299480be2273fc0608e4d5a99aba2ab5dec5374b4482d1a566",
                ),
            ],
        ),
        Transcriber::Turbo => (
            "https://huggingface.co/onnx-community/whisper-large-v3-turbo_timestamped/resolve/b3f77bf9a8c4d5ea3415827033d1ffea7955fd9a",
            [
                encoder(
                    644_883_258,
                    "3cb43fe7c779110a2f33635fbe24d0db175720834215cb1e4dcc51d4786af156",
                ),
                decoder(
                    439_997_434,
                    "b4ab1c92a9bcf8c8fdc49deacb57ac51b707d5248bc7868af42371b896c3ae52",
                ),
                tokenizer(
                    2_480_645,
                    "b3c8202bbf06d8ee4232c5984baa563784ac4737e2e7fdc42fa180200d3cfcdb",
                ),
            ],
        ),
    }
}

#[derive(Deserialize)]
struct Recipe {
    #[serde(flatten)]
    source: Source,
    /// Arquivos que vêm em seguida, se os pesos estiverem divididos. As posições em bytes
    /// contam desde o começo do primeiro.
    #[serde(default)]
    others: Vec<Source>,
    /// Pesos em meia precisão; senão, em precisão simples.
    half: bool,
    model_sha256: String,
    parts: Vec<Part>,
}

#[derive(Deserialize)]
struct Source {
    url: String,
    bytes: u64,
    sha256: String,
}

impl Recipe {
    fn sources(&self) -> impl Iterator<Item = &Source> {
        std::iter::once(&self.source).chain(&self.others)
    }

    fn bytes(&self) -> u64 {
        self.sources().map(|source| source.bytes).sum()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Part {
    /// Próximos bytes de `graph.bin`.
    Graph(u64),
    /// Tensor copiado na mesma ordem.
    Tensor(String),
    /// Matriz `[linhas, colunas]` gravada transposta.
    Transposed(String, usize, usize),
    /// Como os anteriores, mas pela posição em bytes, em pesos sem compressão.
    Slice(u64, usize),
    TransposedSlice(u64, usize, usize),
}

/// Baixa os pesos e grava o modelo em `target`. `progress` vai de 0 a 1 e
/// interrompe a instalação se devolver erro.
pub fn install(
    package: Package,
    target: &Path,
    mut progress: impl FnMut(f64) -> Result<()>,
) -> Result<()> {
    fs::create_dir_all(target.parent().context("pasta de modelos inválida")?)?;
    if let Package::Lyrics(model) = package {
        return download_all(model, target, &mut progress);
    }
    if package == Package::Graphics {
        return graphics::install(target, &mut progress);
    }
    let kit = package.recipe().context("modelo sem receita")?;
    let mut kit = ZipArchive::new(Cursor::new(kit))?;
    let recipe: Recipe = serde_json::from_reader(kit.by_name("recipe.json")?)?;

    let weights = target.with_extension("pesos.parcial");
    let piece = target.with_extension("baixando");
    let partial = target.with_extension("parcial");
    let result = (|| {
        let mut done = 0;
        let mut whole = File::create(&weights)?;
        for source in recipe.sources() {
            musie_net::download(&source.url, &source.sha256, &piece, &mut |count| {
                done += count;
                progress(done as f64 / recipe.bytes() as f64 * DOWNLOAD_SHARE)
            })
            .context("não foi possível baixar o modelo")?;
            std::io::copy(&mut File::open(&piece)?, &mut whole)?;
        }
        drop(whole);
        let mut weights = File::open(&weights)?;
        let file = File::create(&partial)?;
        assemble(&recipe, kit.by_name("graph.bin")?, &mut weights, &file)
            .context("não foi possível montar o modelo")?;
        file.sync_all()?;
        fs::rename(&partial, target)?;
        progress(1.0)
    })();
    let _ = fs::remove_file(&piece);
    let _ = fs::remove_file(&weights);
    let _ = fs::remove_file(&partial);
    result
}

/// Baixa os arquivos para uma pasta que só recebe o nome final quando estiver completa.
/// Os que terminarem são aproveitados se a internet cair no meio.
fn download_all(
    model: Transcriber,
    target: &Path,
    progress: &mut dyn FnMut(f64) -> Result<()>,
) -> Result<()> {
    let (url, files) = lyrics_files(model);
    let total = Package::Lyrics(model).bytes() as f64;
    let folder = target.with_extension("parcial");
    fs::create_dir_all(&folder)?;
    let mut done = 0;
    for file in &files {
        let path = folder.join(file.name);
        if path.is_file() {
            done += file.bytes;
            progress(done as f64 / total)?;
            continue;
        }
        let partial = path.with_extension("baixando");
        let result = musie_net::download(
            &format!("{url}/{}", file.path),
            file.sha256,
            &partial,
            &mut |count| {
                done += count;
                progress((done as f64 / total).min(1.0))
            },
        );
        if result.is_err() {
            let _ = fs::remove_file(&partial);
        }
        result.context("não foi possível baixar o modelo")?;
        fs::rename(&partial, &path)?;
    }
    fs::rename(&folder, target)?;
    Ok(())
}

fn assemble(
    recipe: &Recipe,
    mut graph: impl Read,
    weights: &mut File,
    output: impl Write,
) -> Result<()> {
    let mut output = BufWriter::new(output);
    let mut hasher = Sha256::new();
    // Nem todos os pesos vêm em um arquivo compactado.
    let mut archive = ZipArchive::new(weights.try_clone()?).ok();
    let mut named = |name: &str| {
        let archive = archive.as_mut().context("pesos em formato inesperado")?;
        tensor(archive, name, recipe.half)
    };
    for part in &recipe.parts {
        let bytes = match part {
            Part::Graph(size) => {
                let mut bytes = Vec::new();
                graph.by_ref().take(*size).read_to_end(&mut bytes)?;
                bytes
            }
            Part::Tensor(name) => floats(&named(name)?, 0..),
            Part::Transposed(name, rows, columns) => transposed(&named(name)?, *rows, *columns)?,
            Part::Slice(start, size) => slice(weights, *start, *size)?,
            Part::TransposedSlice(start, rows, columns) => {
                let bytes = slice(weights, *start, rows * columns * 4)?;
                transposed(&singles(&bytes), *rows, *columns)?
            }
        };
        hasher.update(&bytes);
        output.write_all(&bytes)?;
    }
    output.flush()?;
    let actual: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if actual != recipe.model_sha256 {
        bail!("o resultado não confere com o esperado");
    }
    Ok(())
}

fn tensor(weights: &mut ZipArchive<impl Read + Seek>, name: &str, half: bool) -> Result<Vec<f32>> {
    let mut bytes = Vec::new();
    weights.by_name(name)?.read_to_end(&mut bytes)?;
    Ok(if half {
        let (values, _) = bytes.as_chunks::<2>();
        values
            .iter()
            .map(|v| f16::from_le_bytes(*v).to_f32())
            .collect()
    } else {
        singles(&bytes)
    })
}

fn slice(weights: &mut File, start: u64, size: usize) -> Result<Vec<u8>> {
    let mut bytes = vec![0; size];
    weights.seek(SeekFrom::Start(start))?;
    weights.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn singles(bytes: &[u8]) -> Vec<f32> {
    let (values, _) = bytes.as_chunks::<4>();
    values.iter().map(|v| f32::from_le_bytes(*v)).collect()
}

fn transposed(values: &[f32], rows: usize, columns: usize) -> Result<Vec<u8>> {
    ensure!(
        values.len() == rows * columns,
        "tensor de tamanho inesperado"
    );
    let order = (0..columns).flat_map(|c| (0..rows).map(move |r| r * columns + c));
    Ok(floats(values, order))
}

fn floats(values: &[f32], order: impl Iterator<Item = usize>) -> Vec<u8> {
    order
        .take(values.len())
        .flat_map(|index| values[index].to_le_bytes())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transposes() {
        let values = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        // 2 linhas por 3 colunas.
        let expected: Vec<u8> = [1.0f32, 4.0, 2.0, 5.0, 3.0, 6.0]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        assert_eq!(transposed(&values, 2, 3).unwrap(), expected);
    }

    #[test]
    fn recipes_are_valid() {
        for package in Package::ESSENTIAL.into_iter().chain(Package::OPTIONAL) {
            let Some(recipe) = package.recipe() else {
                continue;
            };
            let mut kit = ZipArchive::new(Cursor::new(recipe)).unwrap();
            let recipe: Recipe =
                serde_json::from_reader(kit.by_name("recipe.json").unwrap()).unwrap();
            let graph: u64 = recipe
                .parts
                .iter()
                .map(|part| {
                    if let Part::Graph(size) = part {
                        *size
                    } else {
                        0
                    }
                })
                .sum();
            assert_eq!(graph, kit.by_name("graph.bin").unwrap().size());
            assert!(
                recipe
                    .sources()
                    .all(|source| source.url.starts_with("https://"))
            );
            assert_eq!(recipe.bytes(), package.bytes());
        }
    }
}
