use super::{ApiConfig, ModelState};
use crate::commands::{state::validate_desktop_model, streams::StreamRegistry};
use tokio_util::sync::CancellationToken;

#[test]
fn missing_model_configuration_is_reported_when_the_endpoint_is_requested() {
    let state = ModelState::new(ApiConfig {
        base_url: String::new(),
        api_key: String::new(),
        system_prompt: String::new(),
    });
    let error = state.endpoint().err().expect("empty config was accepted");
    assert!(
        error
            .0
            .as_str()
            .unwrap()
            .contains("model_constants.local.rs")
    );
}

#[test]
fn accepts_the_desktop_model_choices() {
    assert!(validate_desktop_model("qwen3.8-flash").is_ok());
    assert!(validate_desktop_model("qwen3.8-max").is_ok());
    assert!(validate_desktop_model("unknown-model").is_err());
}

#[test]
fn stream_registration_is_exclusive_per_window_and_reusable_after_release() {
    let streams = StreamRegistry::default();
    let first = CancellationToken::new();
    let second = CancellationToken::new();
    let task = streams.register("main", 7, first.clone()).unwrap();
    let other = streams.register("other", 7, second.clone()).unwrap();
    assert!(
        streams
            .register("main", 7, CancellationToken::new())
            .is_err()
    );
    assert!(streams.cancel("main", 7));
    assert!(first.is_cancelled());
    assert!(!second.is_cancelled());
    drop(task);
    assert!(!streams.cancel("main", 7));
    let next = streams
        .register("main", 7, CancellationToken::new())
        .unwrap();
    drop((other, next));
    assert!(streams.is_empty());
}
