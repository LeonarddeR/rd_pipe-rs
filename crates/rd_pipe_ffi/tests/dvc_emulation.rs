// Copyright (C) 2026 Leonard de Ruijter
// End-to-end integration tests for the rd_pipe COM plugin.

mod common;

use common::bindings::Windows::Win32::{
	E_UNEXPECTED, ERROR_PIPE_NOT_CONNECTED, IWTSListenerCallback, IWTSPlugin, IWTSVirtualChannel,
	IWTSVirtualChannelCallback, IWTSVirtualChannelManager,
};
use serial_test::serial;
use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_core::{Interface, WIN32_ERROR};

/// Calls the plugin's `Initialize` with `mgr`.
fn initialize(plugin: &IWTSPlugin, mgr: &IWTSVirtualChannelManager) -> windows_core::Result<()> {
	// SAFETY: `plugin` and `mgr` are live COM interfaces.
	unsafe { plugin.Initialize(mgr) }.ok()
}

/// Calls the channel callback's `OnClose`.
fn on_close(cb: &IWTSVirtualChannelCallback) -> windows_core::Result<()> {
	// SAFETY: `cb` is a live channel callback.
	unsafe { cb.OnClose() }.ok()
}

/// Forwards `data` to the plugin's `OnDataReceived` as length and pointer.
fn on_data_received(cb: &IWTSVirtualChannelCallback, data: &[u8]) -> windows_core::Result<()> {
	// SAFETY: `data` holds `data.len()` readable bytes for the duration of the call; the
	// plugin only reads them.
	unsafe { cb.OnDataReceived(u32::try_from(data.len()).unwrap(), data.as_ptr().cast_mut()) }.ok()
}

#[test]
#[serial]
fn factory_creates_plugin() {
	let _hkcu = common::HkcuOverride::new().expect("override hkcu");
	let dll = common::DllHandle::load();
	let plugin = common::create_plugin(dll);
	// create_plugin succeeds => DllGetClassObject + CreateInstance(IWTSPlugin) both worked.
	drop(plugin);
}

#[test]
#[serial]
fn initialize_creates_listeners_per_channel() {
	let hkcu = common::HkcuOverride::new().expect("override hkcu");
	hkcu.write_channel_names(&["RdPipeTest"]).expect("write channel names");

	let dll = common::DllHandle::load();
	let plugin = common::create_plugin(dll);

	let (mgr_iface, mgr_state) = common::FakeChannelMgr::new();
	initialize(&plugin, &mgr_iface).expect("Initialize failed");

	let events = mgr_state.events.lock().clone();
	// Plugin reads both HKCU (redirected to hive) and HKLM (not redirected).
	// HKLM may contribute empty or extra names on registered machines; only
	// assert that the expected name is present.
	let names: std::collections::HashSet<String> = events
		.iter()
		.map(|e| match e {
			common::MgrEvent::CreateListener { name } => name.clone(),
		})
		.collect();
	assert!(names.contains("RdPipeTest"), "expected CreateListener(\"RdPipeTest\"), got {names:?}");

	drop(plugin);
}

/// `VirtualChannelGetInstance` fills one entry of a larger array with a working plugin.
#[test]
#[serial]
fn exported_plugin_creates_listener() {
	let hkcu = common::HkcuOverride::new().expect("override hkcu");
	hkcu.write_channel_names(&["RdPipeTest"]).expect("write channel names");

	let get_instance = common::virtual_channel_get_instance(common::DllHandle::load());
	let mut plugins = [core::ptr::null_mut(); 2];
	let mut count = 2;
	// SAFETY: `plugins` holds `count` entries; all pointers are valid for the duration of the call.
	unsafe { get_instance(&IWTSPlugin::IID, &raw mut count, plugins.as_mut_ptr()) }
		.ok()
		.expect("VirtualChannelGetInstance failed");
	assert_eq!(count, 1);
	assert!(!plugins[0].is_null(), "no plugin in the array");
	assert!(plugins[1].is_null(), "second array entry written");
	// SAFETY: the export succeeded and handed over an `IWTSPlugin` reference.
	let plugin = unsafe { IWTSPlugin::from_raw(plugins[0]) };

	let (mgr_iface, mgr_state) = common::FakeChannelMgr::new();
	initialize(&plugin, &mgr_iface).expect("Initialize failed");
	get_listener_cb(&mgr_state, "RdPipeTest");
}

