// RD Pipe: Windows Remote Desktop Services Dynamic Virtual Channel implementation using named pipes, written in Rust
// Channel to named pipe bridge
// Copyright (C) 2022-2026 Leonard de Ruijter <alderuijter@gmail.com>
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU Affero General Public License as
// published by the Free Software Foundation, either version 3 of the
// License, or (at your option) any later version.
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU Affero General Public License for more details.
// You should have received a copy of the GNU Affero General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

use parking_lot::Mutex;
use std::any::Any;
use std::io::{self, Write};
use std::os::windows::io::{AsRawHandle, HandleOrInvalid, OwnedHandle};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Weak};
use std::thread;
use tracing::{Level, event, instrument};
use windows_core::{HSTRING, Result, WIN32_ERROR};

use crate::Error;
use crate::bindings::Windows::Win32::{
	ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, ERROR_BROKEN_PIPE, ERROR_MORE_DATA,
	ERROR_NO_DATA, ERROR_OPERATION_ABORTED, ERROR_PIPE_CONNECTED, ERROR_PIPE_NOT_CONNECTED,
	FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, HANDLE, OVERLAPPED, PIPE_ACCESS_DUPLEX,
	PIPE_READMODE_MESSAGE, PIPE_TYPE_MESSAGE, PIPE_WAIT, ReadFile, WriteFile,
};
use crate::overlapped::{OverlappedWait, Shutdown, create_event, run_overlapped};
use crate::security::{SecurityAttributes, logon_sid, pipe_sddl};

/// Path prefix of every pipe name; [`pipe_name`] appends the channel name and an id.
const PIPE_NAME_PREFIX: &str = r"\\.\pipe\RDPipe";
/// Size of the pipe's in and out buffers, and the step in which the read buffer grows, in bytes.
const PIPE_BUFFER_SIZE: u32 = 64 * 1024;
/// Queued channel→pipe backlog (bytes) at which the client is considered
/// stalled. Checked before admission, so a single chunk of any size still
/// passes while the backlog is under budget; the in-flight chunk is not
/// counted.
const WRITE_QUEUE_MAX_BYTES: usize = 4 * 1024 * 1024;
/// Backstop on queued chunk count: bounds the per-chunk allocation overhead
/// the byte counter can't see.
const WRITE_QUEUE_MAX_CHUNKS: usize = 65536;
/// How long a graceful close waits for the writer to drain to a connected
/// client before the in-flight write is cancelled.
const DRAIN_TIMEOUT_MS: u32 = 2000;

/// Returns the named-pipe path for a channel; `id` tells channels with the same name apart.
#[must_use]
pub fn pipe_name(channel: &str, id: usize) -> String {
	format!("{PIPE_NAME_PREFIX}_{channel}_{id}")
}

/// Writer queue handle held in the bridge's slot. The counters track queued
/// (not in-flight) payload; they die with the connection. `sender` must remain
/// the only sender: dropping the slot is what ends the writer's `recv` loop.
#[derive(Debug)]
struct WriterQueue {
	sender: Sender<Vec<u8>>,
	queued_bytes: Arc<AtomicUsize>,
	queued_chunks: Arc<AtomicUsize>,
}

/// Joins the writer thread and logs its panic.
fn join_writer(writer_thread: thread::JoinHandle<()>) {
	if let Err(e) = writer_thread.join() {
		event!(
			name: "pump.writer.panic", Level::ERROR,
			exception.message = ?panic_message(&*e),
			"pipe writer thread panicked: {{exception.message}}"
		);
	}
}

/// The message of a thread's panic payload.
fn panic_message(payload: &(dyn Any + Send)) -> &str {
	payload
		.downcast_ref::<&str>()
		.copied()
		.or_else(|| payload.downcast_ref::<String>().map(String::as_str))
		.unwrap_or("non-string panic payload")
}

/// Result of a single overlapped pipe operation.
#[derive(Debug)]
pub(crate) enum PipeIo {
	Done(u32),
	Shutdown,
	Failed(windows_core::Error),
}

/// Whether a failed pipe op means the client side is gone rather than a
/// genuine IO error.
fn is_disconnect(e: &windows_core::Error) -> bool {
	matches!(
		WIN32_ERROR::from_error(e).map(|code| code.0.cast_signed()),
		Some(
			ERROR_BROKEN_PIPE | ERROR_PIPE_NOT_CONNECTED | ERROR_NO_DATA | ERROR_OPERATION_ABORTED
		)
	)
}

