// Copyright (C) 2026 Leonard de Ruijter
// Integration tests that drive a Bridge against the mocked pipe.

mod common;

use common::{DEADLINE, Sink, XOFF, XON, wait_until};
use rd_pipe_core::Bridge;

fn mocked_bridge() -> (Bridge, rd_pipe_core::MockCtrl, Sink) {
	let sink = Sink::default();
	let (bridge, ctrl) = Bridge::new_mocked({
		let sink = sink.clone();
		move || Ok(sink)
	})
	.expect("mocked bridge");
	(bridge, ctrl, sink)
}

#[test]
fn connect_error_is_retried() {
	let (bridge, ctrl, sink) = mocked_bridge();
	ctrl.fail_next_connect();
	ctrl.connect();
	assert!(wait_until(|| sink.bytes() == [XON]), "no XON after retry, got {:?}", sink.bytes());

	ctrl.write(b"up");
	let expected: Vec<u8> = [&[XON][..], b"up"].concat();
	assert!(wait_until(|| sink.bytes() == expected), "got {:?}", sink.bytes());
	bridge.send(b"down").expect("send");
	assert_eq!(ctrl.read(DEADLINE), b"down");
}

#[test]
fn short_write_disconnects_client_and_next_client_is_accepted() {
	let (bridge, ctrl, sink) = mocked_bridge();
	ctrl.connect();
	assert!(wait_until(|| sink.bytes() == [XON]), "no XON, got {:?}", sink.bytes());

	ctrl.short_next_write();
	bridge.send(b"chunk").expect("send");
	assert!(wait_until(|| !ctrl.is_connected()), "client still connected");
	assert!(wait_until(|| sink.bytes() == [XON, XOFF]), "no XOFF, got {:?}", sink.bytes());

	ctrl.connect();
	assert!(wait_until(|| sink.bytes() == [XON, XOFF, XON]), "no XON, got {:?}", sink.bytes());
}

#[test]
fn write_error_disconnects_client_and_next_client_is_accepted() {
	let (bridge, ctrl, sink) = mocked_bridge();
	ctrl.connect();
	assert!(wait_until(|| sink.bytes() == [XON]), "no XON, got {:?}", sink.bytes());

	ctrl.fail_next_write();
	bridge.send(b"chunk").expect("send");
	assert!(wait_until(|| !ctrl.is_connected()), "client still connected");
	assert!(wait_until(|| sink.bytes() == [XON, XOFF]), "no XOFF, got {:?}", sink.bytes());

	ctrl.connect();
	assert!(wait_until(|| sink.bytes() == [XON, XOFF, XON]), "no XON, got {:?}", sink.bytes());
}

#[test]
fn read_error_writes_xoff() {
	let (_bridge, ctrl, sink) = mocked_bridge();
	ctrl.connect();
	assert!(wait_until(|| sink.bytes() == [XON]), "no XON, got {:?}", sink.bytes());

	ctrl.fail_next_read();
	assert!(wait_until(|| sink.bytes() == [XON, XOFF]), "no XOFF, got {:?}", sink.bytes());
	assert!(wait_until(|| !ctrl.is_connected()), "client still connected");
}