/// Get the first listener callback with the given channel name from mgr state.
fn get_listener_cb(mgr_state: &common::FakeMgrState, name: &str) -> IWTSListenerCallback {
	mgr_state
		.listeners
		.lock()
		.iter()
		.find(|(n, _)| n == name)
		.unwrap_or_else(|| panic!("no listener for channel {name:?}"))
		.1
		.resolve()
		.expect("resolve listener callback")
}

/// Poll `pred` every 25 ms until it returns true or `deadline` elapses.
fn wait_until(deadline: Duration, mut pred: impl FnMut() -> bool) -> bool {
	let end = Instant::now() + deadline;
	loop {
		if pred() {
			return true;
		}
		if Instant::now() >= end {
			return false;
		}
		std::thread::sleep(Duration::from_millis(25));
	}
}

/// Wait for the plugin's first channel write after a client connects (XON),
/// which also means the pipe writer is registered.
fn wait_for_xon(chan_state: &common::FakeChannelState) {
	assert!(
		wait_until(Duration::from_secs(5), || !chan_state.snapshot_writes().is_empty()),
		"timed out waiting for XON"
	);
}

/// Wait for XOFF (0x13) to appear among the channel writes.
fn wait_for_xoff(chan_state: &common::FakeChannelState) {
	assert!(
		wait_until(Duration::from_secs(5), || chan_state.flat_writes().contains(&0x13u8)),
		"XOFF never written; got {:?}",
		chan_state.flat_writes()
	);
}

/// Everything the single-channel lifecycle tests share: registry override,
/// loaded plugin, an initialized "`RdPipeTest`" channel and its callback.
/// Fields drop in declaration order: plugin first, registry override last.
struct ChannelFixture {
	_plugin: IWTSPlugin,
	chan_cb: IWTSVirtualChannelCallback,
	chan_state: Arc<common::FakeChannelState>,
	_channel: IWTSVirtualChannel,
	addr: usize,
	_hkcu: common::HkcuOverride,
}

fn setup_channel() -> ChannelFixture {
	let hkcu = common::HkcuOverride::new().expect("override hkcu");
	hkcu.write_channel_names(&["RdPipeTest"]).expect("write channel names");

	let dll = common::DllHandle::load();
	let plugin = common::create_plugin(dll);

	let (mgr_iface, mgr_state) = common::FakeChannelMgr::new();
	initialize(&plugin, &mgr_iface).expect("Initialize");

	let listener_cb = get_listener_cb(&mgr_state, "RdPipeTest");
	let (channel_iface, chan_state) = common::FakeVirtualChannel::new();
	let chan_cb = common::trigger_new_channel(&listener_cb, &channel_iface);
	let addr = common::channel_addr(&channel_iface);

	ChannelFixture {
		_plugin: plugin,
		chan_cb,
		chan_state,
		_channel: channel_iface,
		addr,
		_hkcu: hkcu,
	}
}

impl ChannelFixture {
	/// Connects a pipe client and returns it once the plugin has written XON.
	fn connect_client_and_wait_for_xon(&self) -> std::fs::File {
		let client = common::connect_pipe_client("RdPipeTest", self.addr, Duration::from_secs(5));
		wait_for_xon(&self.chan_state);
		client
	}
}

#[test]
#[serial]
fn new_channel_connection_opens_named_pipe() {
	let fx = setup_channel();
	let _client = common::connect_pipe_client("RdPipeTest", fx.addr, Duration::from_secs(5));

	on_close(&fx.chan_cb).expect("OnClose");
}

