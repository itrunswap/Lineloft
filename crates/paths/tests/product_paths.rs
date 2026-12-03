use std::{error::Error, fs};

#[test]
fn custom_profile_contains_all_product_state() -> Result<(), Box<dyn Error>> {
    let directory = std::env::temp_dir().join(format!("lineloft-paths-{}", std::process::id()));
    fs::create_dir(&directory)?;
    let directory_text = directory.to_str().ok_or("test directory is not UTF-8")?;
    let root = paths::set_custom_data_dir(directory_text);
    for path in [
        paths::config_dir(),
        paths::data_dir(),
        paths::state_dir(),
        paths::temp_dir(),
        paths::logs_dir(),
        paths::log_file(),
        paths::database_dir(),
        paths::extensions_dir(),
        paths::languages_dir(),
        paths::remote_servers_dir(),
        paths::debug_adapters_dir(),
    ] {
        assert!(
            path.starts_with(root),
            "{} escaped {}",
            path.display(),
            root.display()
        );
    }
    assert_eq!(paths::local_settings_folder_name(), ".lineloft");
    assert_eq!(
        paths::local_settings_file_relative_path().as_unix_str(),
        ".lineloft/settings.json"
    );
    assert_eq!(
        paths::local_tasks_file_relative_path().as_unix_str(),
        ".lineloft/tasks.json"
    );
    assert_eq!(
        paths::local_debug_file_relative_path().as_unix_str(),
        ".lineloft/debug.json"
    );
    fs::remove_dir(&directory)?;
    Ok(())
}
