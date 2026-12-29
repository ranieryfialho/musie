//! Escolha entre a placa de vídeo e o processador.
//!
//! A placa só fica com o trabalho depois de provar, em trechos da própria
//! música, que acerta e que é mais rápida. Alguns drivers devolvem ruído em vez
//! de erro quando um limite deles é ultrapassado.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use musie_domain::{Model, Place, Refusal};
use ort::environment::Environment;
use ort::memory::DeviceType;
use ort::session::Session;
use ort::session::builder::{AutoDevicePolicy, GraphOptimizationLevel};
use ort::value::TensorRef;

const NO_CARD: &str = "nenhuma placa compatível";
const PROVIDER: &str = "WebGpuExecutionProvider";

/// Camadas LSTM do SCNet, que calculam um passo por vez. Na placa são três vezes mais
/// lentas que no processador e esgotam 8 GB de memória de vídeo.
fn steps_on_processor(model: Model) -> Option<String> {
    let names = || (1..16).map(|index| format!("\nnode_lstm_{index}__2"));
    match model {
        Model::Htdemucs | Model::Instruments => None,
        Model::ScnetXl => Some(
            std::iter::once("node_lstm__2".to_owned())
                .chain(names())
                .collect(),
        ),
    }
}

/// Diferença aceita entre a placa e o processador, em fração da energia. É a
/// proporção de 40 dB: inaudível, e bem acima do arredondamento.
const TOLERANCE: f64 = 1e-4;

/// Entrada de um trecho: a onda, usada só pelo htdemucs, e o espectro.
#[derive(Clone, Copy)]
pub struct Input<'a> {
    pub wave: &'a [f32],
    pub spectrum: &'a [f32],
    pub bins: usize,
    pub frames: usize,
}

#[derive(Debug, PartialEq)]
pub struct Output {
    /// Parte já em forma de onda. Vazia se o modelo não tiver.
    pub wave: Vec<f32>,
    pub spectrum: Vec<f32>,
}

pub trait Device {
    fn run(&mut self, input: Input) -> Result<Output>;
}

/// Etapas da placa de vídeo.
enum Graphics<D> {
    Off,
    /// Ainda não rodou nenhum trecho.
    Untested(D),
    /// Acertou o primeiro, que não vale para medir o tempo: inclui a preparação.
    Correct(D, Duration),
    Chosen(D),
}

pub struct Runner<D, L> {
    load_processor: L,
    processor: Option<D>,
    graphics: Graphics<D>,
    place: Place,
}

impl<D: Device, L: FnMut() -> Result<D>> Runner<D, L> {
    pub fn new(mut load_processor: L) -> Result<Self> {
        Ok(Self {
            processor: Some(load_processor()?),
            load_processor,
            graphics: Graphics::Off,
            place: Place::Processor,
        })
    }

    pub fn try_graphics(&mut self, device: D) {
        self.graphics = Graphics::Untested(device);
        self.place = Place::Testing;
    }

    pub fn refuse(&mut self, reason: Refusal) {
        self.graphics = Graphics::Off;
        self.place = Place::Refused(reason);
    }

    pub fn place(&self) -> Place {
        self.place
    }

    fn failed(&mut self, error: &anyhow::Error) {
        eprintln!("a placa de vídeo falhou; usando o processador: {error:#}");
        self.refuse(reason(error));
    }