/// Runs one overlapped pipe op via [`run_overlapped`], folding errors into
/// the pipe disconnect taxonomy.
fn run_pipe_op<F>(
	handle: &OwnedHandle,
	shutdown: &Shutdown,
	op_event: &OwnedHandle,
	start: F,
) -> PipeIo
where
	F: FnOnce(HANDLE, &mut OVERLAPPED) -> Result<u32>,
{
	match run_overlapped(handle, shutdown, op_event, start) {
		Ok(OverlappedWait::Completed(n)) => PipeIo::Done(n),
		Ok(OverlappedWait::Shutdown) => PipeIo::Shutdown,
		Err(e) => PipeIo::Failed(e),
	}
}

/// Waits for a pipe client on the instance. `ERROR_PIPE_CONNECTED` means the
/// client beat us to it, and `ERROR_NO_DATA` that it has also left again; what
/// it wrote is still readable. Both never pend the OVERLAPPED, so they map to a
/// synchronous completion.
fn connect_pipe(handle: &OwnedHandle, shutdown: &Shutdown, op_event: &OwnedHandle) -> PipeIo {
	run_pipe_op(handle, shutdown, op_event, |h, ov| {
		// SAFETY: `h` is the open pipe instance; `ov` stays valid until `run_overlapped` has
		// completed or cancelled the connect.
		match unsafe { ConnectNamedPipe(h, Some(ov)) }.ok() {
			Ok(()) => Ok(0),
			Err(e) if e.code() == WIN32_ERROR(ERROR_PIPE_CONNECTED as u32).into() => {
				event!(name: "pipe.connect.early", Level::TRACE, "pipe client connected before ConnectNamedPipe");
				Ok(0)
			}
			Err(e) if e.code() == WIN32_ERROR(ERROR_NO_DATA as u32).into() => {
				event!(name: "pipe.connect.gone", Level::TRACE, "pipe client left before ConnectNamedPipe");
				Ok(0)
			}
			Err(e) => Err(e),
		}
	})
}

/// Reads one whole message into the start of `buf`, which grows to fit it.
fn read_pipe(
	handle: &OwnedHandle,
	shutdown: &Shutdown,
	op_event: &OwnedHandle,
	buf: &mut Vec<u8>,
) -> PipeIo {
	let mut filled = 0;
	loop {
		let free = &mut buf[filled..];
		// SAFETY: `h` is the open pipe instance; `free` and `ov` stay valid until
		// `run_overlapped` has completed or cancelled the read.
		let result = run_pipe_op(handle, shutdown, op_event, |h, ov| unsafe {
			let mut n = 0u32;
			ReadFile(
				h,
				Some(free.as_mut_ptr().cast()),
				u32::try_from(free.len()).unwrap_or(u32::MAX),
				Some(&raw mut n),
				Some(ov),
			)
			.ok()?;
			Ok(n)
		});
		match result {
			PipeIo::Done(n) => {
				return PipeIo::Done(u32::try_from(filled).unwrap_or(u32::MAX).saturating_add(n));
			}
			// The read filled the buffer with part of the message.
			PipeIo::Failed(e) if e.code() == WIN32_ERROR(ERROR_MORE_DATA as u32).into() => {
				filled = buf.len();
				buf.resize(filled + PIPE_BUFFER_SIZE as usize, 0);
			}
			end => return end,
		}
	}
}

fn write_pipe(
	handle: &OwnedHandle,
	shutdown: &Shutdown,
	op_event: &OwnedHandle,
	data: &[u8],
) -> PipeIo {
	// SAFETY: `h` is the open pipe instance; `data` and `ov` stay valid until
	// `run_overlapped` has completed or cancelled the write.
	run_pipe_op(handle, shutdown, op_event, |h, ov| unsafe {
		let mut n = 0u32;
		WriteFile(
			h,
			Some(data.as_ptr().cast()),
			u32::try_from(data.len()).unwrap_or(u32::MAX),
			Some(&raw mut n),
			Some(ov),
		)
		.ok()?;
		Ok(n)
	})
}

