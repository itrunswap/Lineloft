//! Links to product documentation and to the configured service's account pages.

use gpui::App;
use settings::Settings;

use crate::ClientSettings;

fn server_url(cx: &App) -> &str {
    &ClientSettings::get_global(cx).server_url
}

/// Returns the configured service's account URL.
pub fn account_url(cx: &App) -> String {
    format!("{server_url}/account", server_url = server_url(cx))
}

/// Returns the configured service's trial URL.
pub fn start_trial_url(cx: &App) -> String {
    format!(
        "{server_url}/account/start-trial",
        server_url = server_url(cx)
    )
}

/// Returns the configured service's upgrade URL.
pub fn upgrade_to_lineloft_pro_url(cx: &App) -> String {
    format!("{server_url}/account/upgrade", server_url = server_url(cx))
}

/// Returns the configured service's terms of service.
pub fn terms_of_service(cx: &App) -> String {
    format!("{server_url}/terms-of-service", server_url = server_url(cx))
}

/// Returns the URL to Lineloft AI's privacy and security docs.
pub fn ai_privacy_and_security(cx: &App) -> String {
    release_channel::docs_url("ai/privacy-and-security", cx)
}

/// Returns the URL to Lineloft's edit prediction documentation.
pub fn edit_prediction_docs(cx: &App) -> String {
    release_channel::docs_url("ai/edit-prediction", cx)
}

pub fn skills_docs(cx: &App) -> String {
    release_channel::docs_url("ai/skills", cx)
}

/// Returns the URL to Lineloft's Agent sandboxing documentation.
///
/// Pass `section` to deep-link to a specific section anchor on the page (for
/// example, `Some("installing-bubblewrap")`); pass `None` to link to the top of
/// the page.
///
pub fn sandboxing_docs(section: Option<&str>, cx: &App) -> String {
    let base = release_channel::docs_url("ai/sandboxing", cx);
    match section {
        Some(section) => format!("{base}#{section}"),
        None => base,
    }
}
pub fn llm_provider_docs(cx: &App) -> String {
    release_channel::docs_url("ai/llm-providers", cx)
}

/// Returns the reference for discovering external agents.
pub fn acp_registry_blog(cx: &App) -> String {
    release_channel::docs_url("ai/external-agents", cx)
}

pub fn shared_agent_thread_url(session_id: &str) -> String {
    format!("lineloft://agent/shared/{}", session_id)
}
