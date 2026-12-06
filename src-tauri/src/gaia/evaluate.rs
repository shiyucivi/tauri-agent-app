use async_openai::{Client, config::OpenAIConfig};

use crate::{
    api_config::ApiConfig,
    gaia::{
        models::{GaiaEvalResult, GaiaRow},
        solver::{GAIA_PROMPT, solve_problem},
    },
};

// GAIA's reference scorer compares numbers, ordered lists, then normalized text:
// https://huggingface.co/spaces/gaia-benchmark/leaderboard/blob/main/scorer.py
fn is_correct(prediction: &str, answer: &str) -> bool {
    fn number(value: &str) -> Option<f64> {
        value.trim().parse().ok()
    }

    fn numeric_prediction(value: &str) -> Option<f64> {
        number(&value.replace(['$', '%', ','], ""))
    }

    fn text(value: &str, remove_punctuation: bool) -> String {
        value
            .chars()
            .filter(|c| !c.is_whitespace() && !(remove_punctuation && c.is_ascii_punctuation()))
            .flat_map(char::to_lowercase)
            .collect()
    }

    if let Some(expected) = number(answer) {
        return numeric_prediction(prediction).is_some_and(|actual| actual == expected);
    }

    if answer.contains([',', ';']) {
        let expected: Vec<_> = answer.split([',', ';']).collect();
        let actual: Vec<_> = prediction.split([',', ';']).collect();
        return actual.len() == expected.len()
            && actual.iter().zip(expected).all(|(actual, expected)| {
                if let Some(expected) = number(expected) {
                    numeric_prediction(actual).is_some_and(|actual| actual == expected)
                } else {
                    text(actual, false) == text(expected, false)
                }
            });
    }

    text(prediction, true) == text(answer, true)
}

/// Evaluate one question without exposing its reference answer to the solver.
/// API and parsing failures are recorded so a benchmark can continue.
pub async fn evaluate_single_gaia(
    client: &Client<OpenAIConfig>,
    config: &ApiConfig,
    model: &str,
    problem: GaiaRow,
) -> GaiaEvalResult {
    let mut result = GaiaEvalResult {
        task_id: problem.task_id,
        model: model.trim().to_owned(),
        correct: false,
        is_solvable: None,
        prediction: None,
        answer: problem.final_answer,
        unsolvable_reason: None,
        error: None,
    };

    match solve_problem(client, config, model, GAIA_PROMPT, &problem.question).await {
        Ok(output) => {
            result.correct = output.is_solvable && is_correct(&output.final_answer, &result.answer);
            result.is_solvable = Some(output.is_solvable);
            result.prediction = Some(output.final_answer);
            result.unsolvable_reason = (!output.is_solvable).then_some(output.unsolvable_reason);
        }
        Err(error) => result.error = Some(format!("{error:#}")),
    }

    result
}

// Keep the original spelling available for existing callers.
pub use evaluate_single_gaia as evalueate_single_gaia;

#[cfg(test)]
mod tests {
    use super::is_correct;

    #[test]
    fn scores_numbers_without_relaxing_numeric_equality() {
        for (prediction, answer) in [("$1,234.50", "1234.5"), ("25%", "25"), ("1e3", "1000")] {
            assert!(is_correct(prediction, answer));
        }
        for (prediction, answer) in [("1.001", "1"), ("unknown", "0"), ("25", "0.25")] {
            assert!(!is_correct(prediction, answer));
        }
    }

    #[test]
    fn scores_ordered_lists_preserving_text_punctuation() {
        assert!(is_correct("Paris; $2; sea gull", "paris, 2.0, Seagull"));
        assert!(!is_correct("2, Paris", "Paris, 2"));
        assert!(!is_correct("Paris", "Paris, 2"));
        assert!(!is_correct("New-York, 2", "New York, 2"));
    }

    #[test]
    fn scores_text_ignoring_case_whitespace_and_ascii_punctuation() {
        assert!(is_correct("  NEW-\nYork! ", "New York"));
        assert!(is_correct("Sea Gull", "seagull"));
        assert!(!is_correct("The answer is Paris", "Paris"));
    }
}