/// Best-effort disconnect of the pipe instance; also the way a pending
/// overlapped op on the same handle is kicked awake from another thread.
fn disconnect_pipe(handle: &OwnedHandle, context: &str) {
	// SAFETY: `handle` is an open pipe instance.
	if let Err(e) = unsafe { DisconnectNamedPipe(handle.as_raw_handle()) }.ok() {
		event!(
			name: "pipe.disconnect.failure", Level::TRACE,
			pipe.disconnect_reason = context,
			error.message = %e,
			"disconnecting pipe instance ({{pipe.disconnect_reason}}) failed: {{error.message}}"
		);
	}
}

/// The pipe instance a bridge serves: a named pipe, or the mocked one.
#[derive(Debug)]
enum Pipe {
	Native(OwnedHandle),
	#[cfg(feature = "test-util")]
	Mock(crate::mock::Pipe),
}

impl Pipe {
	fn connect(&self, shutdown: &Shutdown, op_event: &OwnedHandle) -> PipeIo {
		match self {
			Self::Native(handle) => connect_pipe(handle, shutdown, op_event),
			#[cfg(feature = "test-util")]
			Self::Mock(pipe) => pipe.connect(shutdown),
		}
	}

	fn read(&self, shutdown: &Shutdown, op_event: &OwnedHandle, buf: &mut Vec<u8>) -> PipeIo {
		match self {
			Self::Native(handle) => read_pipe(handle, shutdown, op_event, buf),
			#[cfg(feature = "test-util")]
			Self::Mock(pipe) => pipe.read(shutdown, buf),
		}
	}

	fn write(&self, shutdown: &Shutdown, op_event: &OwnedHandle, data: &[u8]) -> PipeIo {
		match self {
			Self::Native(handle) => write_pipe(handle, shutdown, op_event, data),
			#[cfg(feature = "test-util")]
			Self::Mock(pipe) => pipe.write(data),
		}
	}

	fn disconnect(&self, context: &str) {
		match self {
			Self::Native(handle) => disconnect_pipe(handle, context),
			#[cfg(feature = "test-util")]
			Self::Mock(pipe) => pipe.disconnect(),
		}
	}
}

/// Bridges one dynamic virtual channel to one named-pipe instance.
///
/// [`Bridge::new`] creates the pipe instance and starts a pump thread that
/// serves one pipe client. Each message the client writes goes to the channel
/// writer; data passed to [`Bridge::send`] goes to the client. When the client
/// is gone or a channel write fails while the channel is open, the bridge
/// closes the pipe instance and then the channel. A client that leaves without
/// writing a message does not count: the bridge waits for the next one.
///
/// The pipe instance is owned by the pump and writer threads, not by the
/// bridge, so it closes as soon as those threads exit. After
/// [`Bridge::close`] or drop, a connected client receives the queued data,
/// then a graceful end-of-pipe.
#[derive(Debug)]
pub struct Bridge {
	name: String,
	writer_slot: Arc<Mutex<Option<WriterQueue>>>,
	pipe: Weak<Pipe>,
	shutdown: Arc<Shutdown>,
}

impl Bridge {
	/// Creates the pipe instance at `pipe` and starts serving it.
	///
	/// The instance accepts only the logon session of the current process
	/// token. `connect` runs once on the pump thread, before the client is
	/// accepted, and returns the writer for data that goes to the channel. The
	/// bridge flushes that writer after each write.
	/// `new` returns once the pump has its writer.
	///
	/// `close` closes the channel. It receives the channel writer and runs at
	/// most once, on the pump thread, when the client is gone, or accepting it
	/// or a channel write failed, while the channel is open. The pipe instance
	/// is closed by then, and `close` may call [`Bridge::close`].
	///
	/// # Errors
	///
	/// Returns an error if the logon SID cannot be read, the pipe instance
	/// cannot be created (for example because `pipe` is already in use), the
	/// pump thread cannot be spawned or set up, or `connect` fails.
	#[instrument(skip_all, fields(pipe.name = %pipe.as_ref()))]
	pub fn new<W, F, C>(
		pipe: impl AsRef<str>,
		connect: F,
		close: C,
	) -> std::result::Result<Self, Error>
	where
		W: Write + 'static,
		F: FnOnce() -> io::Result<W> + Send + 'static,
		C: FnOnce(W) + Send + 'static,
	{
		let addr = pipe.as_ref().to_owned();
		event!(name: "bridge.create.start", Level::DEBUG, "creating bridge");

		let login_sid = logon_sid().inspect_err(|e| {
			event!(
				name: "bridge.logon_sid.failure", Level::ERROR,
				error.message = %e,
				"reading logon SID failed: {{error.message}}"
			);
		})?;
		let sddl = pipe_sddl(&login_sid);
		let handle = create_pipe_instance(&addr, &sddl)?;
		Self::start(Pipe::Native(handle), addr, connect, close)
	}

