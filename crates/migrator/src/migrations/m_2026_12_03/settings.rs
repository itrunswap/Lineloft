use anyhow::Result;
use serde_json::Value;

pub(crate) fn rename_prediction_provider(value: &mut Value) -> Result<()> {
    super::super::migrate_settings(value, &mut |settings| {
        if let Some(provider) = settings
            .get_mut("edit_predictions")
            .and_then(|settings| settings.get_mut("provider"))
            && provider.as_str() == Some("zed")
        {
            *provider = Value::String("lineloft".into());
        }
        Ok(())
    })
}
