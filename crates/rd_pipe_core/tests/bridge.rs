// Copyright (C) 2026 Leonard de Ruijter
// Integration tests that drive a Bridge against a real named-pipe client.

use rd_pipe_core::{Bridge, pipe_name};
use std::fs::File;
use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const XON: u8 = 0x11;
const XOFF: u8 = 0x13;
const DEADLINE: Duration = Duration::from_secs(5);

/// Channel side of the bridge: records every byte written to it.
#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Sink {
	fn bytes(&self) -> Vec<u8> {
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

fn wait_until(mut pred: impl FnMut() -> bool) -> bool {
	let start = Instant::now();
	while start.elapsed() < DEADLINE {
		if pred() {
			return true;
		}
		std::thread::sleep(Duration::from_millis(10));
	}
	pred()
}

fn connect_client(pipe: &str) -> File {
	let start = Instant::now();
	loop {
		match std::fs::OpenOptions::new().read(true).write(true).open(pipe) {
			Ok(client) => return client,
			Err(e) if start.elapsed() > DEADLINE => panic!("pipe {pipe} never accepted: {e}"),
			Err(_) => std::thread::sleep(Duration::from_millis(10)),
		}
	}
}

#[test]
fn send_without_client_is_not_connected() {
	let pipe = pipe_name("core_no_client", std::process::id() as usize);
	let bridge = Bridge::new(&pipe, || Ok(Sink::default())).expect("bridge");
	let err = bridge.send(b"early").expect_err("no client is connected");
	assert!(err.is_not_connected(), "unexpected error: {err}");
}

#[test]
fn failing_connect_fails_new() {
	let pipe = pipe_name("core_connect_fails", std::process::id() as usize);
	let result = Bridge::new(&pipe, || Err::<Sink, _>(io::Error::other("no channel")));
	assert!(result.is_err(), "Bridge::new succeeded without a channel writer");
}

#[test]
fn data_flows_both_ways_with_flow_control() {
	let pipe = pipe_name("core_round_trip", std::process::id() as usize);
	let sink = Sink::default();
	let bridge = Bridge::new(&pipe, {
		let sink = sink.clone();
		move || Ok(sink)
	})
	.expect("bridge");

	let mut client = connect_client(&pipe);
	assert!(wait_until(|| sink.bytes() == [XON]), "no XON, got {:?}", sink.bytes());

	bridge.send(b"to client").expect("send");
	let mut reader = client.try_clone().expect("client handle");
	let (read_tx, read_rx) = std::sync::mpsc::channel();
	std::thread::spawn(move || {
		let mut buf = [0u8; 9];
		let _ = read_tx.send(reader.read_exact(&mut buf).map(|()| buf));
	});
	let buf = read_rx.recv_timeout(DEADLINE).expect("client read timed out").expect("client read");
	assert_eq!(&buf, b"to client");

	client.write_all(b"to channel").expect("client write");
	let expected: Vec<u8> = [&[XON][..], b"to channel"].concat();
	assert!(wait_until(|| sink.bytes() == expected), "got {:?}", sink.bytes());

	drop(client);
	assert!(wait_until(|| sink.bytes().last() == Some(&XOFF)), "no XOFF, got {:?}", sink.bytes());
}

#[test]
fn buffered_channel_writer_is_flushed() {
	let pipe = pipe_name("core_buffered", std::process::id() as usize);
	let sink = Sink::default();
	let _bridge = Bridge::new(&pipe, {
		let sink = sink.clone();
		move || Ok(io::BufWriter::new(sink))
	})
	.expect("bridge");

	let mut client = connect_client(&pipe);
	assert!(wait_until(|| sink.bytes() == [XON]), "no XON, got {:?}", sink.bytes());

	client.write_all(b"up").expect("client write");
	let expected: Vec<u8> = [&[XON][..], b"up"].concat();
	assert!(wait_until(|| sink.bytes() == expected), "got {:?}", sink.bytes());
}
