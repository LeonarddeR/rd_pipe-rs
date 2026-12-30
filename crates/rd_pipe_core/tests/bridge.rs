// Copyright (C) 2026 Leonard de Ruijter
// Integration tests that drive a Bridge against a real named-pipe client.

mod common;

use common::{DEADLINE, Sink, wait_until};
use rd_pipe_core::{Bridge, pipe_name};
use std::fs::File;
use std::io::{self, Read, Write};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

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
	let bridge = Bridge::new(&pipe, || Ok(Sink::default()), Sink::close).expect("bridge");
	let err = bridge.send(b"early").expect_err("no client is connected");
	assert!(err.is_not_connected(), "unexpected error: {err}");
}

#[test]
fn failing_connect_fails_new() {
	let pipe = pipe_name("core_connect_fails", std::process::id() as usize);
	let result = Bridge::new(&pipe, || Err::<Sink, _>(io::Error::other("no channel")), Sink::close);
	assert!(result.is_err(), "Bridge::new succeeded without a channel writer");
}

#[test]
fn data_flows_both_ways_until_the_client_disconnects() {
	let pipe = pipe_name("core_round_trip", std::process::id() as usize);
	let sink = Sink::default();
	let bridge = Bridge::new(
		&pipe,
		{
			let sink = sink.clone();
			move || Ok(sink)
		},
		Sink::close,
	)
	.expect("bridge");

	let mut client = connect_client(&pipe);
	client.write_all(b"to channel").expect("client write");
	assert!(wait_until(|| sink.bytes() == b"to channel"), "got {:?}", sink.bytes());

	bridge.send(b"to client").expect("send");
	let mut reader = client.try_clone().expect("client handle");
	let (read_tx, read_rx) = std::sync::mpsc::channel();
	std::thread::spawn(move || {
		let mut buf = [0u8; 9];
		let _ = read_tx.send(reader.read_exact(&mut buf).map(|()| buf));
	});
	let buf = read_rx.recv_timeout(DEADLINE).expect("client read timed out").expect("client read");
	assert_eq!(&buf, b"to client");

	drop(client);
	assert!(wait_until(|| sink.is_released()), "the bridge still holds the channel");
	assert_eq!(sink.closes(), 1);
	assert_eq!(sink.bytes(), b"to channel");
	let gone = File::open(&pipe).expect_err("the pipe still exists");
	assert_eq!(gone.kind(), io::ErrorKind::NotFound, "unexpected error: {gone}");
}

#[test]
fn client_gone_before_accept_closes_channel() {
	let pipe = pipe_name("core_early_disconnect", std::process::id() as usize);
	let sink = Sink::default();
	let _bridge = Bridge::new(
		&pipe,
		{
			let sink = sink.clone();
			let pipe = pipe.clone();
			move || {
				drop(connect_client(&pipe));
				Ok(sink)
			}
		},
		Sink::close,
	)
	.expect("bridge");

	assert!(wait_until(|| sink.is_released()), "the bridge still holds the channel");
	assert_eq!(sink.closes(), 1);
	let gone = File::open(&pipe).expect_err("the pipe still exists");
	assert_eq!(gone.kind(), io::ErrorKind::NotFound, "unexpected error: {gone}");
}

#[test]
fn buffered_channel_writer_is_flushed() {
	let pipe = pipe_name("core_buffered", std::process::id() as usize);
	let sink = Sink::default();
	let _bridge = Bridge::new(
		&pipe,
		{
			let sink = sink.clone();
			move || Ok(io::BufWriter::new(sink))
		},
		drop,
	)
	.expect("bridge");

	let mut client = connect_client(&pipe);
	client.write_all(b"up").expect("client write");
	assert!(wait_until(|| sink.bytes() == b"up"), "got {:?}", sink.bytes());
}

/// Channel writer that records each write and blocks in the first one until released.
struct BlockingWriter {
	writes: Sender<Vec<u8>>,
	release: Option<Receiver<()>>,
}

impl Write for BlockingWriter {
	fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
		self.writes.send(buf.to_vec()).map_err(io::Error::other)?;
		if let Some(release) = self.release.take() {
			release.recv().map_err(io::Error::other)?;
		}
		Ok(buf.len())
	}

	fn flush(&mut self) -> io::Result<()> {
		Ok(())
	}
}

#[test]
fn each_client_write_is_one_channel_write() {
	let pipe = pipe_name("core_messages", std::process::id() as usize);
	let (writes_tx, writes) = mpsc::channel();
	let (release, release_rx) = mpsc::channel();
	let _bridge = Bridge::new(
		&pipe,
		move || Ok(BlockingWriter { writes: writes_tx, release: Some(release_rx) }),
		drop,
	)
	.expect("bridge");

	let mut client = connect_client(&pipe);
	client.write_all(b"zero").expect("client write");
	// The bridge blocks in its first channel write, so both messages wait in the pipe.
	assert_eq!(writes.recv_timeout(DEADLINE).expect("first channel write"), b"zero");
	client.write_all(b"one").expect("client write");
	client.write_all(b"two").expect("client write");
	release.send(()).expect("release");

	assert_eq!(writes.recv_timeout(DEADLINE).expect("second channel write"), b"one");
	assert_eq!(writes.recv_timeout(DEADLINE).expect("third channel write"), b"two");
}

#[test]
fn message_larger_than_the_read_buffer_is_one_channel_write() {
	let pipe = pipe_name("core_large_message", std::process::id() as usize);
	let (writes_tx, writes) = mpsc::channel();
	let _bridge =
		Bridge::new(&pipe, move || Ok(BlockingWriter { writes: writes_tx, release: None }), drop)
			.expect("bridge");

	let mut client = connect_client(&pipe);
	let message: Vec<u8> = (0..150_000u32).map(|i| u8::try_from(i % 251).unwrap()).collect();
	client.write_all(&message).expect("client write");
	client.write_all(b"after").expect("client write");

	let first = writes.recv_timeout(DEADLINE).expect("first channel write");
	assert!(first == message, "the first channel write has {} bytes", first.len());
	assert_eq!(writes.recv_timeout(DEADLINE).expect("second channel write"), b"after");
}
