// Copyright (C) 2026 Leonard de Ruijter
// Integration test that loads rd_pipe.dll with IronRDP's DVC plugin loader.

mod common;

use ironrdp_dvc::DvcChannelListener;
use ironrdp_dvc_com_plugin::load_dvc_plugin_listeners;
use std::io::{ErrorKind, Write};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

/// Channel name no other test uses, because the test finds the pipe by this name.
const CHANNEL_NAME: &str = "RdPipeIronRdp";
/// Channel id the test opens the channel with.
const CHANNEL_ID: u8 = 7;
const TIMEOUT: Duration = Duration::from_secs(5);

/// Waits for the plugin's pipe and returns the id at the end of its name.
fn wait_for_pipe_id() -> usize {
	let prefix = format!("RDPipe_{CHANNEL_NAME}_");
	let end = Instant::now() + TIMEOUT;
	loop {
		let id = std::fs::read_dir(r"\\.\pipe\")
			.expect("list pipes")
			.flatten()
			.find_map(|entry| entry.file_name().to_str()?.strip_prefix(&prefix)?.parse().ok());
		if let Some(id) = id {
			return id;
		}
		assert!(Instant::now() < end, "the plugin created no pipe for the channel");
		std::thread::sleep(Duration::from_millis(25));
	}
}

/// Returns the payload of the next message the plugin sends to the server.
fn recv_payload(messages: &Receiver<Vec<u8>>) -> Vec<u8> {
	let pdu = messages.recv_timeout(TIMEOUT).expect("no message from the plugin");
	// A DYNVC_DATA PDU with a one-byte channel id starts with 0x30 and that id.
	pdu.strip_prefix(&[0x30, CHANNEL_ID])
		.unwrap_or_else(|| panic!("not a data PDU for channel {CHANNEL_ID}: {pdu:02x?}"))
		.to_vec()
}

#[test]
fn ironrdp_loads_plugin_by_path_and_bridges_channel() {
	let hkcu = common::HkcuOverride::new().expect("override hkcu");
	hkcu.write_channel_names(&[CHANNEL_NAME]).expect("write channel names");

	let (sender, messages) = mpsc::channel();
	let mut listeners = load_dvc_plugin_listeners(&common::dll_path(), move || {
		let sender = sender.clone();
		Box::new(move |_channel_id, batch| {
			for message in batch {
				let pdu = message.encode_unframed_pdu().expect("encode message");
				sender.send(pdu).expect("test ended");
			}
			Ok(())
		})
	})
	.expect("IronRDP failed to load the plugin");

	let mut channel = listeners
		.iter_mut()
		.find(|listener| listener.channel_name() == CHANNEL_NAME)
		.expect("no listener for the channel")
		.create(CHANNEL_ID.into())
		.expect("listener refused the channel");
	channel.start(CHANNEL_ID.into()).expect("start channel");
	let pipe_id = wait_for_pipe_id();

	let mut client = common::connect_pipe_client(CHANNEL_NAME, pipe_id, TIMEOUT);
	assert_eq!(recv_payload(&messages), [0x11], "expected XON on connect");

	client.write_all(b"hello").expect("pipe write");
	assert_eq!(recv_payload(&messages), b"hello");

	channel.process(CHANNEL_ID.into(), b"world").expect("process server data");
	let received = common::read_exact_with_timeout(&client, 5, TIMEOUT).expect("pipe read");
	assert_eq!(received, b"world");

	drop(client);
	assert_eq!(recv_payload(&messages), [0x13], "expected XOFF on disconnect");

	let client = common::connect_pipe_client(CHANNEL_NAME, pipe_id, TIMEOUT);
	assert_eq!(recv_payload(&messages), [0x11], "expected XON on reconnect");

	channel.close(CHANNEL_ID.into());
	let end = common::read_exact_with_timeout(&client, 1, TIMEOUT).expect_err("pipe still open");
	assert_eq!(end.kind(), ErrorKind::UnexpectedEof);
}