	/// Creates a bridge on a mocked pipe instance, with the controller for it.
	///
	/// No named pipe is created and no logon SID is read. `connect` and `close`
	/// run as in [`Bridge::new`].
	///
	/// # Errors
	///
	/// Returns an error if the shutdown event cannot be created, the pump
	/// thread cannot be spawned or set up, or `connect` fails.
	#[cfg(feature = "test-util")]
	pub fn new_mocked<W, F, C>(
		connect: F,
		close: C,
	) -> std::result::Result<(Self, crate::MockCtrl), Error>
	where
		W: Write + 'static,
		F: FnOnce() -> io::Result<W> + Send + 'static,
		C: FnOnce(W) + Send + 'static,
	{
		let (pipe, ctrl) = crate::mock::pipe();
		let bridge = Self::start(Pipe::Mock(pipe), "mock".to_owned(), connect, close)?;
		Ok((bridge, ctrl))
	}

	/// Spawns the pump for `pipe`; the pump and writer threads own the instance.
	fn start<W, F, C>(
		pipe: Pipe,
		addr: String,
		connect: F,
		close: C,
	) -> std::result::Result<Self, Error>
	where
		W: Write + 'static,
		F: FnOnce() -> io::Result<W> + Send + 'static,
		C: FnOnce(W) + Send + 'static,
	{
		let name = addr.clone();
		let pipe = Arc::new(pipe);
		let weak_pipe = Arc::downgrade(&pipe);
		let writer_slot = Arc::new(Mutex::new(None));
		let shutdown = Arc::new(Shutdown::new()?);
		let (ready_tx, ready_rx) = mpsc::channel();

		{
			let writer_slot = Arc::clone(&writer_slot);
			let shutdown = Arc::clone(&shutdown);
			thread::Builder::new()
				.name(format!("rd_pipe pump {addr}"))
				.spawn(move || {
					run_pipe_pump(pipe, writer_slot, connect, close, shutdown, addr, ready_tx);
				})
				.inspect_err(|e| {
					event!(
						name: "bridge.pump_spawn.failure", Level::ERROR,
						error.message = %e,
						"spawning pipe pump thread failed: {{error.message}}"
					);
				})
				.map_err(Error::spawn)?
		};
		ready_rx.recv().map_err(|_closed| {
			Error::spawn(io::Error::other("pump thread exited before it was ready"))
		})??;

		Ok(Self { name, writer_slot, pipe: weak_pipe, shutdown })
	}

	/// Queues `data` for the connected pipe client.
	///
	/// Empty data is accepted and ignored. A chunk of any size is admitted
	/// while the queued backlog is under budget.
	///
	/// # Errors
	///
	/// Returns an error for which [`Error::is_not_connected`] is true when no
	/// client is connected, the writer has stopped, or the queued backlog is
	/// over budget. In the last case the stalled client is disconnected, which
	/// closes the channel.
	pub fn send(&self, data: impl AsRef<[u8]>) -> std::result::Result<(), Error> {
		let data = data.as_ref();
		if data.is_empty() {
			return Ok(());
		}
		let chunk = data.to_vec();
		event!(
			name: "bridge.send.queue", Level::TRACE,
			pipe.name = %self.name,
			pipe.bytes = chunk.len(),
			"queueing {{pipe.bytes}} bytes for pipe {{pipe.name}}"
		);
		let mut writer_lock = self.writer_slot.lock();
		let Some(queue) = writer_lock.as_ref() else {
			event!(
				name: "bridge.send.not_connected", Level::TRACE,
				pipe.name = %self.name,
				"data for pipe {{pipe.name}} received without a connected client"
			);
			return Err(Error::not_connected());
		};
		let backlog_bytes = queue.queued_bytes.load(Ordering::Relaxed);
		let backlog_chunks = queue.queued_chunks.load(Ordering::Relaxed);
		if backlog_bytes >= WRITE_QUEUE_MAX_BYTES || backlog_chunks >= WRITE_QUEUE_MAX_CHUNKS {
			event!(
				name: "bridge.send.stalled", Level::WARN,
				pipe.name = %self.name,
				pipe.backlog.bytes = backlog_bytes,
				pipe.backlog.chunks = backlog_chunks,
				"pipe {{pipe.name}} write backlog over budget ({{pipe.backlog.bytes}} bytes, {{pipe.backlog.chunks}} chunks); disconnecting stalled client"
			);
			writer_lock.take();
			// The disconnect must stay under the lock: the pump's teardown
			// take orders closing the instance after it.
			if let Some(pipe) = self.pipe.upgrade() {
				pipe.disconnect("stalled client");
			}
			return Err(Error::not_connected());
		}
		// Increments must precede the send: the writer decrements after recv.
		queue.queued_bytes.fetch_add(chunk.len(), Ordering::Relaxed);
		queue.queued_chunks.fetch_add(1, Ordering::Relaxed);
		if let Ok(()) = queue.sender.send(chunk) {
			Ok(())
		} else {
			event!(
				name: "bridge.send.writer_gone", Level::DEBUG,
				pipe.name = %self.name,
				"pipe writer for {{pipe.name}} gone while queueing data"
			);
			writer_lock.take();
			Err(Error::not_connected())
		}
	}

