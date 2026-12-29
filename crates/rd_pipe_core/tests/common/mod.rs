// Copyright (C) 2026 Leonard de Ruijter
// Shared helpers for the rd_pipe_core integration tests.

use std::io::{self, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const DEADLINE: Duration = Duration::from_secs(5);

/// Channel side of a bridge: records every byte written to it and counts its closes.
#[derive(Clone, Default)]
pub struct Sink {
	bytes: Arc<Mutex<Vec<u8>>>,
	closes: Arc<AtomicUsize>,
}

impl Sink {
	pub fn bytes(&self) -> Vec<u8> {
		self.bytes.lock().unwrap().clone()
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
		Arc::strong_count(&self.bytes) == 1
	}
}

impl Write for Sink {
	fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
		self.bytes.lock().unwrap().extend_from_slice(buf);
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
