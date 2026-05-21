pub mod context;
pub mod deepl;
pub mod local;

use anyhow::Result;

use self::context::TranslationContext;
use self::deepl::DeepLTranslator;
use self::local::LocalTranslator;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranslatorConfig {
    DeepLFree { api_key: String },
    LocalStub,
}

pub trait Translator: Send {
    fn translate(&self, source: &str, context: &TranslationContext) -> Result<String>;
}

impl TranslatorConfig {
    pub fn from_key(key: Option<String>) -> Self {
        match key {
            Some(api_key) => Self::DeepLFree { api_key },
            None => Self::LocalStub,
        }
    }
}

pub fn build_translator(config: &TranslatorConfig) -> Result<Box<dyn Translator>> {
    match config {
        TranslatorConfig::DeepLFree { api_key } => {
            Ok(Box::new(DeepLTranslator::new(api_key.clone())?))
        }
        TranslatorConfig::LocalStub => Ok(Box::new(LocalTranslator)),
    }
}

#[cfg(test)]
mod tests {
    use super::TranslatorConfig;

    #[test]
    fn translator_config_uses_stub_when_key_is_missing() {
        let cfg = TranslatorConfig::from_key(None);
        assert!(matches!(cfg, TranslatorConfig::LocalStub));
    }

    #[test]
    fn translator_config_uses_deepl_when_key_exists() {
        let cfg = TranslatorConfig::from_key(Some("key".into()));
        assert!(matches!(cfg, TranslatorConfig::DeepLFree { .. }));
    }
}