	/// Stops the bridge because its channel closed.
	///
	/// A connected client receives the data queued so far, for up to two
	/// seconds, then a graceful end-of-pipe.
	#[instrument]
	pub fn close(&self) {
		// Signal first: the pump's registration recheck observes the signal
		// under the same lock this take contends on.
		self.shutdown.signal();
		self.writer_slot.lock().take();
	}
}

impl Drop for Bridge {
	fn drop(&mut self) {
		self.shutdown.signal();
	}
}

/// Creates the single named-pipe instance for a channel; the handle stays
/// open until the client is gone or the channel closes.
#[expect(
	clippy::map_err_ignore,
	reason = "an invalid-handle error carries no detail; GetLastError holds the cause"
)]
fn create_pipe_instance(addr: &str, sddl: &str) -> Result<OwnedHandle> {
	event!(name: "pipe.create.start", Level::TRACE, "creating pipe instance");
	// SAFETY: the name and `attributes` stay valid for the duration of the call.
	// `CreateNamedPipeW` only reads `attributes` through the mutable pointer.
	let handle = unsafe {
		let attributes = SecurityAttributes::from_sddl(sddl).inspect_err(|e| {
			event!(
				name: "pipe.security.failure", Level::ERROR,
				error.message = %e,
				"creating security attributes failed: {{error.message}}"
			);
		})?;
		CreateNamedPipeW(
			&HSTRING::from(addr),
			(FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE | PIPE_ACCESS_DUPLEX) as u32,
			(PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT) as u32,
			1,
			PIPE_BUFFER_SIZE,
			PIPE_BUFFER_SIZE,
			0,
			Some((&raw const *attributes).cast_mut()),
		)
	};
	// SAFETY: `handle` was just returned by `CreateNamedPipeW` and has no other owner.
	OwnedHandle::try_from(unsafe { HandleOrInvalid::from_raw_handle(handle) }).map_err(|_| {
		let e = windows_core::Error::from_thread();
		event!(
			name: "pipe.create.failure", Level::ERROR,
			error.message = %e,
			"creating pipe instance failed: {{error.message}}"
		);
		e
	})
}