#[test]
#[serial]
fn channel_to_pipe_round_trip() {
	let fx = setup_channel();
	let client = fx.connect_client_and_wait_for_xon();

	// Push data via OnDataReceived -> plugin writes to pipe -> client reads.
	let payload = b"world";
	on_data_received(&fx.chan_cb, payload).expect("OnDataReceived");

	let got = common::read_exact_with_timeout(&client, payload.len(), Duration::from_secs(5))
		.expect("read");
	assert_eq!(&got, b"world");

	on_close(&fx.chan_cb).expect("OnClose");
}

#[test]
#[serial]
fn pipe_close_writes_xoff_to_channel() {
	let fx = setup_channel();
	let client = fx.connect_client_and_wait_for_xon();

	// Drop client -> plugin read fails -> writes XOFF (0x13).
	drop(client);
	wait_for_xoff(&fx.chan_state);

	on_close(&fx.chan_cb).expect("OnClose");
}

#[test]
#[serial]
fn pipe_to_channel_round_trip() {
	let fx = setup_channel();
	let mut client = fx.connect_client_and_wait_for_xon();

	let first_writes = fx.chan_state.snapshot_writes();
	assert_eq!(first_writes[0], vec![0x11u8], "first write must be XON");

	// Write payload to pipe; assert it arrives on the channel.
	client.write_all(b"hello").expect("pipe write");
	client.flush().expect("pipe flush");

	assert!(
		wait_until(Duration::from_secs(5), || {
			let flat = fx.chan_state.flat_writes();
			// flat[0] is XON; rest should accumulate "hello".
			flat.len() > b"hello".len() && &flat[1..=b"hello".len()] == b"hello"
		}),
		"payload never arrived on channel; got {:?}",
		fx.chan_state.flat_writes()
	);

	on_close(&fx.chan_cb).expect("OnClose");
}

#[test]
#[serial]
fn initialize_with_empty_channels_returns_e_unexpected() {
	// Override HKCU but write NO ChannelNames.
	// HKLM is not redirected; this test assumes the DLL is not registered
	// in HKLM on the test machine (true in CI and fresh dev machines).
	// If rd_pipe IS registered in HKLM, Initialize may succeed — in that
	// case we accept Ok as well.
	let _hkcu = common::HkcuOverride::new().expect("override hkcu");

	let dll = common::DllHandle::load();
	let plugin = common::create_plugin(dll);

	let (mgr_iface, _state) = common::FakeChannelMgr::new();
	let result = initialize(&plugin, &mgr_iface);
	if let Err(e) = result {
		assert_eq!(e.code(), E_UNEXPECTED, "expected E_UNEXPECTED, got {e:?}");
	} else {
		// HKLM has ChannelNames registered — acceptable on registered machines.
	}

	drop(plugin);
}

#[test]
#[serial]
fn on_close_releases_pipe_writer() {
	let fx = setup_channel();
	let client = common::connect_pipe_client("RdPipeTest", fx.addr, Duration::from_secs(5));

	// Drop client so the plugin's reader observes the disconnect; this is the
	// path the plugin's writer release uses (end-of-reader-loop clears the slot).
	drop(client);

	// Call OnClose -> plugin signals shutdown and releases the writer slot.
	on_close(&fx.chan_cb).expect("OnClose");

	// Verify the writer is released: subsequent OnDataReceived must
	// return ERROR_PIPE_NOT_CONNECTED because the writer slot is None.
	let mut last = None;
	assert!(
		wait_until(Duration::from_secs(5), || {
			let result = on_data_received(&fx.chan_cb, b"after-close");
			let released = matches!(
				&result,
				Err(e) if e.code() == WIN32_ERROR(ERROR_PIPE_NOT_CONNECTED as u32).into()
			);
			last = Some(result);
			released
		}),
		"OnDataReceived after OnClose never returned ERROR_PIPE_NOT_CONNECTED; last: {last:?}"
	);
}

