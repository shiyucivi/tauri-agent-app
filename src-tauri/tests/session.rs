use tauri_agent_app_lib::session::{SessionError, SessionManager};

#[test]
fn turns_are_exclusive_per_session_and_release_on_drop() {
    let sessions = SessionManager::default();
    let a = sessions.create("main");
    let b = sessions.create("main");
    let turn = sessions.begin("main", a).unwrap();
    assert!(matches!(sessions.begin("main", a), Err(SessionError::Busy)));
    let other = sessions.begin("main", b).unwrap();
    assert!(turn.commit("question".into(), "answer".into()));
    assert!(other.history().is_empty());
    drop(other);
    let cancelled = sessions.begin("main", a).unwrap();
    cancelled.cancellation().cancel();
    assert!(!cancelled.commit("cancelled".into(), "partial".into()));
    let next = sessions.begin("main", a).unwrap();
    assert!(!next.cancellation().is_cancelled());
    assert_eq!(next.history().len(), 1);
    assert_eq!(next.history()[0].assistant, "answer");
}

#[test]
fn deleting_or_clearing_cancels_only_the_owners_runs() {
    let sessions = SessionManager::default();
    let a = sessions.create("main");
    let b = sessions.create("main");
    let c = sessions.create("other");
    assert!(matches!(
        sessions.begin("other", a),
        Err(SessionError::NotFound)
    ));
    assert!(!sessions.delete("other", a));
    let first = sessions.begin("main", a).unwrap();
    let second = sessions.begin("main", b).unwrap();
    let third = sessions.begin("other", c).unwrap();
    assert!(sessions.delete("main", a));
    assert!(first.cancellation().is_cancelled());
    assert!(!second.cancellation().is_cancelled());
    sessions.clear("main");
    assert!(second.cancellation().is_cancelled());
    assert!(!third.cancellation().is_cancelled());
    assert!(matches!(
        sessions.begin("main", b),
        Err(SessionError::NotFound)
    ));
}
