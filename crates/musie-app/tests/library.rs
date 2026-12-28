//! Fluxo completo com o modelo real. Requer `tools/setup-dev.sh`, o worker compilado
//! em release e uma música em `MUSIE_TEST_SONG`:
//! `cargo test --release -p musie-app -- --ignored`

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use musie_app::{ExportOptions, Imported, Library, Tools, export};
use musie_domain::{Line, Mix, Model, Stem, Transcriber};
use musie_model::Package;

#[test]
#[ignore = "usa o modelo real"]
fn imports_once_and_exports() {
    let song = PathBuf::from(std::env::var("MUSIE_TEST_SONG").expect("defina MUSIE_TEST_SONG"));
    let data = PathBuf::from(std::env::var("HOME").unwrap()).join(".local/share/musie");
    let root = std::env::temp_dir().join(format!("musie-library-{}", std::process::id()));
    let library = Library::open(&root).unwrap();
    std::fs::create_dir_all(root.join("models")).unwrap();
    for package in Package::ESSENTIAL {
        let installed = data.join("models").join(package.file_name());
        std::os::unix::fs::symlink(installed, library.model_path(package)).unwrap();
    }
    let tools = Tools {
        worker: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/release/musie-worker"),
        runtime: data.join("lib/libonnxruntime.so"),
    };

    let already = AtomicBool::new(true);
    let result = library
        .import(&song, None, Model::Htdemucs, &tools, &already, |_| {})
        .unwrap();
    assert!(matches!(result, Imported::Cancelled));
    assert_eq!(std::fs::read_dir(root.join("songs")).unwrap().count(), 0);

    let running = AtomicBool::new(false);
    let Imported::Added(added) = library
        .import(&song, None, Model::Htdemucs, &tools, &running, |_| {})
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
        .import(&song, None, Model::Htdemucs, &tools, &running, |_| {})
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

    library.remove(&added.id).unwrap();
    assert!(library.songs().unwrap().is_empty());
    std::fs::remove_dir_all(&root).unwrap();
}