#[test]
#[serial]
fn multiple_channels_produce_multiple_listeners() {
	let hkcu = common::HkcuOverride::new().expect("override hkcu");
	hkcu.write_channel_names(&["ChanA", "ChanB"]).expect("write channel names");

	let dll = common::DllHandle::load();
	let plugin = common::create_plugin(dll);

	let (mgr_iface, mgr_state) = common::FakeChannelMgr::new();
	initialize(&plugin, &mgr_iface).expect("Initialize");

	let names: std::collections::HashSet<String> = mgr_state
		.events
		.lock()
		.iter()
		.map(|e| match e {
			common::MgrEvent::CreateListener { name } => name.clone(),
		})
		.collect();

	let expected: std::collections::HashSet<String> =
		["ChanA".to_string(), "ChanB".to_string()].into_iter().collect();
	// HKLM is not redirected, so machines with rd_pipe registered in HKLM
	// contribute extra channel names. Only assert expected ⊆ names.
	assert!(
		expected.is_subset(&names),
		"missing expected listener names. expected subset: {expected:?}, actual: {names:?}"
	);

	drop(plugin);
}

/// After a client disconnects, the plugin keeps the pipe name claimed
/// (same instance disconnected and reused), so a second client can connect
/// and the channel pump keeps working — in both directions.
#[test]
#[serial]
#[expect(clippy::naive_bytecount, reason = "counts XON bytes in a short test buffer")]
fn pipe_client_can_reconnect_after_disconnect() {
	let fx = setup_channel();
	let client = fx.connect_client_and_wait_for_xon();

	// Disconnect and wait for XOFF so the plugin has observed it.
	drop(client);
	wait_for_xoff(&fx.chan_state);

	// Second client connects to the same, still-claimed pipe name.
	let mut client2 = common::connect_pipe_client("RdPipeTest", fx.addr, Duration::from_secs(5));

	// Wait for the second XON.
	assert!(
		wait_until(Duration::from_secs(5), || {
			fx.chan_state.flat_writes().iter().filter(|&&b| b == 0x11u8).count() >= 2
		}),
		"second XON never written; got {:?}",
		fx.chan_state.flat_writes()
	);

	// Pipe -> channel still pumps after the reconnect.
	client2.write_all(b"again").expect("pipe write");
	client2.flush().expect("pipe flush");
	assert!(
		wait_until(Duration::from_secs(5), || {
			fx.chan_state.flat_writes().windows(b"again".len()).any(|w| w == b"again")
		}),
		"payload never arrived on channel after reconnect; got {:?}",
		fx.chan_state.flat_writes()
	);

	// Channel -> pipe still pumps after the reconnect.
	on_data_received(&fx.chan_cb, b"back").expect("OnDataReceived after reconnect");
	let got = common::read_exact_with_timeout(&client2, 4, Duration::from_secs(5))
		.expect("read after reconnect");
	assert_eq!(&got, b"back");

	on_close(&fx.chan_cb).expect("OnClose");
}

/// A pipe client that stops reading must never block the RDS callback
/// thread: `OnDataReceived` queues without blocking and, once the queued
/// backlog exceeds its budget, disconnects the stalled client.
#[test]
#[serial]
fn stalled_client_disconnected_at_cap() {
	let fx = setup_channel();

	// Client connects and never reads.
	let client = fx.connect_client_and_wait_for_xon();

	// Flood the channel with max-size chunks. Every call must return
	// promptly; once the backlog budget trips, the plugin disconnects the
	// stalled client and later calls fail with ERROR_PIPE_NOT_CONNECTED.
	let chunk = vec![0xA5u8; 64 * 1024];
	let mut disconnected = false;
	for _ in 0..1000 {
		let started = Instant::now();
		let result = on_data_received(&fx.chan_cb, &chunk);
		let elapsed = started.elapsed();
		assert!(
			elapsed < Duration::from_secs(2),
			"OnDataReceived blocked for {elapsed:?} with a stalled client"
		);
		match result {
			Ok(()) => {}
			Err(e) if e.code() == WIN32_ERROR(ERROR_PIPE_NOT_CONNECTED as u32).into() => {
				disconnected = true;
				break;
			}
			Err(e) => panic!("unexpected OnDataReceived error: {e:?}"),
		}
	}
	assert!(disconnected, "stalled client was never disconnected");

	// The plugin observed the disconnect: XOFF went to the channel.
	wait_for_xoff(&fx.chan_state);

	// The stalled client's connection is dead.
	let read_result = common::read_exact_with_timeout(&client, 1, Duration::from_secs(5));
	assert!(read_result.is_err(), "expected read failure on disconnected client");

	on_close(&fx.chan_cb).expect("OnClose");
}

