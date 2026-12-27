use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use musie_audio::LIBRARY_HEADROOM;
use musie_domain::{SAMPLE_RATE, Stem};

const BLOCK: usize = 16_384;

/// Leitura de uma faixa da biblioteca direto do disco, um bloco por vez.
pub struct Source {
    pub stem: Stem,
    pub frames: usize,
    reader: hound::WavReader<BufReader<File>>,
    /// Dois blocos, para a emenda da repetição não reler o disco a cada quadro.
    blocks: [(usize, Vec<[f32; 2]>); 2],
    latest: usize,
}

impl Source {
    pub fn open(stem: Stem, path: &Path) -> Result<Self> {
        let reader = hound::WavReader::open(path)
            .with_context(|| format!("não foi possível abrir {}", path.display()))?;
        let spec = reader.spec();
        ensure!(
            spec.channels == 2 && spec.sample_rate == SAMPLE_RATE && spec.bits_per_sample == 16,
            "formato inesperado em {}",
            path.display()
        );
        Ok(Self {
            stem,
            frames: reader.duration() as usize,
            reader,
            blocks: [(usize::MAX, Vec::new()), (usize::MAX, Vec::new())],
            latest: 0,
        })
    }

    /// Fora dos limites da música o resultado é silêncio.
    pub fn read(&mut self, start: i64, output: &mut [[f32; 2]]) -> Result<()> {
        let mut done = 0;
        while done < output.len() {
            let position = start + done as i64;
            let left = output.len() - done;
            if position < 0 {
                let count = left.min(position.unsigned_abs() as usize);
                output[done..done + count].fill([0.0; 2]);
                done += count;
                continue;
            }
            let position = position as usize;
            if position >= self.frames {
                output[done..].fill([0.0; 2]);
                return Ok(());
            }
            let offset = position % BLOCK;
            let block = self.block(position / BLOCK)?;
            let count = left.min(block.len() - offset);
            output[done..done + count].copy_from_slice(&block[offset..offset + count]);
            done += count;
        }
        Ok(())
    }

    fn block(&mut self, index: usize) -> Result<&[[f32; 2]]> {
        if let Some(slot) = self.blocks.iter().position(|(cached, _)| *cached == index) {
            self.latest = slot;
            return Ok(&self.blocks[slot].1);
        }
        let slot = 1 - self.latest;
        let start = index * BLOCK;
        let count = BLOCK.min(self.frames - start);
        self.blocks[slot].0 = usize::MAX;
        self.reader.seek(start as u32)?;
        let mut samples = self.reader.samples::<i16>();
        let data = &mut self.blocks[slot].1;
        data.clear();
        for _ in 0..count {
            let mut frame = [0.0; 2];
            for value in &mut frame {
                let sample = samples.next().context("faixa incompleta no disco")??;
                *value = f32::from(sample) / 32_768.0 * LIBRARY_HEADROOM;
            }
            data.push(frame);
        }
        self.blocks[slot].0 = index;
        self.latest = slot;
        Ok(&self.blocks[slot].1)
    }
}