/// Serves one pipe client for one channel, skipping clients that leave without
/// writing a message. Runs on a dedicated thread; owns the pipe instance
/// (shared with the writer thread). When the client is gone, or an accept or a
/// channel write failed, while the channel is open, the pump closes the
/// instance and passes the channel writer to `close`. On channel close
/// (shutdown) the pump returns without disconnecting: the last handle
/// references drop, the instance closes, and a still-connected client observes
/// a graceful end-of-pipe rather than a forced disconnect.
#[instrument(skip_all, fields(pipe.name = %addr))]
#[expect(
	clippy::needless_pass_by_value,
	reason = "thread entry point; owns its arguments until the thread exits"
)]
fn run_pipe_pump<W, F, C>(
	pipe: Arc<Pipe>,
	writer_slot: Arc<Mutex<Option<WriterQueue>>>,
	connect: F,
	close: C,
	shutdown: Arc<Shutdown>,
	addr: String,
	ready: Sender<std::result::Result<(), Error>>,
) where
	W: Write,
	F: FnOnce() -> io::Result<W>,
	C: FnOnce(W),
{
	let op_event = match create_event() {
		Ok(e) => e,
		Err(e) => {
			event!(name: "pump.event.failure", Level::ERROR, error.message = %e, "creating pump op event failed: {{error.message}}");
			let _ = ready.send(Err(e.into()));
			return;
		}
	};
	let mut channel = match connect() {
		Ok(c) => c,
		Err(e) => {
			event!(
				name: "pump.channel_writer.failure", Level::ERROR,
				error.message = %e,
				"opening channel writer failed: {{error.message}}"
			);
			let _ = ready.send(Err(windows_core::Error::from(e).into()));
			return;
		}
	};
	let _ = ready.send(Ok(()));
	drop(ready);
	while accept_client(&pipe, &shutdown, &op_event) {
		if !serve_client(&pipe, &writer_slot, &mut channel, &shutdown, &op_event, &addr) {
			break;
		}
	}
	// Closes the pipe instance.
	drop(pipe);
	if !shutdown.is_signalled() {
		event!(name: "pump.channel.close", Level::DEBUG, "pipe instance closed, closing channel");
		close(channel);
	}
	event!(name: "pump.run.exit", Level::TRACE, "pipe pump exiting");
}

/// Waits for a pipe client. Returns false on shutdown or when the accept fails.
fn accept_client(pipe: &Pipe, shutdown: &Shutdown, op_event: &OwnedHandle) -> bool {
	event!(name: "pump.accept.start", Level::TRACE, "waiting for pipe client");
	match pipe.connect(shutdown, op_event) {
		PipeIo::Done(_) => {
			event!(name: "pump.accept.success", Level::TRACE, "pipe client connected");
			true
		}
		PipeIo::Shutdown => {
			event!(name: "pump.accept.shutdown", Level::TRACE, "shutdown while waiting for pipe client");
			false
		}
		PipeIo::Failed(e) => {
			event!(
				name: "pump.accept.failure", Level::ERROR,
				error.message = %e,
				"accepting pipe client failed: {{error.message}}"
			);
			false
		}
	}
}

/// Bridges the connected pipe client to `channel` until the client is gone, a
/// channel write fails or the channel closes. The writer thread has exited on
/// return. Returns whether the client left without writing a message, which
/// leaves the instance ready for the next client.
fn serve_client<W: Write>(
	pipe: &Arc<Pipe>,
	writer_slot: &Mutex<Option<WriterQueue>>,
	channel: &mut W,
	shutdown: &Shutdown,
	op_event: &OwnedHandle,
	addr: &str,
) -> bool {
	let (writer_kill, writer_done) = match (Shutdown::new(), Shutdown::new()) {
		(Ok(k), Ok(d)) => (Arc::new(k), Arc::new(d)),
		(Err(e), _) | (_, Err(e)) => {
			event!(
				name: "pump.writer_events.failure", Level::ERROR,
				error.message = %e,
				"creating writer control events failed: {{error.message}}"
			);
			return false;
		}
	};
	let (sender, receiver) = mpsc::channel();
	let queued_bytes = Arc::new(AtomicUsize::new(0));
	let queued_chunks = Arc::new(AtomicUsize::new(0));
	let mut slot = writer_slot.lock();
	if shutdown.is_signalled() {
		event!(name: "pump.writer_register.shutdown", Level::TRACE, "shutdown before writer registration");
		return false;
	}
	*slot = Some(WriterQueue {
		sender,
		queued_bytes: Arc::clone(&queued_bytes),
		queued_chunks: Arc::clone(&queued_chunks),
	});
	drop(slot);
	let writer_thread = {
		let writer_pipe = Arc::clone(pipe);
		let kill = Arc::clone(&writer_kill);
		let done = Arc::clone(&writer_done);
		let span = tracing::Span::current();
		match thread::Builder::new().name(format!("rd_pipe writer {addr}")).spawn(move || {
			span.in_scope(|| {
				run_pipe_writer(writer_pipe, receiver, queued_bytes, queued_chunks, kill, done);
			});
		}) {
			Ok(t) => t,
			Err(e) => {
				event!(
					name: "pump.writer_spawn.failure", Level::ERROR,
					error.message = %e,
					"spawning pipe writer thread failed: {{error.message}}"
				);
				writer_slot.lock().take();
				return false;
			}
		}
	};

	let end = pump_reads(pipe, channel, shutdown, op_event);

	let graceful = end == ReadEnd::ChannelGone || shutdown.is_signalled();
	// The slot holds the only sender; taking it here, before any wait on
	// the writer, is what lets the writer's recv loop end.
	writer_slot.lock().take();
	if graceful {
		event!(name: "pump.drain.start", Level::TRACE, "pipe read loop ended, draining writer");
		if !writer_done.wait(DRAIN_TIMEOUT_MS) {
			event!(name: "pump.drain.timeout", Level::TRACE, "drain timed out, cancelling in-flight write");
			writer_kill.signal();
		}
	} else {
		event!(name: "pump.disconnect.start", Level::TRACE, "pipe read loop ended, disconnecting pipe instance");
		pipe.disconnect("teardown");
	}
	join_writer(writer_thread);
	end == ReadEnd::ClientLeftSilently && !graceful
}

