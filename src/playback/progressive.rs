//! A track that can be decoded while it is still downloading.

use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const CHUNK_BYTES: usize = 64 * 1024;
/// Buffered before playback starts, to ride out early jitter.
const PRIME_BYTES: usize = 256 * 1024;
/// How often a waiting reader wakes to account for the time it has spent stalled.
const WAIT_SLICE: Duration = Duration::from_millis(50);

#[derive(Default)]
struct Buffer {
    data: Vec<u8>,
    complete: bool,
    error: Option<String>,
    cancelled: bool,
    paused: bool,
    stalled: Duration,
}

#[derive(Default)]
struct Shared {
    buffer: Mutex<Buffer>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Buffer> {
        self.buffer.lock().expect("progressive buffer lock")
    }

    fn wait<'a>(&self, buffer: MutexGuard<'a, Buffer>) -> MutexGuard<'a, Buffer> {
        self.changed
            .wait_timeout(buffer, WAIT_SLICE)
            .expect("progressive buffer lock")
            .0
    }
}

/// Handle to one background download.
#[derive(Clone)]
pub struct Download {
    shared: Arc<Shared>,
}

impl Download {
    /// Starts reading `source` on its own thread. `expected_len` detects truncation.
    pub fn spawn(mut source: impl Read + Send + 'static, expected_len: Option<u64>) -> io::Result<Self> {
        let shared = Arc::new(Shared::default());
        let writer = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("disc-download".to_string())
            .spawn(move || {
                let mut chunk = vec![0; CHUNK_BYTES];
                loop {
                    let read = source.read(&mut chunk);
                    let mut buffer = writer.lock();
                    if buffer.cancelled {
                        break;
                    }
                    match read {
                        Ok(0) => {
                            let received = buffer.data.len() as u64;
                            match expected_len {
                                Some(expected) if received < expected => {
                                    buffer.error = Some(format!("connection closed after {} of {} bytes", received, expected));
                                }
                                _ => buffer.complete = true,
                            }
                        }
                        Ok(count) => buffer.data.extend_from_slice(&chunk[..count]),
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                        Err(error) => buffer.error = Some(error.to_string()),
                    }
                    let finished = buffer.complete || buffer.error.is_some();
                    drop(buffer);
                    writer.changed.notify_all();
                    if finished {
                        break;
                    }
                }
            })?;
        Ok(Self { shared })
    }

    /// Wraps a file that is already fully in memory.
    pub fn completed(data: Vec<u8>) -> Self {
        let shared = Shared::default();
        *shared.lock() = Buffer { data, complete: true, ..Buffer::default() };
        Self { shared: Arc::new(shared) }
    }

    /// Downloads an HTTP body, returning once there is enough to begin playing.
    pub fn from_response(response: reqwest::blocking::Response) -> Result<Self, String> {
        let expected_len = response.content_length();
        let download = Self::spawn(response, expected_len)
            .map_err(|error| format!("could not start download thread: {}", error))?;
        download.wait_for(PRIME_BYTES)?;
        Ok(download)
    }

    /// Waits for the rest of the file and takes it.
    pub fn into_bytes(self) -> Result<Vec<u8>, String> {
        self.wait_for(usize::MAX)?;
        Ok(std::mem::take(&mut self.shared.lock().data))
    }

