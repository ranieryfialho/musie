use anyhow::bail;
use musie_model::Package;

/// `install` só termina bem se o modelo montado for idêntico ao original.
#[test]
#[ignore = "baixa 1,7 GB"]
fn installs_the_official_weights() {
    let dir = std::env::temp_dir().join(format!("musie-model-{}", std::process::id()));
    let results = Package::ESSENTIAL
        .into_iter()
        .chain(Package::OPTIONAL)
        .chain(Package::GRAPHICS);
    let results: Vec<_> = results
        .map(|package| {
            let mut last = 0.0;
            musie_model::install(package, &dir.join(package.name()), |progress| {
                assert!(progress >= last && progress <= 1.0);
                last = progress;
                Ok(())
            })
        })
        .collect();
    let stopped = musie_model::install(Package::Beats, &dir.join("cancelado"), |_| bail!("pare"));
    let files = std::fs::read_dir(&dir).unwrap().count();
    std::fs::remove_dir_all(&dir).unwrap();
    for result in results {
        result.unwrap();
    }
    assert!(stopped.is_err());
    assert_eq!(files, 6 + usize::from(Package::GRAPHICS.is_some()));
}
