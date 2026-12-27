use super::{SummaryUsage, estimate_tokens};
use crate::session::Exchange;

/// Local planning limits, independent of the provider's generation parameters.
#[derive(Debug, Clone, Copy)]
pub struct ContextConfig {
    pub window_tokens: usize,
    pub reserved_output_tokens: usize,
}

impl Default for ContextConfig {
    fn default() -> Self {
        Self {
            window_tokens: 65_536,
            reserved_output_tokens: 8_192,
        }
    }
}

#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextStats {
    pub input_budget: usize,
    pub estimated_input_tokens: usize,
    /// Pairs excluded from verbatim replay, including summarized pairs.
    pub omitted_exchanges: usize,
    pub summarized_exchanges: usize,
    pub summary_tokens: usize,
    pub summary_usage: SummaryUsage,
}

/// Keep costs newest first so eviction pops the oldest complete pair.
/// The original exchanges stay borrowed for rebuilding the summary.
pub(crate) struct ContextWindow<'a> {
    pub stats: ContextStats,
    pub summary: String,
    pub history: &'a [Exchange],
    costs: Vec<usize>,
}

impl<'a> ContextWindow<'a> {
    pub fn new(config: ContextConfig, history: &'a [Exchange], required: usize) -> Option<Self> {
        let budget = config
            .window_tokens
            .checked_sub(config.reserved_output_tokens)?;
        let mut remaining = budget.checked_sub(required)?;
        let mut costs = Vec::new();
        for pair in history.iter().rev() {
            // Allow for the role and message envelope on each side.
            let cost = 2 * 6 + estimate_tokens(&pair.user) + estimate_tokens(&pair.assistant);
            if cost > remaining {
                break;
            }
            costs.push(cost);
            remaining -= cost;
        }
        Some(Self {
            stats: ContextStats {
                input_budget: budget,
                estimated_input_tokens: budget - remaining,
                omitted_exchanges: history.len() - costs.len(),
                summarized_exchanges: 0,
                summary_tokens: 0,
                summary_usage: SummaryUsage::default(),
            },
            summary: String::new(),
            history,
            costs,
        })
    }

    /// Plan without changing the input. A failed summary leaves all fitting pairs intact.
    pub fn summary_plan(&self) -> Option<(usize, usize)> {
        if self.stats.omitted_exchanges == 0 || !self.summary.is_empty() {
            return None;
        }
        let limit = (self.stats.input_budget / 8).min(1024);
        let mut space = self.stats.input_budget - self.stats.estimated_input_tokens;
        let mut omitted = self.stats.omitted_exchanges;
        // Retain the most recent fitting exchange even if no summary can fit.
        for &cost in self.costs.iter().skip(1).rev() {
            if space >= limit.min(256) {
                break;
            }
            space += cost;
            omitted += 1;
        }
        Some((omitted, space.min(limit)))
    }

    pub fn install_summary(&mut self, covered: usize, text: String) {
        let tokens = 6 + estimate_tokens(&text);
        let removed = covered - self.stats.omitted_exchanges;
        let kept = self.costs.len() - removed;
        let freed = self.costs[kept..].iter().sum::<usize>();
        let estimate = self.stats.estimated_input_tokens - freed + tokens;
        if estimate > self.stats.input_budget {
            return;
        }
        self.costs.truncate(kept);
        self.stats.estimated_input_tokens = estimate;
        self.stats.omitted_exchanges = covered;
        self.stats.summary_tokens = tokens;
        self.stats.summarized_exchanges = covered;
        self.summary = text;
    }

