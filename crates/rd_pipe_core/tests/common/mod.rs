// Copyright (C) 2026 Leonard de Ruijter
// Shared helpers for the rd_pipe_core integration tests.

#![allow(dead_code)]

use std::io::{self, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const XON: u8 = 0x11;
pub const XOFF: u8 = 0x13;
pub const DEADLINE: Duration = Duration::from_secs(5);

/// Channel side of a bridge: records every byte written to it.
#[derive(Clone, Default)]
pub struct Sink(Arc<Mutex<Vec<u8>>>);

impl Sink {
	pub fn bytes(&self) -> Vec<u8> {
		self.0.lock().unwrap().clone()
	}
}

impl Write for Sink {
	fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
		self.0.lock().unwrap().extend_from_slice(buf);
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