    pub fn run(&mut self, input: Input) -> Result<Output> {
        match std::mem::replace(&mut self.graphics, Graphics::Off) {
            Graphics::Off => self.on_processor(input),
            Graphics::Untested(mut device) => {
                let started = Instant::now();
                let expected = self.on_processor(input)?;
                let limit = started.elapsed();
                match device.run(input) {
                    Ok(output) if similar(&expected, &output) => {
                        self.graphics = Graphics::Correct(device, limit);
                    }
                    Ok(_) => self.refuse(Refusal::Wrong),
                    Err(error) => self.failed(&error),
                }
                Ok(expected)
            }
            Graphics::Correct(mut device, limit) => {
                let started = Instant::now();
                match checked(&mut device, input) {
                    Ok(output) => {
                        if started.elapsed() < limit {
                            self.graphics = Graphics::Chosen(device);
                            self.place = Place::Graphics;
                            self.processor = None;
                        } else {
                            self.refuse(Refusal::Slower);
                        }
                        Ok(output)
                    }
                    Err(error) => {
                        self.failed(&error);
                        drop(device);
                        self.on_processor(input)
                    }
                }
            }
            Graphics::Chosen(mut device) => match checked(&mut device, input) {
                Ok(output) => {
                    self.graphics = Graphics::Chosen(device);
                    Ok(output)
                }
                Err(error) => {
                    self.failed(&error);
                    drop(device);
                    self.on_processor(input)
                }
            },
        }
    }

    fn on_processor(&mut self, input: Input) -> Result<Output> {
        let device = match &mut self.processor {
            Some(device) => device,
            empty => empty.insert((self.load_processor)()?),
        };
        device.run(input)
    }
}

/// Quando falta memória, o componente não diz isso no erro: só reclama depois, do
/// bloco que não conseguiu reservar.
fn reason(error: &anyhow::Error) -> Refusal {
    let text = format!("{error:#}").to_lowercase();
    let signs = ["invalid buffer", "out_of_device_memory", "out of memory"];
    if signs.iter().any(|sign| text.contains(sign)) {
        Refusal::Memory
    } else {
        Refusal::Failed
    }
}

fn checked(device: &mut impl Device, input: Input) -> Result<Output> {
    let output = device.run(input)?;
    let mut values = output.wave.iter().chain(&output.spectrum);
    ensure!(values.all(|v| v.is_finite()), "resultado inválido");
    Ok(output)
}

fn similar(expected: &Output, actual: &Output) -> bool {
    close(&expected.wave, &actual.wave) && close(&expected.spectrum, &actual.spectrum)
}

fn close(expected: &[f32], actual: &[f32]) -> bool {
    if expected.len() != actual.len() {
        return false;
    }
    let (mut energy, mut error) = (0.0, 0.0);
    for (a, b) in expected.iter().zip(actual) {
        let (a, b) = (f64::from(*a), f64::from(*b));
        energy += a * a;
        error += (a - b) * (a - b);
    }
    // A folga por amostra evita reprovar a placa por um trecho em silêncio.
    error <= energy * TOLERANCE + expected.len() as f64 * 1e-10
}

/// Um modelo carregado no ONNX Runtime.
pub struct Loaded {
    model: Model,
    session: Session,
}

impl Device for Loaded {
    fn run(&mut self, input: Input) -> Result<Output> {
        let shape = [1, 4, input.bins, input.frames];
        let spectrum = TensorRef::from_array_view((shape, input.spectrum))?;
        let outputs = match self.model {
            Model::Htdemucs | Model::Instruments => self.session.run(ort::inputs![
                "mix" => TensorRef::from_array_view(([1, 2, input.wave.len() / 2], input.wave))?,
                "spec" => spectrum,
            ])?,
            Model::ScnetXl => self.session.run(ort::inputs!["spec" => spectrum])?,
        };
        let read = |name: &str| -> Result<Vec<f32>> {
            Ok(outputs[name].try_extract_tensor::<f32>()?.1.to_vec())
        };
        Ok(Output {
            wave: match self.model {
                Model::Htdemucs | Model::Instruments => read("wave_out")?,
                Model::ScnetXl => Vec::new(),
            },
            spectrum: read("spec_out")?,
        })
    }
}

/// O que é preciso para carregar o modelo.
pub struct Loader {
    pub environment: Environment,
    pub model: Model,
    pub path: PathBuf,
    pub threads: usize,
}