    /// Reserve new model outputs and tool results together, never split a call.
    pub fn extend(&mut self, required: usize) -> Option<()> {
        let stats = &mut self.stats;
        if required <= stats.input_budget - stats.estimated_input_tokens {
            stats.estimated_input_tokens += required;
            return Some(());
        }
        // Release the old summary before evicting full pairs to make room for tools.
        stats.estimated_input_tokens -= stats.summary_tokens;
        stats.estimated_input_tokens = stats.estimated_input_tokens.checked_add(required)?;
        while stats.estimated_input_tokens > stats.input_budget {
            stats.estimated_input_tokens -= self.costs.pop()?;
            stats.omitted_exchanges += 1;
        }
        self.summary.clear();
        stats.summary_tokens = 0;
        stats.summarized_exchanges = 0;
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_fit_then_evict_oldest_whole_exchange() {
        let history = ["旧", "较新", "最新"].map(|user| Exchange {
            user: user.into(),
            assistant: "好".into(),
        });
        let config = ContextConfig {
            window_tokens: 50,
            reserved_output_tokens: 10,
        };
        let mut window = ContextWindow::new(config, &history, 10).unwrap();
        assert_eq!(window.stats.omitted_exchanges, 1);
        assert_eq!(window.stats.estimated_input_tokens, 40);
        window.extend(1).unwrap();
        assert_eq!(window.stats.omitted_exchanges, 2);
        assert_eq!(window.stats.estimated_input_tokens, 26);
        assert!(window.extend(30).is_none());
        assert!(ContextWindow::new(config, &[], 41).is_none());
    }

    #[test]
    fn summary_gives_way_to_required_items_and_never_replaces_the_latest_pair() {
        let history = [
            Exchange {
                user: "我叫小明。".into(),
                assistant: "明".repeat(2000),
            },
            Exchange {
                user: "最近".into(),
                assistant: "好".into(),
            },
        ];
        let config = ContextConfig {
            window_tokens: 1000,
            reserved_output_tokens: 100,
        };
        let mut window = ContextWindow::new(config, &history, 50).unwrap();
        let (covered, _) = window.summary_plan().unwrap();
        window.install_summary(covered, "用户叫小明".into());
        assert_eq!(window.stats.summarized_exchanges, 1);
        assert!(window.summary.contains("小明"));
        assert_eq!(
            window.stats.estimated_input_tokens,
            65 + window.stats.summary_tokens
        );
        window.extend(10).unwrap();
        assert_eq!(
            window.stats.estimated_input_tokens,
            75 + window.stats.summary_tokens
        );
        window.extend(825).unwrap();
        assert_eq!(window.stats.estimated_input_tokens, 900);
        assert_eq!(window.stats.omitted_exchanges, 1);
        assert!(window.summary.is_empty());
        assert_eq!(window.stats.summary_tokens, 0);
        assert_eq!(window.stats.summarized_exchanges, 0);
        assert_eq!(history[0].assistant.chars().count(), 2000);
    }

    #[test]
    fn a_full_window_can_exchange_one_older_pair_for_two_excerpts() {
        let history = [
            Exchange {
                user: "项目代号青竹。".into(),
                assistant: "旧".repeat(2000),
            },
            Exchange {
                user: "结果是多少？".into(),
                assistant: format!("结果是42。{}", "次".repeat(80)),
            },
            Exchange {
                user: "最近".into(),
                assistant: "好".into(),
            },
        ];
        let config = ContextConfig {
            window_tokens: 1100,
            reserved_output_tokens: 100,
        };
        let mut window = ContextWindow::new(config, &history, 880).unwrap();
        let (covered, limit) = window.summary_plan().unwrap();
        assert_eq!(window.stats.omitted_exchanges, 1);
        assert_eq!(covered, 2);
        assert!(limit <= 125);
        window.install_summary(covered, "项目代号青竹，结果是42".into());
        assert_eq!(window.stats.summarized_exchanges, 2);
        assert_eq!(window.stats.omitted_exchanges, 2);
        assert!(window.stats.estimated_input_tokens <= 1000);
        assert!(window.summary.contains("青竹"));
        assert!(window.summary.contains("结果是42"));
        assert!(!window.summary.contains("最近"));
    }

    #[test]
    fn never_skip_a_large_recent_pair_to_reintroduce_stale_history() {
        let history = ["旧", "最新".repeat(50).as_str()].map(|user| Exchange {
            user: user.into(),
            assistant: "好".into(),
        });
        let mut config = ContextConfig {
            window_tokens: 50,
            reserved_output_tokens: 10,
        };
        let window = ContextWindow::new(config, &history, 1).unwrap();
        assert_eq!(window.stats.omitted_exchanges, 2);
        config.reserved_output_tokens = 51;
        assert!(ContextWindow::new(config, &[], 0).is_none());
    }
}
