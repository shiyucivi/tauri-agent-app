//! Forward live progress to the UI and retain only replayable events.
use crate::agent::{AgentEvent, AgentEventSink};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};
use tauri::ipc::{Channel, InvokeError};
use tokio_util::sync::CancellationToken;

pub(super) struct TauriEventSink {
    channel: Channel<AgentEvent>,
    cancellation: CancellationToken,
    disconnected: AtomicBool,
    history: Option<Mutex<Vec<AgentEvent>>>,
}

impl TauriEventSink {
    pub(super) fn new(
        channel: Channel<AgentEvent>,
        cancellation: CancellationToken,
        save_history: bool,
    ) -> Self {
        Self {
            channel,
            cancellation,
            disconnected: AtomicBool::new(false),
            history: save_history.then(Mutex::default),
        }
    }

    pub(super) fn finish(self, final_round: Option<usize>) -> Result<Vec<AgentEvent>, InvokeError> {
        if self.disconnected.into_inner() {
            return Err(InvokeError::from("无法向聊天窗口发送 Agent 事件。"));
        }
        let Some(history) = self.history else {
            return Ok(Vec::new());
        };
        let mut events = history.into_inner().unwrap();
        // Only successes have an authoritative answer. Keep interrupted text for replay.
        if let Some(final_round) = final_round {
            events.retain(
                |event| !matches!(event, AgentEvent::TextDelta { round, .. } if *round == final_round),
            );
        }
        Ok(events)
    }
}

impl AgentEventSink for TauriEventSink {
    fn emit(&self, event: AgentEvent) {
        if let Some(history) = &self.history {
            let mut events = history.lock().unwrap();
            match &event {
                AgentEvent::TextDelta { round, content, .. } => {
                    if let Some(AgentEvent::TextDelta {
                        round: last,
                        content: text,
                        ..
                    }) = events.last_mut()
                        && last == round
                    {
                        text.push_str(content);
                    } else {
                        events.push(event.clone());
                    }
                }
                AgentEvent::RoundStarted { .. }
                | AgentEvent::RoundCompleted { .. }
                | AgentEvent::ToolCallStarted { .. }
                | AgentEvent::ToolCallFinished { .. } => events.push(event.clone()),
                _ => {}
            }
        }
        if !self.disconnected.load(Ordering::Relaxed) && self.channel.send(event).is_err() {
            self.disconnected.store(true, Ordering::Relaxed);
            self.cancellation.cancel();
        }
    }
}