/// A single chunk larger than the pipe buffer is forwarded intact: the DVC
/// framework places no upper bound on `OnDataReceived` size, and the blocking
/// pipe write drains fully as the client reads. The channel keeps working
/// afterwards.
#[test]
#[serial]
fn oversized_chunk_forwarded() {
	let fx = setup_channel();
	let client = fx.connect_client_and_wait_for_xon();

	let oversized: Vec<u8> = (0..256 * 1024).map(|i| u8::try_from(i % 256).unwrap()).collect();
	on_data_received(&fx.chan_cb, &oversized).expect("OnDataReceived for oversized chunk");
	let got = common::read_exact_with_timeout(&client, oversized.len(), Duration::from_secs(10))
		.expect("read oversized chunk");
	assert_eq!(got, oversized, "oversized chunk was not forwarded intact");

	// Channel still pumps normally after the large write.
	on_data_received(&fx.chan_cb, b"still-alive").expect("OnDataReceived after oversized");
	let tail =
		common::read_exact_with_timeout(&client, b"still-alive".len(), Duration::from_secs(5))
			.expect("read after oversized");
	assert_eq!(&tail, b"still-alive");

	on_close(&fx.chan_cb).expect("OnClose");
}

/// Teardown with a non-reading client: `OnClose` drains for up to the
/// drain timeout, then the in-flight write is cancelled, the writer exits
/// and the instance closes.
#[test]
#[serial]
fn on_close_with_stalled_client_severs_after_drain_timeout() {
	let fx = setup_channel();

	// Client connects and never reads.
	let mut client = fx.connect_client_and_wait_for_xon();

	// Two max-size chunks: the first fills the outbound pipe buffer, the
	// second parks the writer thread in a pending overlapped write.
	let chunk = vec![0xC3u8; 64 * 1024];
	on_data_received(&fx.chan_cb, &chunk).expect("first OnDataReceived");
	on_data_received(&fx.chan_cb, &chunk).expect("second OnDataReceived");
	// Give the writer time to reach the pending write before closing.
	std::thread::sleep(Duration::from_millis(100));

	on_close(&fx.chan_cb).expect("OnClose");

	// After the drain timeout the parked writer is killed and the instance
	// closes; the client observes that as failing writes. A hang in
	// teardown would leave the connection alive and trip this timeout.
	assert!(
		wait_until(Duration::from_secs(10), || client.write(b"x").is_err()),
		"pipe never closed after OnClose with a non-reading client"
	);

	// The writer slot is gone as well.
	let r = on_data_received(&fx.chan_cb, b"\xab");
	assert!(
		matches!(
			r,
			Err(ref e) if e.code() == WIN32_ERROR(ERROR_PIPE_NOT_CONNECTED as u32).into()
		),
		"expected ERROR_PIPE_NOT_CONNECTED after OnClose, got {r:?}"
	);
}

/// Releasing the channel callback without `OnClose` (abnormal host
/// teardown) must still shut the pump down and close the pipe instance.
#[test]
#[serial]
fn dropping_callback_without_onclose_closes_pipe() {
	let fx = setup_channel();
	let client = fx.connect_client_and_wait_for_xon();

	drop(fx.chan_cb);

	let eof = common::read_exact_with_timeout(&client, 1, Duration::from_secs(5))
		.expect_err("expected end-of-pipe after callback release");
	assert_eq!(eof.kind(), std::io::ErrorKind::UnexpectedEof, "expected EOF, got {eof:?}");
}

