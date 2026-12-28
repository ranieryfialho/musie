//! Usa a internet: `cargo test --release -p musie-import -- --ignored --nocapture`

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use musie_import::{Downloaded, Found, Link, Resolution, Toolbox, resolve};

fn song(link: &Link, tools: &Toolbox) -> Resolution {
    match resolve(link, tools).unwrap() {
        Found::Song(song) => song,
        Found::Playlist(_) => panic!("deveria ser uma música"),
    }
}

#[test]
#[ignore = "usa a internet"]
fn installs_resolves_and_downloads() {
    let kept = std::env::var_os("MUSIE_TOOLS_DIR").map(PathBuf::from);
    let root = std::env::temp_dir().join(format!("musie-links-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let tools = Toolbox::new(kept.unwrap_or_else(|| root.join("tools")));
    tools.install(|_| Ok(())).unwrap();
    assert!(tools.ready());

    let link = Link::parse("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC").unwrap();
    let found = song(&link, &tools);
    println!("{found:#?}");
    let expected = found.song.duration.unwrap();
    assert!((found.videos[0].duration.unwrap() - expected).abs() < 5.0);

    // Curtas da Blender Foundation e um álbum.
    for link in [
        "https://www.youtube.com/playlist?list=PL6B3937A5D230E335",
        "https://open.spotify.com/album/4aawyAB9vmqN3uQ7FjRGTy",
    ] {
        let Found::Playlist(list) = resolve(&Link::parse(link).unwrap(), &tools).unwrap() else {
            panic!("deveria ser uma playlist");
        };
        println!(
            "{}: {} músicas, {:?}",
            list.name,
            list.tracks.len(),
            list.tracks[0]
        );
        assert!(list.tracks.len() > 10);
        assert!(list.tracks.iter().all(|track| track.duration.is_some()));
    }

    assert!(resolve(&Link::YouTube("aaaaaaaaaaa".into()), &tools).is_err());

    // Curta da Blender Foundation, com licença Creative Commons.
    let link = Link::parse("https://youtu.be/SkVqJ1SGeL0").unwrap();
    let video = song(&link, &tools).videos.remove(0);
    println!("{video:?}");
    let cancelled = AtomicBool::new(false);
    let result = tools.download(&video.id, &root, &cancelled, |_| {
        cancelled.store(true, Ordering::Relaxed)
    });
    assert!(matches!(result.unwrap(), Downloaded::Cancelled));

    let mut last = 0.0;
    let running = AtomicBool::new(false);
    let Downloaded::File(path) = tools
        .download(&video.id, &root, &running, |p| last = p)
        .unwrap()
    else {
        panic!("não deveria cancelar");
    };
    println!("{} bytes", path.metadata().unwrap().len());
    assert!((last - 1.0).abs() < 1e-6);
    let audio = musie_audio::load(&path, 44_100).unwrap();
    println!("{:.1} s", audio.frames() as f64 / 44_100.0);
    assert!(audio.frames() > 44_100 * 60);
    std::fs::remove_dir_all(&root).unwrap();
}
