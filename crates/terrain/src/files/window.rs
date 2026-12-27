//! A read buffer that survives jumps.

use std::io::{self, Read, Seek, SeekFrom};

/// Bytes kept around the read position; holds a PBO's table in a few refills.
const WINDOW_LEN: usize = 64 * 1024;

/// A buffered reader whose buffer stays when the position moves inside it.
///
/// `BufReader` drops its buffer on every absolute jump. The PBO parser jumps back after a look
/// at each entry of the table, which would cost one system call per entry.
#[derive(Debug)]
pub struct Window<R> {
    inner: R,
    buffer: Vec<u8>,
    /// Where `buffer` starts in `inner`.
    start: u64,
    position: u64,
}

impl<R: Read + Seek> Window<R> {
    pub const fn new(inner: R) -> Self {
        Self {
            inner,
            buffer: Vec::new(),
            start: 0,
            position: 0,
        }
    }

    /// The buffered bytes from the read position on.
    fn ahead(&self) -> &[u8] {
        self.position
            .checked_sub(self.start)
            .and_then(|at| usize::try_from(at).ok())
            .and_then(|at| self.buffer.get(at..))
            .unwrap_or_default()
    }

    fn refill(&mut self) -> io::Result<()> {
        self.inner.seek(SeekFrom::Start(self.position))?;
        self.buffer.clear();
        self.start = self.position;
        let limit = WINDOW_LEN as u64;
        self.inner
            .by_ref()
            .take(limit)
            .read_to_end(&mut self.buffer)?;
        Ok(())
    }
}

impl<R: Read + Seek> Read for Window<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let read = if self.ahead().is_empty() && out.len() >= WINDOW_LEN {
            self.inner.seek(SeekFrom::Start(self.position))?;
            self.inner.read(out)?
        } else {
            if self.ahead().is_empty() {
                self.refill()?;
            }
            self.ahead().read(out)?
        };
        self.position += read as u64;
        Ok(read)
    }
}

impl<R: Read + Seek> Seek for Window<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let before_start = || io::Error::new(io::ErrorKind::InvalidInput, "jump before the start");
        self.position = match to {
            SeekFrom::Start(at) => at,
            SeekFrom::Current(by) => self
                .position
                .checked_add_signed(by)
                .ok_or_else(before_start)?,
            SeekFrom::End(_) => self.inner.seek(to)?,
        };
        Ok(self.position)
    }
}
