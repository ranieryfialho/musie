//! Instala os modelos a partir dos pesos publicados pelos autores.
//!
//! O aplicativo não distribui os pesos. Ele leva só uma receita, criada por
//! `tools/export-models/make_recipe.py`, com o grafo ONNX e a posição de cada
//! tensor. O arquivo montado é conferido e sai sempre idêntico ao original.

use std::fs::{self, File};
use std::io::{BufWriter, Cursor, Read, Seek, SeekFrom, Write};
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use half::f16;
use musie_domain::Model;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use zip::ZipArchive;

/// Parte da barra de progresso reservada ao download.
const DOWNLOAD_SHARE: f64 = 0.95;

/// Modelo que o aplicativo baixa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Package {
    Separation(Model),
    Beats,
    Chords,
}

impl Package {
    /// Necessários para usar o aplicativo.
    pub const ESSENTIAL: [Self; 3] = [Self::Separation(Model::Htdemucs), Self::Beats, Self::Chords];
    pub const OPTIONAL: [Self; 1] = [Self::Separation(Model::ScnetXl)];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Separation(model) => model.name(),
            Self::Beats => "beats",
            Self::Chords => "chords",
        }
    }

    /// Tamanho do download.
    pub const fn bytes(self) -> u64 {
        match self {
            Self::Separation(Model::Htdemucs) => 84_141_911,
            Self::Separation(Model::ScnetXl) => 214_063_778,
            Self::Beats => 8_451_101,
            Self::Chords => 12_229_576,
        }
    }

    fn recipe(self) -> &'static [u8] {
        match self {
            Self::Separation(Model::Htdemucs) => include_bytes!("../htdemucs.recipe.zip"),
            Self::Separation(Model::ScnetXl) => include_bytes!("../scnet-xl.recipe.zip"),
            Self::Beats => include_bytes!("../beats.recipe.zip"),
            Self::Chords => include_bytes!("../chords.recipe.zip"),
        }
    }
}

#[derive(Deserialize)]
struct Recipe {
    url: String,
    bytes: u64,
    sha256: String,
    /// Pesos em meia precisão; senão, em precisão simples.
    half: bool,
    model_sha256: String,
    parts: Vec<Part>,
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
    let mut kit = ZipArchive::new(Cursor::new(package.recipe()))?;
    let recipe: Recipe = serde_json::from_reader(kit.by_name("recipe.json")?)?;
    fs::create_dir_all(target.parent().context("pasta de modelos inválida")?)?;

    let weights = target.with_extension("pesos.parcial");
    let partial = target.with_extension("parcial");
    let result = (|| {
        let mut done = 0;
        musie_net::download(&recipe.url, &recipe.sha256, &weights, &mut |count| {
            done += count;
            progress(done as f64 / recipe.bytes as f64 * DOWNLOAD_SHARE)
        })
        .context("não foi possível baixar o modelo")?;
        let mut weights = File::open(&weights)?;
        let file = File::create(&partial)?;
        assemble(&recipe, kit.by_name("graph.bin")?, &mut weights, &file)
            .context("não foi possível montar o modelo")?;
        file.sync_all()?;
        fs::rename(&partial, target)?;
        progress(1.0)
    })();
    let _ = fs::remove_file(&weights);
    let _ = fs::remove_file(&partial);
    result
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
            let mut kit = ZipArchive::new(Cursor::new(package.recipe())).unwrap();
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
            assert!(recipe.url.starts_with("https://"));
            assert_eq!(recipe.bytes, package.bytes());
        }
    }
}
