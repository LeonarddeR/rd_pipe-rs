// Copyright (C) 2026 Leonard de Ruijter
// Integration tests that drive a Bridge against the mocked pipe.

mod common;

use common::{DEADLINE, Sink, wait_until};
use rd_pipe_core::{Bridge, MockCtrl};

fn mocked_bridge() -> (Bridge, MockCtrl, Sink) {
	let sink = Sink::default();
	let (bridge, ctrl) = Bridge::new_mocked(
		{
			let sink = sink.clone();
			move || Ok(sink)
		},
		Sink::close,
	)
	.expect("mocked bridge");
	(bridge, ctrl, sink)
}

/// Returns a mocked bridge that has forwarded `up` from its client.
fn connected_bridge() -> (Bridge, MockCtrl, Sink) {
	let (bridge, ctrl, sink) = mocked_bridge();
	ctrl.connect();
	ctrl.write(b"up");
	assert!(wait_until(|| sink.bytes() == b"up"), "got {:?}", sink.bytes());
	(bridge, ctrl, sink)
}

#[test]
fn connect_error_is_retried() {
	let (bridge, ctrl, sink) = mocked_bridge();
	ctrl.fail_next_connect();
	ctrl.connect();
	ctrl.write(b"up");
	assert!(wait_until(|| sink.bytes() == b"up"), "got {:?}", sink.bytes());
	bridge.send(b"down").expect("send");
	assert_eq!(ctrl.read(DEADLINE), b"down");
}

/// Applies `end` to a connected bridge, then checks that the client is
/// disconnected and the channel is closed once.
fn ending_the_client_closes_the_channel(end: impl FnOnce(&Bridge, &MockCtrl)) {
	let (bridge, ctrl, sink) = connected_bridge();
	end(&bridge, &ctrl);
	assert!(wait_until(|| sink.is_released()), "the bridge still holds the channel");
	assert_eq!(sink.closes(), 1);
	assert!(!ctrl.is_connected(), "client still connected");
	assert_eq!(sink.bytes(), b"up");
	let err = bridge.send(b"late").expect_err("the client is gone");
	assert!(err.is_not_connected(), "unexpected error: {err}");
}

#[test]
fn client_disconnect_closes_channel() {
	ending_the_client_closes_the_channel(|_, ctrl| ctrl.disconnect());
}

#[test]
fn read_error_closes_channel() {
	ending_the_client_closes_the_channel(|_, ctrl| ctrl.fail_next_read());
}

#[test]
fn write_error_closes_channel() {
	ending_the_client_closes_the_channel(|bridge, ctrl| {
		ctrl.fail_next_write();
		bridge.send(b"chunk").expect("send");
	});
}

#[test]
fn short_write_closes_channel() {
	ending_the_client_closes_the_channel(|bridge, ctrl| {
		ctrl.short_next_write();
		bridge.send(b"chunk").expect("send");
	});
}

#[test]
fn close_with_a_client_does_not_close_the_channel_again() {
	let (bridge, ctrl, sink) = connected_bridge();
	bridge.close();
	assert!(wait_until(|| !ctrl.is_connected()), "pipe instance still open");
	assert!(wait_until(|| sink.is_released()), "the bridge still holds the channel");
	assert_eq!(sink.closes(), 0);
	assert_eq!(sink.bytes(), b"up");
}
