//! Usa a internet: `cargo test --release -p musie-import -- --ignored --nocapture`

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use musie_import::{Downloaded, Link, Toolbox, resolve};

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
    let found = resolve(&link, &tools).unwrap();
    println!("{found:#?}");
    let expected = found.song.duration.unwrap();
    assert!((found.videos[0].duration.unwrap() - expected).abs() < 5.0);

    assert!(resolve(&Link::YouTube("aaaaaaaaaaa".into()), &tools).is_err());

    // Curta da Blender Foundation, com licença Creative Commons.
    let link = Link::parse("https://youtu.be/SkVqJ1SGeL0").unwrap();
    let video = resolve(&link, &tools).unwrap().videos.remove(0);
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
