// Some Studio builds allow http://localhost but reject explicit ports.
// Forward only to the verified local daemon, never to a user-provided host.
use crate::cli::client::{probe_port, Client};
use anyhow::{ensure, Result};
use std::{
	net::TcpListener,
	process::{Command, Stdio},
	time::Duration,
};

#[cfg(target_os = "macos")]
fn bind() -> Result<TcpListener> {
	use anyhow::Context;
	use socket2::{Domain, Socket, Type};
	// macOS permits an unprivileged low port bind on a wildcard address.
	// Pin it to lo0 BEFORE binding, with a second peer check in accept().
	let socket = Socket::new(Domain::IPV4, Type::STREAM, None)?;
	// SAFETY: this is a static NUL-terminated interface name.
	let index = unsafe { libc::if_nametoindex(c"lo0".as_ptr()) };
	let interface = std::num::NonZeroU32::new(index).context("No loopback interface")?;
	socket.bind_device_by_index_v4(Some(interface))?;
	socket.set_reuse_address(true)?;
	socket.bind(&std::net::SocketAddr::from(([0, 0, 0, 0], 80)).into())?;
	socket.listen(64)?;
	Ok(socket.into())
}

#[cfg(not(target_os = "macos"))]
fn bind() -> Result<TcpListener> {
	Ok(TcpListener::bind(("127.0.0.1", 80))?)
}

pub(super) fn ensure_running(client: &Client) -> Result<()> {
	let matches = || probe_port(80).is_ok_and(|h| h.boot_id == client.hello.boot_id);
	if matches() {
		return Ok(());
	}
	let mut cmd = Command::new(std::env::current_exe()?);
	#[cfg(unix)]
	{
		use std::os::unix::process::CommandExt;
		cmd.process_group(0);
	}
	#[cfg(windows)]
	{
		use std::os::windows::process::CommandExt;
		cmd.creation_flags(0x08000000);
	}
	let mut child = cmd
		.arg("headless")
		.arg("--project")
		.arg(&client.target.project_path)
		.arg("--port")
		.arg(client.port().to_string())
		.arg("relay")
		.arg(&client.hello.boot_id)
		.stdin(Stdio::null())
		.stdout(Stdio::null())
		.stderr(Stdio::null())
		.spawn()?;
	for _ in 0..40 {
		std::thread::sleep(Duration::from_millis(100));
		if matches() {
			return Ok(());
		}
		if child.try_wait()?.is_some() {
			break;
		}
	}
	anyhow::bail!("Cannot verify localhost:80 for this project. Check for another relay or a busy port. No existing listener was stopped")
}

pub(super) fn serve(client: &Client, boot: &str) -> Result<()> {
	ensure!(
		client.hello.boot_id == boot && client.port() != 80 && !client.hello.place_ids.is_empty(),
		"Invalid relay target"
	);
	run(bind()?, client.port(), boot, Duration::from_secs(300))
}

fn run(listener: TcpListener, port: u16, boot: &str, idle: Duration) -> Result<()> {
	listener.set_nonblocking(true)?;
	let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
	runtime.block_on(async {
		let listener = tokio::net::TcpListener::from_std(listener)?;
		let mut connections = tokio::task::JoinSet::new();
		loop {
			tokio::select! {
				accepted = listener.accept(), if connections.len() < 64 => {
					let (incoming, peer) = accepted?;
					if peer.ip().is_loopback() {
						connections.spawn(forward(incoming, port, boot.to_owned()));
					}
				},
				_ = connections.join_next(), if !connections.is_empty() => {},
				_ = tokio::time::sleep(idle), if connections.is_empty() => return Ok(()),
			}
		}
	})
}

async fn forward(mut incoming: tokio::net::TcpStream, port: u16, boot: String) {
	// Refuse to route a reconnect to a replacement daemon on the same port.
	let same = tokio::task::spawn_blocking(move || probe_port(port).is_ok_and(|h| h.boot_id == boot)).await;
	if matches!(same, Ok(true)) {
		if let Ok(mut outgoing) = tokio::net::TcpStream::connect(("127.0.0.1", port)).await {
			let _ = tokio::io::copy_bidirectional(&mut incoming, &mut outgoing).await;
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::{
		io::{Read, Write},
		net::TcpStream,
		thread,
	};

	#[test]
	fn relay_checks_each_boot_before_forwarding_and_expires() {
		let daemon = TcpListener::bind(("127.0.0.1", 0)).unwrap();
		let port = daemon.local_addr().unwrap().port();
		let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
		let addr = listener.local_addr().unwrap();
		let server = thread::spawn(move || {
			for boot in ["expected", "replacement"] {
				let (mut probe, _) = daemon.accept().unwrap();
				let mut buf = [0; 2048];
				let n = probe.read(&mut buf).unwrap();
				assert!(buf[..n].starts_with(b"GET /hello "));
				let body = json_body(boot);
				write!(
					probe,
					"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
					body.len()
				)
				.unwrap();
				drop(probe);
				if boot == "expected" {
					let (mut stream, _) = daemon.accept().unwrap();
					let mut data = [0; 4];
					stream.read_exact(&mut data).unwrap();
					assert_eq!(&data, b"ping");
					stream.write_all(b"pong").unwrap();
				}
			}
		});
		let relay = thread::spawn(move || run(listener, port, "expected", Duration::from_millis(500)).unwrap());
		for first in [true, false] {
			let mut socket = TcpStream::connect(addr).unwrap();
			socket.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
			socket.write_all(b"ping").unwrap();
			let mut reply = [0; 4];
			let read = socket.read_exact(&mut reply);
			if first {
				read.unwrap();
				assert_eq!(&reply, b"pong");
			} else {
				assert!(matches!(
					read.unwrap_err().kind(),
					std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::UnexpectedEof
				));
			}
		}
		server.join().unwrap();
		relay.join().unwrap();
		assert!(TcpStream::connect(addr).is_err());
	}
	fn json_body(boot: &str) -> String {
		serde_json::json!({"bootId":boot}).to_string()
	}
}
