use std::path::PathBuf;

use anyhow::Result;
use collections::HashMap;
pub use ipc_channel::ipc;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct IpcHandshake {
    pub requests: ipc::IpcSender<CliRequest>,
    pub responses: ipc::IpcReceiver<CliResponse>,
}

/// Controls how CLI paths are opened — whether to reuse existing windows,
/// create new ones, or add to the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OpenBehavior {
    /// Consult the user's `cli_default_open_behavior` setting.
    #[default]
    Default,
    /// Always create a new window. No matching against existing worktrees.
    /// Corresponds to `lineloft -n`.
    AlwaysNew,
    /// Create a new window unless opening a subpath of an existing project.
    PreferNewWindow,
    /// Match broadly including subdirectories, and fall back to any existing
    /// window if no worktree matched. Corresponds to `lineloft -a`.
    Add,
    /// Open directories as a new workspace in the current Lineloft window's sidebar.
    /// Reuse existing windows for files in open worktrees.
    /// Corresponds to `lineloft -e`.
    ExistingWindow,
    /// New window for directories, reuse existing window for files in open
    /// worktrees. The classic pre-sidebar behavior.
    /// Corresponds to `lineloft --classic`.
    Classic,
    /// Replace the content of an existing window with a new workspace.
    /// Corresponds to `lineloft -r`.
    Reuse,
}

/// The setting-level enum for configuring default behavior. This only has
/// two values because the other modes are always explicitly requested via
/// CLI flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CliBehaviorSetting {
    /// Open directories as a new workspace in the current Lineloft window's sidebar.
    ExistingWindow,
    /// Open paths in a new window unless they are subpaths of an existing project.
    NewWindow,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum CliRequest {
    Open {
        paths: Vec<String>,
        urls: Vec<String>,
        diff_paths: Vec<[String; 2]>,
        diff_all: bool,
        wsl: Option<String>,
        wait: bool,
        #[serde(default)]
        open_behavior: OpenBehavior,
        env: Option<HashMap<String, String>>,
        user_data_dir: Option<String>,
        dev_container: bool,
        #[serde(default)]
        cwd: Option<PathBuf>,
    },
    SetOpenBehavior {
        behavior: CliBehaviorSetting,
    },
}

#[derive(Debug, Serialize, Deserialize)]
pub enum CliResponse {
    Ping,
    Stdout { message: String },
    Stderr { message: String },
    Exit { status: i32 },
    PromptOpenBehavior,
}

/// When Lineloft started not as an *.app but as a binary (e.g. local development),
/// there's a possibility to tell it to behave "regularly".
///
/// Note that in the main lineloft binary, this variable is unset after it's read for the first time,
/// therefore it should always be accessed through the `FORCE_CLI_MODE` static.
pub const FORCE_CLI_MODE_ENV_VAR_NAME: &str = "LINELOFT_FORCE_CLI_MODE";

/// Identifies a Windows instance without forwarding custom-profile requests to another profile.
/// `custom_data_directory` must be the canonical path returned by `paths::set_custom_data_dir`.
#[cfg(target_os = "windows")]
pub fn windows_instance_identifier(
    application_identifier: &str,
    custom_data_directory: Option<&std::path::Path>,
) -> String {
    use sha2::{Digest as _, Sha256};
    use std::os::windows::ffi::OsStrExt as _;

    let Some(directory) = custom_data_directory else {
        // Keep the default profile's name compatible with already running installations.
        return application_identifier.to_owned();
    };
    let mut digest = Sha256::new();
    for character in directory.as_os_str().encode_wide() {
        digest.update(character.to_le_bytes());
    }
    format!("{application_identifier}-{:x}", digest.finalize())
}

#[cfg(all(test, target_os = "windows"))]
mod windows_instance_tests {
    use super::windows_instance_identifier;
    use std::path::Path;

    #[test]
    fn instances_are_scoped_to_profile_and_channel() {
        let identifier =
            |application, path| windows_instance_identifier(application, Some(Path::new(path)));
        let profile = identifier("Lineloft", r"C:\Profiles\开发");
        assert_eq!(profile, identifier("Lineloft", r"C:\Profiles\开发"));
        assert_ne!(profile, identifier("Lineloft", r"C:\Profiles\验收"));
        assert_ne!(profile, identifier("Lineloft-Preview", r"C:\Profiles\开发"));
        assert_ne!(profile, windows_instance_identifier("Lineloft", None));
        assert!(!profile.contains(['\\', '/', ':']));
        assert!(profile.len() < 200);
    }

    #[test]
    fn default_profile_preserves_existing_ipc_names() {
        assert_eq!(windows_instance_identifier("Lineloft", None), "Lineloft");
    }
}

/// Abstracts the transport for sending CLI responses (Lineloft → CLI).
///
/// Production code uses `IpcSender<CliResponse>`. Tests can provide in-memory
/// implementations to avoid OS-level IPC.
pub trait CliResponseSink: Send + 'static {
    fn send(&self, response: CliResponse) -> Result<()>;
}

impl CliResponseSink for ipc::IpcSender<CliResponse> {
    fn send(&self, response: CliResponse) -> Result<()> {
        ipc::IpcSender::send(self, response).map_err(|error| anyhow::anyhow!("{error}"))
    }
}
