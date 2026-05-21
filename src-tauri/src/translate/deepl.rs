use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use reqwest::blocking::Client;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use serde::{Deserialize, Serialize};

use super::context::TranslationContext;
use super::Translator;

const DEEPL_FREE_ENDPOINT: &str = "https://api-free.deepl.com/v2/translate";

pub struct DeepLTranslator {
    client: Client,
    api_key: String,
}

#[derive(Debug, Serialize)]
struct TranslateRequest<'a> {
    text: Vec<&'a str>,
    source_lang: &'static str,
    target_lang: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    context: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TranslateResponse {
    translations: Vec<TranslationItem>,
}

#[derive(Debug, Deserialize)]
struct TranslationItem {
    text: String,
}

impl DeepLTranslator {
    pub fn new(api_key: String) -> Result<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .context("failed to build DeepL HTTP client")?;

        Ok(Self { client, api_key })
    }
}

impl Translator for DeepLTranslator {
    fn translate(&self, source: &str, context: &TranslationContext) -> Result<String> {
        let prompt = context.build_context_prompt();
        let request = TranslateRequest {
            text: vec![source],
            source_lang: "EN",
            target_lang: "ZH",
            context: (!prompt.is_empty()).then_some(prompt),
        };

        let response = self
            .client
            .post(DEEPL_FREE_ENDPOINT)
            .header(AUTHORIZATION, format!("DeepL-Auth-Key {}", self.api_key))
            .header(CONTENT_TYPE, "application/json")
            .json(&request)
            .send()
            .context("failed to send request to DeepL")?
            .error_for_status()
            .context("DeepL returned a non-success status")?;

        let payload = response
            .json::<TranslateResponse>()
            .context("failed to parse DeepL translation response")?;

        payload
            .translations
            .into_iter()
            .next()
            .map(|item| item.text)
            .filter(|text| !text.trim().is_empty())
            .ok_or_else(|| anyhow!("DeepL returned no translated text"))
    }
}
