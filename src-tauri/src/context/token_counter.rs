/// Provider-reported values. Input includes any replayed messages in each request.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
}

impl std::ops::AddAssign for TokenUsage {
    fn add_assign(&mut self, other: Self) {
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
        self.total_tokens += other.total_tokens;
    }
}

/// Approximate mixed text without downloading a vocabulary. Give punctuation,
/// CJK characters and non-BMP symbols more weight than Latin word fragments.
pub fn estimate_tokens(text: &str) -> usize {
    let mut units = 0usize;
    for c in text.chars() {
        units += match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | ' ' => 1,
            '\u{10000}'.. => 6,
            _ => 3,
        };
    }
    units.div_ceil(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimates_mixed_text_without_splitting_utf8() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("abcd"), 2);
        assert_eq!(estimate_tokens("abc你好🦀"), 5);
    }
}
