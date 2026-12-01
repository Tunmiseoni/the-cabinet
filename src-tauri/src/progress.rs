use serde::Serialize;
use std::cell::Cell;
use std::io::Write;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub label: String,
    pub done: u64,
    pub total: Option<u64>,
    pub finished: bool,
}

type Sink = Box<dyn Fn(&Report) + Send + Sync>;

static SINK: OnceLock<Sink> = OnceLock::new();

thread_local! {
    static EXPECTED: Cell<Option<u64>> = const { Cell::new(None) };
}

pub fn set_sink(sink: Sink) {
    let _ = SINK.set(sink);
}

pub fn expect(total: Option<u64>) {
    EXPECTED.with(|expected| expected.set(total));
}

fn emit(report: &Report) {
    if let Some(sink) = SINK.get() {
        sink(report);
    }
}

pub struct Counted<W: Write> {
    inner: W,
    label: String,
    done: u64,
    total: Option<u64>,
    last: Instant,
}

impl<W: Write> Counted<W> {
    pub fn new(inner: W, label: impl Into<String>, done: u64, total: Option<u64>) -> Self {
        EXPECTED.with(|expected| expected.set(None));
        let counted = Self {
            inner,
            label: label.into(),
            done,
            total,
            last: Instant::now(),
        };
        counted.send(false);
        counted
    }

    fn send(&self, finished: bool) {
        emit(&Report {
            label: self.label.clone(),
            done: self.done,
            total: self.total.or_else(|| EXPECTED.with(Cell::get)),
            finished,
        });
    }
}

impl<W: Write> Write for Counted<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let written = self.inner.write(buf)?;
        self.done += written as u64;
        if self.last.elapsed() >= EVERY {
            self.last = Instant::now();
            self.send(false);
        }
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

impl<W: Write> Drop for Counted<W> {
    fn drop(&mut self) {
        self.send(true);
    }
}
