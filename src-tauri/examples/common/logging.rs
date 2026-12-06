use std::{fmt, io, io::Write};

use anyhow::{Context, Result};
use tracing::{Event, Subscriber};
use tracing_subscriber::{
    fmt::{FmtContext, FormatEvent, FormatFields, format},
    registry::LookupSpan,
};

pub fn init_tracing() -> Result<()> {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .event_format(StreamFormatter::default())
        .with_writer(|| FlushOnWrite(io::stdout()))
        .finish();
    tracing::subscriber::set_global_default(subscriber)
        .context("Failed to initialize example logging.")?;
    Ok(())
}

#[derive(Default)]
struct StreamFormatter {
    normal: format::Format,
}

impl<S, N> FormatEvent<S, N> for StreamFormatter
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
        writer: format::Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        if event.metadata().target() == "responses_stream" {
            ctx.field_format().format_fields(writer, event)
        } else {
            self.normal.format_event(ctx, writer, event)
        }
    }
}

struct FlushOnWrite<W>(W);

impl<W: Write> Write for FlushOnWrite<W> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let written = self.0.write(buffer)?;
        self.0.flush()?;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Captured {
        bytes: Vec<u8>,
        flushes: usize,
    }

    struct CaptureWriter(Arc<Mutex<Captured>>);

    impl Write for CaptureWriter {
        fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().bytes.extend_from_slice(buffer);
            Ok(buffer.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            self.0.lock().unwrap().flushes += 1;
            Ok(())
        }
    }

    fn capture_logs(captured: &Arc<Mutex<Captured>>, emit: impl FnOnce()) {
        let captured = captured.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .event_format(StreamFormatter::default())
            .with_writer(move || FlushOnWrite(CaptureWriter(captured.clone())))
            .finish();
        tracing::subscriber::with_default(subscriber, emit);
    }

    #[test]
    fn fragments_are_concatenated_verbatim_and_flushed_immediately() {
        let captured = Arc::new(Mutex::new(Captured::default()));
        capture_logs(&captured, || {
            tracing::info!(target: "responses_stream", "你");
            let first_flushes = {
                let output = captured.lock().unwrap();
                assert_eq!(output.bytes, "你".as_bytes());
                assert!(output.flushes > 0);
                output.flushes
            };
            tracing::info!(target: "responses_stream", "好 \"Rust\"\n");
            let output = captured.lock().unwrap();
            assert_eq!(output.bytes, "你好 \"Rust\"\n".as_bytes());
            assert!(output.flushes > first_flushes);
        });
    }

    #[test]
    fn other_targets_keep_normal_log_formatting() {
        let captured = Arc::new(Mutex::new(Captured::default()));
        capture_logs(&captured, || {
            tracing::info!(target: "other_log", "Regular log");
        });
        let output = String::from_utf8(captured.lock().unwrap().bytes.clone()).unwrap();
        assert!(output.contains("INFO"));
        assert!(output.contains("other_log"));
        assert!(output.contains("Regular log"));
        assert!(output.ends_with('\n'));
    }
}