impl Loader {
    pub fn processor(&self) -> Result<Loaded> {
        self.load(|builder| {
            Ok(builder
                .with_execution_providers([ort::ep::CPU::default()
                    .with_arena_allocator(false)
                    .build()])
                .map_err(ort::Error::<()>::from)?)
        })
    }

    /// `library` é o componente que dá acesso à placa de vídeo.
    pub fn graphics(&self, library: &Path) -> Result<Loaded> {
        self.environment.register_ep_library("webgpu", library)?;
        let device = self
            .environment
            .devices()
            .find(|device| {
                device.ep().is_ok_and(|name| name == PROVIDER)
                    && device.hardware_device().ty() == DeviceType::GPU
            })
            .with_context(|| {
                let found: Vec<_> = self
                    .environment
                    .devices()
                    .map(|device| {
                        let kind = device.hardware_device().ty();
                        format!("{} ({kind:?})", device.ep().unwrap_or_default())
                    })
                    .collect();
                format!("{NO_CARD}; encontrado: {}", found.join(", "))
            })?;
        // Em notebooks com duas placas, a mais rápida.
        let mut options = vec![(
            format!("{PROVIDER}.powerPreference"),
            "high-performance".to_owned(),
        )];
        if let Some(names) = steps_on_processor(self.model) {
            options.push((format!("{PROVIDER}.forceCpuNodeNames"), names));
        }
        self.load(|builder| {
            Ok(builder
                .with_devices([device], Some(&options))
                .map_err(ort::Error::<()>::from)?)
        })
    }

