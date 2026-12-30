//! The window label scopes channel IDs shared by Agent and plain text streams.
use std::{
    collections::{HashMap, hash_map::Entry},
    sync::Mutex,
};
use tauri::ipc::InvokeError;
use tokio_util::sync::CancellationToken;

type StreamId = (String, u32);

#[derive(Default)]
pub(super) struct StreamRegistry {
    active: Mutex<HashMap<StreamId, CancellationToken>>,
}

impl StreamRegistry {
    pub(super) fn register(
        &self,
        label: &str,
        channel_id: u32,
        token: CancellationToken,
    ) -> Result<Registration<'_>, InvokeError> {
        let id = (label.to_owned(), channel_id);
        match self.active.lock().unwrap().entry(id.clone()) {
            Entry::Vacant(entry) => {
                entry.insert(token);
                Ok(Registration { registry: self, id })
            }
            Entry::Occupied(_) => Err(InvokeError::from("The response channel is already in use.")),
        }
    }

    pub(super) fn cancel(&self, label: &str, channel_id: u32) -> bool {
        let id = (label.to_owned(), channel_id);
        let token = self.active.lock().unwrap().get(&id).cloned();
        if let Some(token) = token {
            token.cancel();
            true
        } else {
            false
        }
    }

    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.active.lock().unwrap().is_empty()
    }
}

#[must_use = "hold the registration while the stream can be cancelled"]
pub(super) struct Registration<'a> {
    registry: &'a StreamRegistry,
    id: StreamId,
}

impl Drop for Registration<'_> {
    fn drop(&mut self) {
        self.registry.active.lock().unwrap().remove(&self.id);
    }
}