/// Why the pump stopped reading from the pipe client.
#[derive(Debug, PartialEq, Eq)]
enum ReadEnd {
	/// The client closed the pipe without writing a message.
	ClientLeftSilently,
	/// The client is gone after writing a message, was disconnected, or a read failed.
	ClientGone,
	/// The channel closed or a write to it failed.
	ChannelGone,
}

/// Forwards what the pipe client writes to `channel` until the client is gone,
/// a channel write fails or the channel closes.
fn pump_reads<W: Write>(
	pipe: &Pipe,
	channel: &mut W,
	shutdown: &Shutdown,
	op_event: &OwnedHandle,
) -> ReadEnd {
	let mut buf = vec![0u8; PIPE_BUFFER_SIZE as usize];
	let mut silent = true;
	event!(name: "pump.read.start", Level::TRACE, "starting pipe read loop");
	while !shutdown.is_signalled() {
		match pipe.read(shutdown, op_event, &mut buf) {
			PipeIo::Done(0) => {
				event!(name: "pump.read.empty", Level::TRACE, "zero-byte read from pipe");
			}
			PipeIo::Done(n) => {
				event!(name: "pump.read.success", Level::TRACE, pipe.bytes = n, "read {{pipe.bytes}} bytes from pipe");
				silent = false;
				if let Err(e) = channel.write_all(&buf[..n as usize]).and_then(|()| channel.flush())
				{
					event!(
						name: "channel.write.failure", Level::ERROR,
						error.message = %e,
						"writing to channel failed: {{error.message}}"
					);
					return ReadEnd::ChannelGone;
				}
				event!(
					name: "channel.write.success", Level::TRACE,
					channel.bytes = n,
					"wrote {{channel.bytes}} bytes to channel"
				);
			}
			PipeIo::Shutdown => {
				event!(name: "pump.read.shutdown", Level::TRACE, "shutdown inside pipe read loop");
			}
			PipeIo::Failed(e) => {
				if is_disconnect(&e) {
					event!(
						name: "pump.read.client_closed", Level::INFO,
						error.message = %e,
						"pipe closed by client: {{error.message}}"
					);
				} else {
					event!(
						name: "pump.read.failure", Level::ERROR,
						error.message = %e,
						"reading from pipe client failed: {{error.message}}"
					);
				}
				let closed = e.code() == WIN32_ERROR(ERROR_BROKEN_PIPE as u32).into();
				return if silent && closed {
					ReadEnd::ClientLeftSilently
				} else {
					ReadEnd::ClientGone
				};
			}
		}
	}
	ReadEnd::ChannelGone
}

/// Signals a `Shutdown` when dropped; covers panic and early-return exits.
struct SignalOnDrop(Arc<Shutdown>);

impl Drop for SignalOnDrop {
	fn drop(&mut self) {
		self.0.signal();
	}
}

