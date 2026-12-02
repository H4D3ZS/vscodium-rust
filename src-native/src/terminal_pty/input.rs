use std::io::Write;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, SyncSender, TrySendError},
    Arc,
};
use std::thread;

pub(super) const MAX_INPUT_BYTES: usize = 256 * 1024;
pub(super) const INPUT_QUEUE_DEPTH: usize = 16;

/// Kernel PTY writes can block while the foreground program isn't reading.
pub(super) struct PtyInput(SyncSender<Vec<u8>>);

impl PtyInput {
    pub(super) fn spawn(
        mut writer: Box<dyn Write + Send>,
        connected: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        let (input, queued) = mpsc::sync_channel::<Vec<u8>>(INPUT_QUEUE_DEPTH);
        thread::Builder::new()
            .name("pty-input".into())
            .spawn(move || {
                for bytes in queued {
                    if !connected.load(Ordering::Acquire)
                        || writer
                            .write_all(&bytes)
                            .and_then(|()| writer.flush())
                            .is_err()
                    {
                        break;
                    }
                }
            })
            .map_err(|error| format!("Failed to start terminal input: {error}"))?;
        Ok(Self(input))
    }

    pub(super) fn send(&self, data: &[u8]) -> Result<(), String> {
        if data.len() > MAX_INPUT_BYTES {
            return Err(format!(
                "Terminal input exceeds {} KiB",
                MAX_INPUT_BYTES / 1024
            ));
        }
        self.0.try_send(data.to_vec()).map_err(|error| match error {
            TrySendError::Full(_) => "Terminal input is busy".into(),
            TrySendError::Disconnected(_) => "Terminal has closed".into(),
        })
    }
}