    /// Blocks until `bytes` have arrived or the download has ended.
    pub fn wait_for(&self, bytes: usize) -> Result<(), String> {
        let mut buffer = self.shared.lock();
        while buffer.data.len() < bytes && !buffer.complete && buffer.error.is_none() {
            buffer = self.shared.wait(buffer);
        }
        match &buffer.error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    pub fn reader(&self) -> ProgressiveReader {
        ProgressiveReader { shared: Arc::clone(&self.shared), position: 0 }
    }

    /// Wakes any waiting reader and stops the download. Required before stopping a
    /// sink: the audio thread cannot act on a stop while blocked in `read`.
    pub fn cancel(&self) {
        self.shared.lock().cancelled = true;
        self.shared.changed.notify_all();
    }

    pub fn error(&self) -> Option<String> {
        self.shared.lock().error.clone()
    }

    pub fn is_complete(&self) -> bool {
        self.shared.lock().complete
    }

    /// The file's length, once all of it has arrived.
    pub fn complete_len(&self) -> Option<u64> {
        let buffer = self.shared.lock();
        buffer.complete.then_some(buffer.data.len() as u64)
    }

    /// Time the reader has spent waiting for data while not paused.
    pub fn stalled(&self) -> Duration {
        self.shared.lock().stalled
    }

    pub fn reset_stalled(&self) {
        self.shared.lock().stalled = Duration::ZERO;
    }

    pub fn set_paused(&self, paused: bool) {
        self.shared.lock().paused = paused;
    }
}

pub struct ProgressiveReader {
    shared: Arc<Shared>,
    position: u64,
}

impl Read for ProgressiveReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let mut buffer = self.shared.lock();
        loop {
            if buffer.cancelled {
                return Ok(0);
            }
            let available = (buffer.data.len() as u64).saturating_sub(self.position) as usize;
            if available > 0 {
                let count = available.min(out.len());
                let start = self.position as usize;
                out[..count].copy_from_slice(&buffer.data[start..start + count]);
                self.position += count as u64;
                return Ok(count);
            }
            if buffer.complete {
                return Ok(0);
            }
            if let Some(error) = &buffer.error {
                return Err(io::Error::other(error.clone()));
            }
            let waiting_since = Instant::now();
            buffer = self.shared.wait(buffer);
            if !buffer.paused {
                buffer.stalled += waiting_since.elapsed();
            }
        }
    }
}

impl Seek for ProgressiveReader {
    fn seek(&mut self, target: SeekFrom) -> io::Result<u64> {
        let position = match target {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::Current(delta) => self.position.checked_add_signed(delta),
            SeekFrom::End(delta) => {
                // The length is only known once the download has finished.
                let mut buffer = self.shared.lock();
                while !buffer.complete && buffer.error.is_none() && !buffer.cancelled {
                    buffer = self.shared.wait(buffer);
                }
                if !buffer.complete {
                    return Err(io::Error::other("stream length is unavailable"));
                }
                (buffer.data.len() as u64).checked_add_signed(delta)
            }
        };
        self.position = position.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek before start"))?;
        Ok(self.position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// Yields whatever the test sends; closing the channel ends the stream.
    struct Fed(mpsc::Receiver<io::Result<Vec<u8>>>);

    impl Read for Fed {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            match self.0.recv() {
                Ok(Ok(bytes)) => {
                    out[..bytes.len()].copy_from_slice(&bytes);
                    Ok(bytes.len())
                }
                Ok(Err(error)) => Err(error),
                Err(_) => Ok(0),
            }
        }
    }

    fn fed(expected_len: Option<u64>) -> (mpsc::Sender<io::Result<Vec<u8>>>, Download) {
        let (sender, receiver) = mpsc::channel();
        (sender, Download::spawn(Fed(receiver), expected_len).unwrap())
    }

    #[test]
    fn reader_waits_for_late_data_and_counts_the_stall() {
        let (sender, download) = fed(Some(6));
        sender.send(Ok(b"abc".to_vec())).unwrap();
        let late = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            sender.send(Ok(b"def".to_vec())).unwrap();
        });
        let mut all = Vec::new();
        download.reader().read_to_end(&mut all).unwrap();
        late.join().unwrap();
        assert_eq!(all, b"abcdef");
        assert!(download.is_complete());
        assert!(download.stalled() >= Duration::from_millis(100));
    }

    #[test]
    fn truncation_and_network_errors_are_reported() {
        let (sender, download) = fed(Some(10));
        sender.send(Ok(b"abc".to_vec())).unwrap();
        drop(sender);
        assert!(download.reader().read_to_end(&mut Vec::new()).is_err());
        assert!(download.error().unwrap().contains("3 of 10"));

        let (sender, download) = fed(None);
        sender.send(Err(io::Error::other("reset by peer"))).unwrap();
        assert_eq!(download.wait_for(1), Err("reset by peer".to_string()));
    }

    #[test]
    fn cancel_releases_a_blocked_reader() {
        let (_sender, download) = fed(None);
        let mut reader = download.reader();
        let blocked = std::thread::spawn(move || reader.read(&mut [0; 4]).unwrap());
        std::thread::sleep(Duration::from_millis(100));
        download.cancel();
        assert_eq!(blocked.join().unwrap(), 0);
    }
}
