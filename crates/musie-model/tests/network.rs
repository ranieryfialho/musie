use anyhow::bail;
use musie_domain::Model;

/// `install` só termina bem se o modelo montado for idêntico ao original.
#[test]
#[ignore = "baixa 300 MB"]
fn installs_the_official_weights() {
    let dir = std::env::temp_dir().join(format!("musie-model-{}", std::process::id()));
    let results = Model::ALL.map(|model| {
        let mut last = 0.0;
        musie_model::install(model, &dir.join(model.name()), |progress| {
            assert!(progress >= last && progress <= 1.0);
            last = progress;
            Ok(())
        })
    });
    let stopped = musie_model::install(Model::Htdemucs, &dir.join("cancelado"), |_| bail!("pare"));
    let files = std::fs::read_dir(&dir).unwrap().count();
    std::fs::remove_dir_all(&dir).unwrap();
    for result in results {
        result.unwrap();
    }
    assert!(stopped.is_err());
    assert_eq!(files, 2);
}
