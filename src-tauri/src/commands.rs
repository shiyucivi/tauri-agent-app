//! Desktop IPC commands. Command names are registered in lib.rs.
pub(crate) mod agent;
pub(crate) mod history;
pub(crate) mod runs;
mod state;
mod streams;

pub(crate) use state::ModelState;

#[cfg(test)]
mod tests;