    fn load(
        &self,
        configure: impl FnOnce(
            ort::session::builder::SessionBuilder,
        ) -> Result<ort::session::builder::SessionBuilder>,
    ) -> Result<Loaded> {
        let builder = Session::builder(&self.environment)?
            // Sem isto, no macOS o "processador" seria o CoreML: vinte vezes mais lento nestes
            // modelos e com arredondamento diferente, que reprovaria a placa.
            .with_auto_device(AutoDevicePolicy::PreferCPU)
            .map_err(ort::Error::<()>::from)?
            .with_optimization_level(GraphOptimizationLevel::All)
            .map_err(ort::Error::<()>::from)?
            .with_intra_threads(self.threads)
            .map_err(ort::Error::<()>::from)?
            // Sem reaproveitar blocos, o pico de memória cai pela metade e o tempo sobe uns 8%.
            .with_memory_pattern(false)
            .map_err(ort::Error::<()>::from)?;
        let session = configure(builder)?
            .commit_from_file(&self.path)
            .with_context(|| {
                format!("não foi possível carregar o modelo {}", self.path.display())
            })?;
        Ok(Loaded {
            model: self.model,
            session,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Devolve `value`, ou erro se for `None`, depois de `delay` milissegundos.
    struct Fake(Vec<Option<f32>>, u64);

    impl Device for Fake {
        fn run(&mut self, _: Input) -> Result<Output> {
            std::thread::sleep(Duration::from_millis(self.1));
            let value = if self.0.len() > 1 {
                self.0.remove(0)
            } else {
                self.0[0]
            };
            Ok(Output {
                wave: Vec::new(),
                spectrum: vec![value.context("falha simulada")?; 8],
            })
        }
    }

    /// Resultado de quatro trechos e se terminou na placa. O processador sempre devolve 1.
    fn separate(graphics: Fake, processor_delay: u64) -> (Vec<f32>, Place) {
        let mut runner = Runner::new(|| Ok(Fake(vec![Some(1.0)], processor_delay))).unwrap();
        runner.try_graphics(graphics);
        let input = Input {
            wave: &[],
            spectrum: &[],
            bins: 0,
            frames: 0,
        };
        let values = (0..4)
            .map(|_| runner.run(input).unwrap().spectrum[0])
            .collect();
        (values, runner.place())
    }

    const ALMOST: f32 = 1.001;

    #[test]
    fn chooses_a_fast_and_correct_card() {
        let (values, place) = separate(Fake(vec![Some(ALMOST)], 0), 60);
        assert_eq!(values, [1.0, ALMOST, ALMOST, ALMOST]);
        assert_eq!(place, Place::Graphics);
    }

    #[test]
    fn refuses_a_slow_card() {
        let (values, place) = separate(Fake(vec![Some(ALMOST)], 40), 0);
        assert_eq!(values, [1.0, ALMOST, 1.0, 1.0]);
        assert_eq!(place, Place::Refused(Refusal::Slower));
    }

    #[test]
    fn refuses_a_card_that_returns_noise() {
        for (wrong, reason) in [
            (Some(1.2), Refusal::Wrong),
            (Some(f32::NAN), Refusal::Wrong),
            (None, Refusal::Failed),
        ] {
            let (values, place) = separate(Fake(vec![wrong], 0), 60);
            assert_eq!(values, [1.0; 4]);
            assert_eq!(place, Place::Refused(reason));
        }
    }

    #[test]
    fn a_card_that_fails_midway_does_not_lose_the_song() {
        for wrong in [Some(f32::NAN), None] {
            let good = Some(ALMOST);
            let (values, place) = separate(Fake(vec![good, good, wrong], 0), 60);
            assert_eq!(values, [1.0, ALMOST, 1.0, 1.0]);
            assert_eq!(place, Place::Refused(Refusal::Failed));
        }
    }

    #[test]
    fn recognizes_lack_of_memory() {
        let error = "WebGPU error scope failed. type=2. [Invalid Buffer (unlabeled)] is invalid";
        assert_eq!(reason(&anyhow::anyhow!(error)), Refusal::Memory);
        assert_eq!(reason(&anyhow::anyhow!("device lost")), Refusal::Failed);
    }

    #[test]
    fn silence_is_similar_to_silence() {
        assert!(close(&[0.0; 4], &[1e-6; 4]));
        assert!(!close(&[0.0; 4], &[0.1; 4]));
    }

    /// Roda um trecho na placa e mostra a diferença. Também serve com uma placa
    /// simulada, que é lenta mas passa pelos mesmos arquivos.
    #[test]
    #[ignore = "requer MUSIE_TEST_RUNTIME, MUSIE_TEST_GRAPHICS e MUSIE_TEST_MODEL"]
    fn runs_on_the_real_card() {
        let path = |name| PathBuf::from(std::env::var_os(name).expect(name));
        let loader = Loader {
            environment: ort::init_from(path("MUSIE_TEST_RUNTIME"))
                .unwrap()
                .build()
                .unwrap(),
            model: Model::Htdemucs,
            path: path("MUSIE_TEST_MODEL"),
            threads: 0,
        };
        let noise = |size: usize| -> Vec<f32> {
            (0..size)
                .map(|i| ((i * 7919) % 2003) as f32 / 1e4 - 0.1)
                .collect()
        };
        let (wave, spectrum) = (noise(2 * 343_980), noise(4 * 2048 * 336));
        let input = Input {
            wave: &wave,
            spectrum: &spectrum,
            bins: 2048,
            frames: 336,
        };
        let mut processor = loader.processor().unwrap();
        let started = Instant::now();
        let expected = processor.run(input).unwrap();
        let elapsed = started.elapsed();
        println!("processador: {elapsed:?}");
        // As máquinas do GitHub levam até 15 s em um trecho de 8 s de música.
        assert!(elapsed < Duration::from_secs(40), "lento demais");
        drop(processor);
        let mut card = match loader.graphics(&path("MUSIE_TEST_GRAPHICS")) {
            Err(error) if error.to_string().starts_with(NO_CARD) => {
                println!("não testado: {error}");
                return;
            }
            card => card.unwrap(),
        };
        let started = Instant::now();
        let output = card.run(input).unwrap();
        println!(
            "igual ao processador: {}, em {:?}",
            similar(&expected, &output),
            started.elapsed()
        );
    }
}