/// Drains queued channel data into the pipe until the sender is dropped or
/// a write fails; `kill` cancels an in-flight write, `done` is signalled on
/// every exit.
#[expect(
	clippy::needless_pass_by_value,
	reason = "thread entry point; owns its arguments until the thread exits"
)]
fn run_pipe_writer(
	pipe: Arc<Pipe>,
	receiver: Receiver<Vec<u8>>,
	queued_bytes: Arc<AtomicUsize>,
	queued_chunks: Arc<AtomicUsize>,
	kill: Arc<Shutdown>,
	done: Arc<Shutdown>,
) {
	let _done = SignalOnDrop(done);
	let op_event = match create_event() {
		Ok(e) => e,
		Err(e) => {
			event!(
				name: "writer.event.failure", Level::ERROR,
				error.message = %e,
				"creating writer op event failed: {{error.message}}"
			);
			pipe.disconnect("writer event failure");
			return;
		}
	};
	while let Ok(chunk) = receiver.recv() {
		queued_bytes.fetch_sub(chunk.len(), Ordering::Relaxed);
		queued_chunks.fetch_sub(1, Ordering::Relaxed);
		match pipe.write(&kill, &op_event, &chunk) {
			PipeIo::Done(n) => {
				event!(name: "writer.write.success", Level::TRACE, pipe.bytes = n, "wrote {{pipe.bytes}} bytes to pipe");
				if (n as usize) != chunk.len() {
					event!(
						name: "writer.write.partial", Level::ERROR,
						pipe.bytes = n,
						pipe.chunk_bytes = chunk.len(),
						"partial pipe write: {{pipe.bytes}} of {{pipe.chunk_bytes}} bytes"
					);
					pipe.disconnect("partial write");
					break;
				}
			}
			PipeIo::Shutdown => {
				event!(name: "writer.write.killed", Level::TRACE, "writer kill signalled inside writer loop");
				break;
			}
			PipeIo::Failed(e) => {
				if is_disconnect(&e) {
					event!(
						name: "writer.write.client_gone", Level::INFO,
						error.message = %e,
						"pipe write target gone: {{error.message}}"
					);
				} else {
					event!(
						name: "writer.write.failure", Level::ERROR,
						error.message = %e,
						"writing to pipe failed: {{error.message}}"
					);
					pipe.disconnect("write failure");
				}
				break;
			}
		}
	}
	event!(name: "writer.run.exit", Level::TRACE, "pipe writer exiting");
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn run_overlapped_consumes_sync_completion_without_waiting() {
		use crate::overlapped::test_util::{make_server, open_client};
		use std::io::Read;

		let addr = r"\\.\pipe\rd_pipe_sync_completion_test";
		let server = make_server(addr);
		let mut client = open_client(addr);
		let shutdown = Shutdown::new().expect("shutdown");
		let op_event = create_event().expect("op event");
		assert!(matches!(connect_pipe(&server, &shutdown, &op_event), PipeIo::Done(_)));

		// A signalled shutdown makes the wait path return `Shutdown`, so a
		// `Done` result below proves the synchronous completion was consumed
		// directly from the issuing call.
		shutdown.signal();

		client.write_all(b"ping").expect("client write");
		let mut buf = vec![0u8; 8];
		match read_pipe(&server, &shutdown, &op_event, &mut buf) {
			PipeIo::Done(n) => assert_eq!(&buf[..n as usize], b"ping"),
			other => panic!("expected sync Done, got {other:?}"),
		}

		let chunk = b"pong";
		match write_pipe(&server, &shutdown, &op_event, chunk) {
			PipeIo::Done(n) => assert_eq!(n as usize, chunk.len()),
			other => panic!("expected sync Done, got {other:?}"),
		}
		let mut got = [0u8; 4];
		client.read_exact(&mut got).expect("client read");
		assert_eq!(&got, b"pong");
	}

	#[test]
	fn send_events_name_the_pipe() {
		let pipe = crate::pipe_name("send_events", std::process::id() as usize);
		let bridge = Bridge::new(&pipe, || Ok(std::io::sink()), drop).expect("bridge");
		let logs = crate::test_log::capture_logs(|| {
			bridge.send(b"x").expect_err("no client is connected");
		});
		assert_eq!(logs.lines().count(), 2, "unexpected events:\n{logs}");
		assert!(
			logs.lines().all(|line| line.contains(&pipe)),
			"event without the pipe name:\n{logs}"
		);
	}

	#[test]
	fn writer_panic_logs_on_one_line() {
		let writer = thread::spawn(|| panic!("first line\nsecond line"));
		let logs = crate::test_log::capture_logs(|| join_writer(writer));
		assert_eq!(logs.lines().count(), 1, "panic record split across lines:\n{logs}");
	}

	#[test]
	fn operation_aborted_is_a_disconnect() {
		// A pending read/write aborted by a cross-thread `DisconnectNamedPipe`
		// (e.g. the stalled-client path) completes with ERROR_OPERATION_ABORTED.
		assert!(is_disconnect(&WIN32_ERROR(ERROR_OPERATION_ABORTED as u32).into()));
	}
}
