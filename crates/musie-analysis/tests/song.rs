//! Usa o ONNX Runtime instalado por `tools/setup-dev.sh` e os modelos baixados pelo aplicativo:
//! `cargo test -p musie-analysis -- --ignored`

use std::f32::consts::TAU;
use std::path::PathBuf;

use musie_analysis::{RATE, analyze};
use musie_domain::{Chord, Key, Quality};

const BPM: f64 = 100.0;
const BARS: usize = 16;

/// Dó, sol, lá menor e fá, um acorde por compasso, com bumbo, caixa e chimbal.
fn song() -> Vec<f32> {
    let beat = (60.0 / BPM * RATE as f64) as usize;
    let progression = [
        [48, 60, 64, 67],
        [43, 59, 62, 67],
        [45, 60, 64, 69],
        [41, 60, 65, 69],
    ];
    let mut noise = 1u32;
    (0..beat * 4 * BARS)
        .map(|i| {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = noise as f32 / u32::MAX as f32 - 0.5;
            let (index, seconds) = (i / beat, (i % beat) as f32 / RATE as f32);
            let mut sample = noise * (-seconds * 60.0).exp() * 0.15;
            if index % 2 == 0 {
                let strength = if index % 4 == 0 { 0.6 } else { 0.35 };
                sample += (seconds * 55.0 * TAU).sin() * (-seconds * 18.0).exp() * strength;
            } else {
                sample += noise * (-seconds * 22.0).exp() * 0.6;
            }
            let held = (i % (beat * 4)) as f32 / RATE as f32;
            for note in progression[index / 4 % 4] {
                let hz = 440.0 * 2f32.powf((note as f32 - 69.0) / 12.0);
                let voice: f32 = (1..5)
                    .map(|n| (held * hz * TAU * n as f32).sin() / (n * n) as f32)
                    .sum();
                sample += voice * (-held * 1.2).exp() * 0.09;
            }
            sample
        })
        .collect()
}

#[test]
#[ignore = "precisa do ONNX Runtime e dos modelos"]
fn recognizes_a_known_song() {
    let data = std::env::var_os("XDG_DATA_HOME").map_or_else(
        || PathBuf::from(std::env::var_os("HOME").unwrap()).join(".local/share"),
        PathBuf::from,
    );
    let data = data.join("musie");
    let analysis = analyze(
        &song(),
        &data.join("models/beats.onnx"),
        &data.join("models/chords-cnn.onnx"),
        &data.join("lib/libonnxruntime.so"),
        2,
    )
    .unwrap();

    assert!(
        (analysis.bpm.unwrap() - BPM).abs() < 0.5,
        "{:?}",
        analysis.bpm
    );
    assert_eq!(
        analysis.key,
        Some(Key {
            tonic: 0,
            minor: false
        })
    );
    assert!(analysis.beats.len() >= BARS * 4 - 2);
    let expected = [
        (0, Quality::Maj),
        (7, Quality::Maj),
        (9, Quality::Min),
        (5, Quality::Maj),
    ];
    let mut right = 0;
    for beat in &analysis.beats {
        let position = beat.time / 60.0 * BPM;
        let index = position.round();
        assert!((position - index).abs() < 0.04, "batida em {}", beat.time);
        assert_eq!(beat.downbeat, index as usize % 4 == 0, "batida {index}");
        let (root, quality) = expected[index as usize / 4 % 4];
        right += usize::from(beat.chord == Some(Chord { root, quality }));
    }
    assert!(
        right * 10 >= analysis.beats.len() * 9,
        "{right} acordes certos"
    );
}
