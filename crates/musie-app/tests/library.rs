//! Fluxo completo com o modelo real. Requer `tools/setup-dev.sh`, o worker compilado
//! em release e uma música em `MUSIE_TEST_SONG`:
//! `cargo test --release -p musie-app -- --ignored`

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use musie_app::{ExportOptions, Imported, Library, Plan, RUNTIME, Tools, data_dir, export};
use musie_domain::{Line, Mix, Model, Stem, Transcriber};
use musie_model::Package;

fn link(from: &Path, to: &Path) {
    if from.is_file() {
        return std::fs::hard_link(from, to)
            .or_else(|_| std::fs::copy(from, to).map(|_| ()))
            .unwrap();
    }
    std::fs::create_dir(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        link(&entry.path(), &to.join(entry.file_name()));
    }
}

#[test]
#[ignore = "usa o modelo real"]
fn imports_once_and_exports() {
    let song = PathBuf::from(std::env::var("MUSIE_TEST_SONG").expect("defina MUSIE_TEST_SONG"));
    let data = data_dir().unwrap();
    let root = std::env::temp_dir().join(format!("musie-library-{}", std::process::id()));
    // Os modelos ficam na pasta de dados, para não baixar a cada teste.
    let installed = Library::open(&data).unwrap();
    // O componente de vídeo entra mesmo sem placa, para conferir o download.
    let packages: Vec<_> = Package::ESSENTIAL
        .into_iter()
        .chain([Package::Separation(Model::Instruments)])
        .chain(Package::GRAPHICS)
        .collect();
    installed.install(&packages, |_| Ok(())).unwrap();
    let library = Library::open(&root).unwrap();
    std::fs::create_dir_all(root.join("models")).unwrap();
    for package in packages {
        link(&installed.model_path(package), &library.model_path(package));
    }
    let tools = Tools {
        worker: Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/release/musie-worker")
            .with_extension(std::env::consts::EXE_EXTENSION),
        runtime: data.join("lib").join(RUNTIME),
    };

    let plan = |split| Plan {
        model: Model::Htdemucs,
        split,
    };
    let already = AtomicBool::new(true);
    let result = library
        .import(&song, None, plan(false), &tools, &already, |_, _| {})
        .unwrap();
    assert!(matches!(result, Imported::Cancelled));
    assert_eq!(std::fs::read_dir(root.join("songs")).unwrap().count(), 0);

    let running = AtomicBool::new(false);
    let Imported::Added(added) = library
        .import(&song, None, plan(false), &tools, &running, |_, _| {})
        .unwrap()
    else {
        panic!("deveria ser nova");
    };
    println!("{added:?}");
    assert_eq!(
        musie_audio::tags(&song)
            .title
            .as_ref()
            .unwrap_or(&added.title),
        &added.title
    );
    let again = library
        .import(&song, None, plan(false), &tools, &running, |_, _| {})
        .unwrap();
    assert!(matches!(again, Imported::AlreadyThere(song) if song == added));
    let peaks = library.peaks(&added.id).unwrap();
    assert!((peaks.len() as f64 / 4.0 / 50.0 - added.duration).abs() < 0.05);

    assert_eq!(library.analysis(&added.id).unwrap(), None);
    let analysis = library
        .analyze(&added.id, &tools, &running)
        .unwrap()
        .unwrap();
    println!("{:?} {:?}", analysis.bpm, analysis.key);
    assert!(!analysis.beats.is_empty());
    assert_eq!(library.analysis(&added.id).unwrap(), Some(analysis.clone()));

    let small = Transcriber::Small;
    let transcribe =
        |cancelled| library.transcribe(&added.id, small, None, &tools, cancelled, |_| {});
    assert_eq!(transcribe(&already).unwrap(), None);
    let mut lyrics = transcribe(&running).unwrap().unwrap();
    println!("{lyrics:?}");
    assert_eq!(library.lyrics(&added.id).unwrap(), Some(lyrics.clone()));
    let line = |text: &str| Line {
        start: 1.0,
        end: 2.0,
        text: text.into(),
    };
    lyrics.lines = vec![line(" corrigida "), line("  ")];
    let saved = library.save_lyrics(&added.id, lyrics).unwrap();
    assert_eq!(saved.lines, [line("corrigida")]);
    assert_eq!(library.lyrics(&added.id).unwrap(), Some(saved));

    let stems = library.stems(&added.id);
    let mix = Mix {
        speed: 0.5,
        semitones: 2.0,
        ..Mix::default()
    };
    let cases = [
        ("original.wav", Some(Stem::Drums), false, 1.0),
        ("alterada.mp3", Some(Stem::Drums), true, 2.0),
        ("mix.wav", None, true, 2.0),
    ];
    for (name, stem, apply_changes, factor) in cases {
        let target = root.join(name);
        let started = std::time::Instant::now();
        let options = ExportOptions {
            stem,
            apply_changes,
            apply_effects: false,
        };
        export(
            &stems,
            analysis.beats.clone(),
            &mix,
            &options,
            &target,
            |_| {},
        )
        .unwrap();
        let audio = musie_audio::load(&target, 44_100).unwrap();
        let seconds = audio.frames() as f64 / 44_100.0;
        println!(
            "{name}: {seconds:.2} s de áudio em {:.2} s",
            started.elapsed().as_secs_f64()
        );
        assert!(
            (seconds - added.duration * factor).abs() < 0.1,
            "{name}: {seconds}"
        );
    }

    let others = |library: &Library| {
        let mut sum = Vec::new();
        for (stem, path) in library.stems(&added.id) {
            if matches!(stem, Stem::Guitar | Stem::Piano | Stem::Other) {
                let audio = musie_audio::load(&path, 44_100).unwrap();
                sum.resize(audio.frames(), 0.0);
                for (sum, value) in sum.iter_mut().zip(&audio.channels[0]) {
                    *sum += value;
                }
            }
        }
        sum
    };
    let before = others(&library);
    let split = library
        .import(&song, None, plan(true), &tools, &already, |_, _| {})
        .unwrap();
    assert!(matches!(split, Imported::Cancelled));
    assert_eq!(library.stems(&added.id).len(), 4);
    let split = library
        .import(&song, None, plan(true), &tools, &running, |_, _| {})
        .unwrap();
    assert!(matches!(split, Imported::Added(song) if song.split));
    assert_eq!(library.stems(&added.id).len(), 6);
    assert_eq!(library.mix(&added.id).unwrap().tracks.len(), 6);
    assert_eq!(library.peaks(&added.id).unwrap().len(), peaks.len() / 4 * 6);
    // Somadas, as três faixas são a que foi dividida.
    let after = others(&library);
    assert_eq!(before.len(), after.len());
    let difference = |(a, b): (&f32, &f32)| (a - b).abs();
    let worst = before
        .iter()
        .zip(&after)
        .map(difference)
        .fold(0.0, f32::max);
    assert!(worst < 1e-3, "{worst}");
    let again = library
        .import(&song, None, plan(false), &tools, &running, |_, _| {})
        .unwrap();
    assert!(matches!(again, Imported::AlreadyThere(song) if song.split));

    library.remove(&added.id).unwrap();
    assert!(library.songs().unwrap().is_empty());
    // O Windows não apaga o banco enquanto ele está aberto.
    drop(library);
    std::fs::remove_dir_all(&root).unwrap();
}
