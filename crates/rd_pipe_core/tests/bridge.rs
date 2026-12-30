// Copyright (C) 2026 Leonard de Ruijter
// Integration tests that drive a Bridge against a real named-pipe client.

mod common;

use common::{DEADLINE, Sink, wait_until};
use rd_pipe_core::{Bridge, pipe_name};
use std::fs::File;
use std::io::{self, Read, Write};
use std::sync::mpsc;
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

/// Waits for the bridge to close the channel once, then checks that the pipe is gone.
fn assert_channel_closed_and_pipe_gone(sink: &Sink, pipe: &str) {
	assert!(wait_until(|| sink.is_released()), "the bridge still holds the channel");
	assert_eq!(sink.closes(), 1);
	let gone = File::open(pipe).expect_err("the pipe still exists");
	assert_eq!(gone.kind(), io::ErrorKind::NotFound, "unexpected error: {gone}");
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
	let (read_tx, read_rx) = mpsc::channel();
	std::thread::spawn(move || {
		let mut buf = [0u8; 9];
		let _ = read_tx.send(reader.read_exact(&mut buf).map(|()| buf));
	});
	let buf = read_rx.recv_timeout(DEADLINE).expect("client read timed out").expect("client read");
	assert_eq!(&buf, b"to client");

	drop(client);
	assert_channel_closed_and_pipe_gone(&sink, &pipe);
	assert_eq!(sink.bytes(), b"to channel");
}

#[test]
fn client_gone_before_accept_is_skipped() {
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

	let mut client = connect_client(&pipe);
	client.write_all(b"up").expect("client write");
	assert!(wait_until(|| sink.bytes() == b"up"), "got {:?}", sink.bytes());
	assert_eq!(sink.closes(), 0);
}

#[test]
fn message_of_a_client_gone_before_accept_arrives() {
	let pipe = pipe_name("core_early_message", std::process::id() as usize);
	let sink = Sink::default();
	let _bridge = Bridge::new(
		&pipe,
		{
			let sink = sink.clone();
			let pipe = pipe.clone();
			move || {
				connect_client(&pipe).write_all(b"up")?;
				Ok(sink)
			}
		},
		Sink::close,
	)
	.expect("bridge");

	assert_channel_closed_and_pipe_gone(&sink, &pipe);
	assert_eq!(sink.bytes(), b"up");
}

#[test]
fn client_that_wrote_nothing_is_skipped() {
	let pipe = pipe_name("core_silent_client", std::process::id() as usize);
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

	let silent = connect_client(&pipe);
	assert!(wait_until(|| bridge.send(b"down").is_ok()), "the client was never accepted");
	drop(silent);

	let mut client = connect_client(&pipe);
	client.write_all(b"up").expect("client write");
	assert!(wait_until(|| sink.bytes() == b"up"), "got {:?}", sink.bytes());
	assert_eq!(sink.closes(), 0);
}

#[test]
fn stalled_client_that_wrote_nothing_closes_channel() {
	let pipe = pipe_name("core_stalled_client", std::process::id() as usize);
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

	let _client = connect_client(&pipe);
	let chunk = vec![0u8; 64 * 1024];
	assert!(wait_until(|| bridge.send(chunk.as_slice()).is_ok()), "the client was never accepted");
	let start = Instant::now();
	while bridge.send(chunk.as_slice()).is_ok() {
		assert!(start.elapsed() < DEADLINE, "the client was never disconnected");
	}
	assert_channel_closed_and_pipe_gone(&sink, &pipe);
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

#[test]
fn each_client_write_is_one_channel_write() {
	let pipe = pipe_name("core_messages", std::process::id() as usize);
	let sink = Sink::default();
	let (client_tx, client_rx) = mpsc::channel();
	let _bridge = Bridge::new(
		&pipe,
		{
			let sink = sink.clone();
			let pipe = pipe.clone();
			move || {
				// Both messages wait in the pipe before the bridge reads.
				let mut client = connect_client(&pipe);
				client.write_all(b"one")?;
				client.write_all(b"two")?;
				client_tx.send(client).map_err(io::Error::other)?;
				Ok(sink)
			}
		},
		Sink::close,
	)
	.expect("bridge");

	let _client = client_rx.recv_timeout(DEADLINE).expect("client");
	assert!(wait_until(|| sink.writes() == [b"one", b"two"]), "got {:?}", sink.writes());
}

#[test]
fn message_larger_than_the_read_buffer_is_one_channel_write() {
	let pipe = pipe_name("core_large_message", std::process::id() as usize);
	let sink = Sink::default();
	let _bridge = Bridge::new(
		&pipe,
		{
			let sink = sink.clone();
			move || Ok(sink)
		},
		Sink::close,
	)
	.expect("bridge");

	let mut client = connect_client(&pipe);
	let message: Vec<u8> = (0..150_000u32).map(|i| u8::try_from(i % 251).unwrap()).collect();
	client.write_all(&message).expect("client write");
	client.write_all(b"after").expect("client write");
	let expected = [message, b"after".to_vec()];
	assert!(
		wait_until(|| sink.writes() == expected),
		"got writes of {:?} bytes",
		sink.writes().iter().map(Vec::len).collect::<Vec<_>>()
	);
}