/// Graceful close delivers everything already accepted: chunks queued via
/// `OnDataReceived` before `OnClose` reach a reading client intact,
/// followed by end-of-pipe.
#[test]
#[serial]
fn on_close_drains_queued_data_to_reading_client() {
	let fx = setup_channel();

	// No reads yet: the first chunk fills the pipe buffer, the rest queue.
	let client = fx.connect_client_and_wait_for_xon();

	let total = 3 * 64 * 1024;
	let payload: Vec<u8> = (0..total).map(|i| u8::try_from(i % 251).unwrap()).collect();
	for part in payload.chunks(64 * 1024) {
		on_data_received(&fx.chan_cb, part).expect("OnDataReceived");
	}

	on_close(&fx.chan_cb).expect("OnClose");

	let got = common::read_exact_with_timeout(&client, total, Duration::from_secs(5))
		.expect("read of drained data");
	assert_eq!(got, payload, "queued data was not drained intact");

	let eof = common::read_exact_with_timeout(&client, 1, Duration::from_secs(5))
		.expect_err("expected end-of-pipe after drain");
	assert_eq!(eof.kind(), std::io::ErrorKind::UnexpectedEof, "expected EOF, got {eof:?}");
}

/// Many small chunks to a non-reading client: the stall gate is a byte
/// budget, so tiny chunks far below it must never trip a disconnect no
/// matter their count.
#[test]
#[serial]
fn many_small_chunks_below_budget_not_disconnected() {
	let fx = setup_channel();

	// Client connects and never reads: ~655 chunks land in the pipe buffer,
	// the rest queue (~134 KiB, far under the byte budget).
	let _client = fx.connect_client_and_wait_for_xon();

	let chunk = [0x5Au8; 100];
	for i in 0..2000 {
		let result = on_data_received(&fx.chan_cb, &chunk);
		assert!(result.is_ok(), "send {i} tripped the stall gate: {result:?}");
	}

	on_close(&fx.chan_cb).expect("OnClose");
}

/// A channel whose `Write` starts failing (transport died before `OnClose`)
/// must tear down like a close: the connected client observes a graceful
/// end-of-pipe, not a forced disconnect.
#[test]
#[serial]
fn channel_write_failure_closes_pipe_gracefully() {
	let fx = setup_channel();
	let mut client = fx.connect_client_and_wait_for_xon();

	fx.chan_state.fail_writes.store(true, std::sync::atomic::Ordering::SeqCst);
	client.write_all(b"boom").expect("pipe write");
	client.flush().expect("pipe flush");

	// Graceful instance close = EOF (read_exact reports UnexpectedEof);
	// a forced DisconnectNamedPipe surfaces as raw OS error 233.
	let err = common::read_exact_with_timeout(&client, 1, Duration::from_secs(5))
		.expect_err("expected end-of-pipe");
	assert_ne!(err.raw_os_error(), Some(233), "client saw a forced disconnect: {err:?}");
	assert_eq!(err.kind(), std::io::ErrorKind::UnexpectedEof, "expected graceful EOF, got {err:?}");
}

/// Regression test for issue #57: `OnClose` must terminate the reader
/// while the client is still connected and any subsequent `OnDataReceived`
/// must fail with `ERROR_PIPE_NOT_CONNECTED`. `OnClose` synchronously takes
/// the writer slot and signals the shutdown event, so this assertion holds
/// without polling.
#[test]
#[serial]
fn on_close_terminates_reader_cooperatively_while_client_connected() {
	let fx = setup_channel();
	let _client = fx.connect_client_and_wait_for_xon();

	// Cooperative shutdown: OnClose while the client is still connected.
	on_close(&fx.chan_cb).expect("OnClose");

	// Subsequent OnDataReceived must fail with ERROR_PIPE_NOT_CONNECTED
	// (writer slot released synchronously by OnClose).
	let r = on_data_received(&fx.chan_cb, b"\xab");
	assert!(
		matches!(
			r,
			Err(ref e) if e.code() == WIN32_ERROR(ERROR_PIPE_NOT_CONNECTED as u32).into()
		),
		"expected ERROR_PIPE_NOT_CONNECTED after OnClose, got {r:?}"
	);
}
