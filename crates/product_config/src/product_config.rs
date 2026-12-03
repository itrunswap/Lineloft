#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ChannelIdentity {
    pub display_name: &'static str,
    pub app_id: &'static str,
    pub instance_id: &'static str,
}

include!(concat!(env!("OUT_DIR"), "/identity.rs"));

pub const USER_GUIDE_URL: &str =
    "https://github.com/itrunswap/Lineloft/blob/main/docs/lineloft/USER_GUIDE.zh-CN.md";
pub const SOURCE_URL: &str = "https://github.com/itrunswap/Lineloft";
pub const RELEASES_URL: &str = "https://github.com/itrunswap/Lineloft/releases";
pub const DOCS_ROOT_URL: &str = "https://github.com/itrunswap/Lineloft/blob/main/docs/src";

pub const AI: bool = cfg!(feature = "ai");
pub const COLLABORATION: bool = cfg!(feature = "collaboration");
pub const MCP: bool = cfg!(feature = "mcp");
pub const NOTEBOOKS: bool = cfg!(feature = "notebooks");
pub const DEV_CONTAINERS: bool = cfg!(feature = "dev-containers");

pub fn credential_key(service: &str) -> String {
    format!("{CREDENTIALS_NAMESPACE}:{service}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn installed_channels_do_not_share_an_os_identity() {
        let channels = [DEV, NIGHTLY, PREVIEW, STABLE];
        assert_eq!(
            channels
                .iter()
                .map(|channel| channel.app_id)
                .collect::<HashSet<_>>()
                .len(),
            4
        );
        assert_eq!(
            channels
                .iter()
                .map(|channel| channel.instance_id)
                .collect::<HashSet<_>>()
                .len(),
            4
        );
        for channel in channels {
            assert!(channel.app_id.starts_with("dev.lineloft."));
            assert!(channel.instance_id.starts_with("Lineloft-"));
        }
    }

    #[test]
    fn credential_keys_preserve_service_separation_without_reusing_upstream_keys() {
        let first = "https://service.example";
        let second = "https://example.com";
        assert_ne!(credential_key(first), first);
        assert_ne!(credential_key(first), credential_key(second));
        assert_ne!(credential_key(""), credential_key(first));
    }
}
