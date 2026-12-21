use super::estimate_tokens;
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
    pub omitted_exchanges: usize,
}

/// The active run only grows. Keep costs newest first so eviction removes
/// the oldest complete pair without scanning or copying the full session.
pub(crate) struct ContextWindow {
    pub stats: ContextStats,
    costs: Vec<usize>,
}

impl ContextWindow {
    pub fn new(config: ContextConfig, history: &[Exchange], required: usize) -> Option<Self> {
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
            },
            costs,
        })
    }

    /// Reserve new model outputs and tool results together, never split a call.
    pub fn extend(&mut self, required: usize) -> Option<()> {
        let stats = &mut self.stats;
        stats.estimated_input_tokens = stats.estimated_input_tokens.checked_add(required)?;
        while stats.estimated_input_tokens > stats.input_budget {
            stats.estimated_input_tokens -= self.costs.pop()?;
            stats.omitted_exchanges += 1;
        }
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
