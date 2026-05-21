use anyhow::Result;

use super::context::TranslationContext;
use super::Translator;

pub struct LocalTranslator;

impl Translator for LocalTranslator {
    fn translate(&self, _source: &str, _context: &TranslationContext) -> Result<String> {
        Ok("[翻译中...]".to_string())
    }
}
