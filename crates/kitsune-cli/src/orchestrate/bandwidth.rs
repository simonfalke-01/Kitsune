use std::{
    future::Future as _,
    io::{self, ErrorKind},
    num::NonZeroU32,
    path::Path,
    pin::Pin,
    task::{Context, Poll, ready},
    time::Duration,
};

use anyhow::{Context as _, Result};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    time::{self, Instant, Sleep},
};

pub(super) const CONFIG: &str = "bandwidth-kib-per-second";
const NANOS_PER_SECOND: u64 = 1_000_000_000;

pub(super) fn save(directory: &Path, limit: Option<NonZeroU32>) -> Result<()> {
    let contents = format!("{}\n", limit.map_or(0, NonZeroU32::get));
    super::service::write_private_file(directory, CONFIG, contents.as_bytes())
}

pub(super) fn read(directory: &Path) -> Result<Option<NonZeroU32>> {
    parse(std::fs::read_to_string(directory.join(CONFIG)))
}

pub(super) async fn load(directory: &Path) -> Result<Option<NonZeroU32>> {
    parse(tokio::fs::read_to_string(directory.join(CONFIG)).await)
}

fn parse(contents: io::Result<String>) -> Result<Option<NonZeroU32>> {
    match contents {
        Ok(contents) => Ok(NonZeroU32::new(
            contents
                .trim()
                .parse()
                .context("parse the relay bandwidth limit")?,
        )),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).context("read the relay bandwidth limit"),
    }
}

pub(super) struct Stream<T> {
    inner: T,
    limit: Option<Limit>,
}

struct Limit {
    bytes_per_second: u64,
    read: Pacer,
    write: Pacer,
}

impl<T> Stream<T> {
    pub(super) fn new(inner: T, limit: Option<NonZeroU32>) -> Self {
        Self {
            inner,
            limit: limit.map(|limit| {
                let bytes_per_second = u64::from(limit.get()) * 1024;
                Limit {
                    bytes_per_second,
                    read: Pacer::new(bytes_per_second),
                    write: Pacer::new(bytes_per_second),
                }
            }),
        }
    }

    pub(super) fn upload_allowance(&self, bytes: u64) -> Duration {
        self.limit.as_ref().map_or(Duration::ZERO, |limit| {
            // Round up to whole seconds for the HTTP request deadline.
            Duration::from_secs(bytes.div_ceil(limit.bytes_per_second))
        })
    }
}

impl<T: AsyncRead + Unpin> AsyncRead for Stream<T> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let Some(limit) = this.limit.as_mut().filter(|_| buffer.remaining() != 0) else {
            return Pin::new(&mut this.inner).poll_read(cx, buffer);
        };
        let available = ready!(limit.read.poll_available(cx, limit.bytes_per_second));
        let size = buffer.remaining().min(available);
        let mut chunk = ReadBuf::new(buffer.initialize_unfilled_to(size));
        ready!(Pin::new(&mut this.inner).poll_read(cx, &mut chunk))?;
        let count = chunk.filled().len();
        limit.read.consume(count);
        buffer.advance(count);
        Poll::Ready(Ok(()))
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for Stream<T> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let Some(limit) = this.limit.as_mut().filter(|_| !buffer.is_empty()) else {
            return Pin::new(&mut this.inner).poll_write(cx, buffer);
        };
        let available = ready!(limit.write.poll_available(cx, limit.bytes_per_second));
        let count = ready!(
            Pin::new(&mut this.inner).poll_write(cx, &buffer[..buffer.len().min(available)])
        )?;
        limit.write.consume(count);
        Poll::Ready(Ok(count))
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

// Credit is measured in byte-nanoseconds to preserve fractional bytes across polls.
struct Pacer {
    credit: u64,
    refill: u64,
    capacity: u64,
    updated: Instant,
    timer: Option<Pin<Box<Sleep>>>,
}

impl Pacer {
    fn new(bytes_per_second: u64) -> Self {
        let chunk = (bytes_per_second / 100).min(16 * 1024);
        let refill = chunk * NANOS_PER_SECOND;
        Self {
            credit: refill,
            refill,
            // Carry one extra chunk of credit when the scheduler wakes us late.
            capacity: 2 * refill,
            updated: Instant::now(),
            timer: None,
        }
    }

    fn poll_available(&mut self, cx: &mut Context<'_>, rate: u64) -> Poll<usize> {
        if let Some(timer) = &mut self.timer {
            ready!(timer.as_mut().poll(cx));
        }
        let now = Instant::now();
        let nanos = u64::try_from((now - self.updated).as_nanos()).unwrap_or(u64::MAX);
        let earned = nanos.saturating_mul(rate).min(self.capacity);
        self.credit = (self.credit + earned).min(self.capacity);
        self.updated = now;
        let available = self.credit / NANOS_PER_SECOND;
        if available != 0 {
            self.timer = None;
            return Poll::Ready(usize::try_from(available).expect("the relay burst fits in usize"));
        }
        // Refill the chunk before waking to avoid scheduling a timer for each byte.
        let delay = Duration::from_nanos((self.refill - self.credit).div_ceil(rate));
        let mut timer = Box::pin(time::sleep_until(now + delay));
        // Register the waker before returning, even when the deadline is very close.
        if timer.as_mut().poll(cx).is_ready() {
            cx.waker().wake_by_ref();
        }
        self.timer = Some(timer);
        Poll::Pending
    }

    fn consume(&mut self, bytes: usize) {
        self.credit -= bytes as u64 * NANOS_PER_SECOND;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    #[tokio::test]
    async fn configuration_updates_without_restarting_the_reader() {
        let directory =
            std::env::temp_dir().join(format!("kit-bandwidth-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&directory).unwrap();
        assert_eq!(load(&directory).await.unwrap(), None);
        let limit = NonZeroU32::new(64);
        save(&directory, limit).unwrap();
        assert_eq!(read(&directory).unwrap(), limit);
        assert_eq!(load(&directory).await.unwrap(), limit);
        save(&directory, None).unwrap();
        assert_eq!(load(&directory).await.unwrap(), None);
        std::fs::write(directory.join(CONFIG), "invalid\n").unwrap();
        assert!(load(&directory).await.is_err());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn directions_and_connections_have_independent_budgets() {
        const DATA: [u8; 128] = [42; 128];
        let limit = NonZeroU32::new(1);
        let (first, mut first_peer) = tokio::io::duplex(DATA.len());
        let (second, mut second_peer) = tokio::io::duplex(DATA.len());
        let (mut incoming, mut outgoing) = tokio::io::split(Stream::new(first, limit));
        let mut other = Stream::new(second, limit);
        first_peer.write_all(&DATA).await.unwrap();
        second_peer.write_all(&DATA).await.unwrap();
        let mut download = [0; DATA.len()];
        let mut independent = [0; DATA.len()];
        let started = Instant::now();
        let (read, write, read_other) = tokio::join!(
            incoming.read_exact(&mut download),
            outgoing.write_all(&DATA),
            other.read_exact(&mut independent),
        );
        read.unwrap();
        write.unwrap();
        read_other.unwrap();
        assert!(started.elapsed() >= Duration::from_millis(115));
        assert!(started.elapsed() < Duration::from_millis(170));
        assert_eq!(download, DATA);
        assert_eq!(independent, DATA);
        first_peer.read_exact(&mut download).await.unwrap();
        assert_eq!(download, DATA);
    }
}
