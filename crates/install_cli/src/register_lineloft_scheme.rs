use client::LINELOFT_URL_SCHEME;
use gpui::{AsyncApp, actions};

actions!(
    cli,
    [
        /// Registers the lineloft:// URL scheme handler.
        RegisterLineloftScheme
    ]
);

pub async fn register_lineloft_scheme(cx: &AsyncApp) -> anyhow::Result<()> {
    cx.update(|cx| cx.register_url_scheme(LINELOFT_URL_SCHEME))
        .await
}
