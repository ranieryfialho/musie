use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, FromSample, SampleFormat, SizedSample, StreamConfig};

use crate::feed::Feed;

pub struct Device {
    device: cpal::Device,
    config: StreamConfig,
    format: SampleFormat,
}

impl Device {
    /// Prefere 44,1 kHz, para não converter; senão usa a taxa padrão da placa.
    pub fn default(preferred_rate: u32) -> Result<Self> {
        let device = cpal::default_host()
            .default_output_device()
            .context("nenhuma saída de som encontrada")?;
        let supports = |format: SampleFormat| {
            matches!(
                format,
                SampleFormat::F32 | SampleFormat::I16 | SampleFormat::I32
            )
        };
        let exact = device
            .supported_output_configs()
            .ok()
            .into_iter()
            .flatten()
            .filter(|range| range.channels() == 2 && supports(range.sample_format()))
            .filter_map(|range| range.try_with_sample_rate(preferred_rate))
            .max_by_key(|config| match config.sample_format() {
                SampleFormat::F32 => 2,
                SampleFormat::I32 => 1,
                _ => 0,
            });
        let chosen = match exact {
            Some(config) => config,
            None => device
                .default_output_config()
                .context("a saída de som não está disponível")?,
        };
        Ok(Self {
            device,
            format: chosen.sample_format(),
            config: chosen.config(),
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.config.sample_rate
    }

    /// `make_feed` pode ser chamado de novo se a placa recusar o buffer curto.
    pub fn start(
        &self,
        mut make_feed: impl FnMut() -> Feed,
        lost: &Arc<AtomicBool>,
    ) -> Result<cpal::Stream> {
        let mut failure = None;
        for buffer_size in [BufferSize::Fixed(1024), BufferSize::Default] {
            let config = StreamConfig {
                buffer_size,
                ..self.config
            };
            let feed = make_feed();
            let lost = Arc::clone(lost);
            let result = match self.format {
                SampleFormat::F32 => self.build::<f32>(config, feed, lost),
                SampleFormat::I16 => self.build::<i16>(config, feed, lost),
                SampleFormat::I32 => self.build::<i32>(config, feed, lost),
                other => bail!("formato de saída não suportado: {other}"),
            };
            match result {
                Ok(stream) => return Ok(stream),
                Err(error) => failure = Some(error),
            }
        }
        Err(failure.context("saída de som indisponível")?)
    }

    fn build<T: SizedSample + FromSample<f32>>(
        &self,
        config: StreamConfig,
        mut feed: Feed,
        lost: Arc<AtomicBool>,
    ) -> Result<cpal::Stream> {
        let channels = config.channels as usize;
        let rate = config.sample_rate;
        let stream = self.device.build_output_stream(
            config,
            move |data: &mut [T], info| {
                data.fill(T::EQUILIBRIUM);
                let times = info.timestamp();
                let delay = times.playback.duration_since(times.callback);
                feed.play(data.len() / channels, delay, rate, |index, frame| {
                    let target = &mut data[index * channels..][..channels];
                    if let [mono] = target {
                        *mono = T::from_sample((frame[0] + frame[1]) / 2.0);
                    } else {
                        target[0] = T::from_sample(frame[0]);
                        target[1] = T::from_sample(frame[1]);
                    }
                });
            },
            move |error: cpal::Error| {
                use cpal::ErrorKind::{DeviceChanged, RealtimeDenied, Xrun};
                if !matches!(error.kind(), DeviceChanged | RealtimeDenied | Xrun) {
                    lost.store(true, Ordering::Release);
                }
            },
            None,
        )?;
        stream.play()?;
        Ok(stream)
    }
}
