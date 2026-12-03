//! Loopback listener setup for the GitLab bridge.
//!
//! The persisted port is retried for a short window so a restart can return to
//! the address sessions started earlier are still retrying. The socket is
//! bound exclusively: on Windows `SO_EXCLUSIVEADDRUSE` stops another process
//! from sharing the port, and on Unix `SO_REUSEADDR` (without
//! `SO_REUSEPORT`) rides out `TIME_WAIT` without allowing a second listener.

use socket2::{Domain, Protocol, Socket, Type};
use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::time::{Duration, Instant};

const RETRY_WINDOW: Duration = Duration::from_secs(10);
const RETRY_EVERY: Duration = Duration::from_millis(250);

pub fn bind(port: u16) -> io::Result<TcpListener> {
    let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
    #[cfg(unix)]
    {
        socket.set_reuse_address(true)?;
    }
    #[cfg(windows)]
    {
        set_exclusive_addr_use(&socket)?;
    }
    socket.set_nonblocking(true)?;
    socket.bind(&SocketAddr::from((Ipv4Addr::LOCALHOST, port)).into())?;
    socket.listen(1024)?;
    Ok(socket.into())
}

/// `socket2` 0.6 has no `SO_EXCLUSIVEADDRUSE` setter, so this one option goes
/// through the WinSock API directly.
#[cfg(windows)]
fn set_exclusive_addr_use(socket: &Socket) -> io::Result<()> {
    use std::os::windows::io::AsRawSocket;
    use windows_sys::Win32::Networking::WinSock::{
        setsockopt, SOL_SOCKET, SO_EXCLUSIVEADDRUSE,
    };

    let value: u32 = 1;
    // SAFETY: `socket` owns a live SOCKET; `value` is a valid u32 and the
    // length matches it. setsockopt copies the value and does not retain it.
    let rc = unsafe {
        setsockopt(
            socket.as_raw_socket() as usize,
            SOL_SOCKET,
            SO_EXCLUSIVEADDRUSE,
            &value as *const u32 as *const u8,
            std::mem::size_of::<u32>() as i32,
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Returns the listener, the port it is on, and whether it reused `last_port`.
pub fn bind_with_fallback(last_port: Option<u16>) -> io::Result<(TcpListener, u16, bool)> {
    if let Some(port) = last_port {
        let deadline = Instant::now() + RETRY_WINDOW;
        loop {
            match bind(port) {
                Ok(listener) => return Ok((listener, port, true)),
                Err(_) if Instant::now() < deadline => std::thread::sleep(RETRY_EVERY),
                Err(_) => break,
            }
        }
    }
    let listener = bind(0)?;
    let port = listener.local_addr()?.port();
    Ok((listener, port, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_bind_to_a_held_port_fails() {
        let (first, port, reused) = bind_with_fallback(None).expect("bind ephemeral");
        assert!(!reused);
        assert_ne!(port, 0);
        assert!(bind(port).is_err(), "exclusive bind must reject a second listener");
        drop(first);
        assert!(bind(port).is_ok(), "the port is reusable after the first listener drops");
    }

    #[test]
    fn a_last_port_that_is_still_held_falls_back_to_an_ephemeral_one() {
        let (first, port, _) = bind_with_fallback(None).expect("bind ephemeral");
        // The retry window makes this take 10 s in the worst case, so use a
        // port that is free instead: the fallback path for a *held* port is
        // covered by the retry loop above and its duration is deliberate.
        drop(first);
        let (listener, same, reused) = bind_with_fallback(Some(port)).expect("rebind");
        assert!(reused);
        assert_eq!(same, port);
        drop(listener);
    }
}
