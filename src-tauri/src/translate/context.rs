use std::collections::VecDeque;

const MAX_HISTORY: usize = 3;
const MAX_CONTEXT_CHARS: usize = 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentencePair {
    pub source: String,
    pub translated: String,
}

#[derive(Debug, Clone, Default)]
pub struct TranslationContext {
    history: VecDeque<SentencePair>,
}

impl TranslationContext {
    pub fn push_success(&mut self, source: &str, translated: &str) {
        self.history.push_back(SentencePair {
            source: source.to_string(),
            translated: translated.to_string(),
        });
        while self.history.len() > MAX_HISTORY {
            self.history.pop_front();
        }
    }

    #[cfg(test)]
    pub fn history_snapshot(&self) -> Vec<SentencePair> {
        self.history.iter().cloned().collect()
    }

    pub fn build_context_prompt(&self) -> String {
        let joined = self
            .history
            .iter()
            .map(|pair| format!("EN: {}\nZH: {}", pair.source, pair.translated))
            .collect::<Vec<_>>()
            .join("\n\n");
        truncate_prefix(&joined, MAX_CONTEXT_CHARS)
    }
}

fn truncate_prefix(input: &str, max_chars: usize) -> String {
    let len = input.chars().count();
    if len <= max_chars {
        return input.to_string();
    }

    input
        .chars()
        .skip(len - max_chars)
        .collect::<String>()
        .trim_start()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::TranslationContext;

    #[test]
    fn context_keeps_only_last_three_pairs() {
        let mut ctx = TranslationContext::default();
        ctx.push_success("one", "一");
        ctx.push_success("two", "二");
        ctx.push_success("three", "三");
        ctx.push_success("four", "四");

        let items = ctx.history_snapshot();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].source, "two");
        assert_eq!(items[2].translated, "四");
    }

    #[test]
    fn context_prompt_is_capped_at_1000_chars() {
        let mut ctx = TranslationContext::default();
        let long = "a".repeat(700);
        ctx.push_success(&long, &long);
        ctx.push_success(&long, &long);

        let prompt = ctx.build_context_prompt();
        assert!(prompt.chars().count() <= 1000);
    }

    #[test]
    fn context_prompt_contains_source_and_translation_pairs_in_order() {
        let mut ctx = TranslationContext::default();
        ctx.push_success("hello", "你好");
        ctx.push_success("world", "世界");

        let prompt = ctx.build_context_prompt();
        assert!(prompt.contains("EN: hello\nZH: 你好"));
        assert!(prompt.contains("EN: world\nZH: 世界"));
        assert!(prompt.find("hello").unwrap() < prompt.find("world").unwrap());
    }
}
