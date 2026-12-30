// Copyright (C) 2026 Leonard de Ruijter
// Shared helpers for the rd_pipe_core integration tests.

use std::io::{self, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const DEADLINE: Duration = Duration::from_secs(5);

/// Channel side of a bridge: records every write to it and counts its closes.
#[derive(Clone, Default)]
pub struct Sink {
	writes: Arc<Mutex<Vec<Vec<u8>>>>,
	closes: Arc<AtomicUsize>,
}

impl Sink {
	pub fn writes(&self) -> Vec<Vec<u8>> {
		self.writes.lock().unwrap().clone()
	}

	pub fn bytes(&self) -> Vec<u8> {
		self.writes().concat()
	}

	/// Closes the channel.
	pub fn close(self) {
		self.closes.fetch_add(1, Ordering::SeqCst);
	}

	pub fn closes(&self) -> usize {
		self.closes.load(Ordering::SeqCst)
	}

	/// Whether every other clone has been dropped.
	pub fn is_released(&self) -> bool {
		Arc::strong_count(&self.writes) == 1
	}
}

impl Write for Sink {
	fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
		self.writes.lock().unwrap().push(buf.to_vec());
		Ok(buf.len())
	}

	fn flush(&mut self) -> io::Result<()> {
		Ok(())
	}
}

/// Polls `pred` every 10 ms until it holds or [`DEADLINE`] passes.
pub fn wait_until(mut pred: impl FnMut() -> bool) -> bool {
	let start = Instant::now();
	while start.elapsed() < DEADLINE {
		if pred() {
			return true;
		}
		std::thread::sleep(Duration::from_millis(10));
	}
	pred()
}
