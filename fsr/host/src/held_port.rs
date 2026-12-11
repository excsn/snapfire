//! A listening socket handed down by whatever started the host, so the port stays open while the host restarts.

/// Names the descriptor of a socket the starter already listens on, which a host started under `fsr dev` inherits.
pub const LISTEN_FD: &str = "FSR_LISTEN_FD";

/// Names the Unix socket `fsr dev` takes a copy of the host's listening socket on, so it can keep the port open while the host restarts.
pub const HANDOFF: &str = "FSR_DEV_HANDOFF";

/// The listener for `listen`: the socket named by [`LISTEN_FD`] when it listens on that address, else a new one bound to it.
/// Under `fsr dev` a new one is also handed to it through [`HANDOFF`]. With neither set, as in production, this is `bind`.
pub fn listener(listen: &str) -> std::io::Result<std::net::TcpListener> {
  #[cfg(unix)]
  if let Some(listener) = inherited(listen) {
    return Ok(listener);
  }
  let listener = std::net::TcpListener::bind(listen)?;
  #[cfg(unix)]
  hand_off(&listener);
  Ok(listener)
}

/// [`listener`] ready for tokio.
pub fn tokio_listener(listen: &str) -> std::io::Result<tokio::net::TcpListener> {
  let listener = listener(listen)?;
  listener.set_nonblocking(true)?;
  tokio::net::TcpListener::from_std(listener)
}

#[cfg(unix)]
fn inherited(listen: &str) -> Option<std::net::TcpListener> {
  use std::net::ToSocketAddrs;
  use std::os::fd::{FromRawFd, IntoRawFd, RawFd};
  static TAKEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
  let fd: RawFd = std::env::var(LISTEN_FD).ok()?.parse().ok()?;
  let wanted: Vec<std::net::SocketAddr> = listen.to_socket_addrs().ok()?.collect();
  // SAFETY: `stat` is plain data that `fstat` fills or leaves alone.
  let mut stat: libc::stat = unsafe { std::mem::zeroed() };
  // SAFETY: `fstat` reads a descriptor number and writes only `stat`.
  if unsafe { libc::fstat(fd, &mut stat) } != 0 || stat.st_mode & libc::S_IFMT != libc::S_IFSOCK {
    return None;
  }
  if TAKEN.swap(true, std::sync::atomic::Ordering::SeqCst) {
    return None;
  }
  // SAFETY: `fd` is an open socket; it is handed back with `into_raw_fd` when it is not the one wanted, so it is closed only once it is owned.
  let listener = unsafe { std::net::TcpListener::from_raw_fd(fd) };
  match listener.local_addr() {
    Ok(addr) if wanted.contains(&addr) => {
      // SAFETY: setting close-on-exec on a descriptor this process owns, so a program the host starts does not hold the port.
      unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
      Some(listener)
    }
    _ => {
      let _ = listener.into_raw_fd();
      TAKEN.store(false, std::sync::atomic::Ordering::SeqCst);
      None
    }
  }
}

/// Sends a copy of `listener` to the `fsr dev` named by [`HANDOFF`], when there is one. Nothing changes for the host if it is not taken.
#[cfg(unix)]
fn hand_off(listener: &std::net::TcpListener) {
  use std::os::fd::AsRawFd;
  let Some(path) = std::env::var_os(HANDOFF) else { return };
  let Ok(stream) = std::os::unix::net::UnixStream::connect(path) else { return };
  let fd: libc::c_int = listener.as_raw_fd();
  let mut byte = [0u8; 1];
  let mut iov = libc::iovec { iov_base: byte.as_mut_ptr().cast(), iov_len: 1 };
  // SAFETY: CMSG_SPACE computes a size from a constant.
  let space = unsafe { libc::CMSG_SPACE(std::mem::size_of::<libc::c_int>() as u32) } as usize;
  let mut control = vec![0u8; space];
  // SAFETY: `msghdr` is plain data; every pointer set below outlives the `sendmsg` call and the control buffer is `space` bytes, room for one descriptor.
  unsafe {
    let mut message: libc::msghdr = std::mem::zeroed();
    message.msg_iov = &mut iov;
    message.msg_iovlen = 1;
    message.msg_control = control.as_mut_ptr().cast();
    message.msg_controllen = space as _;
    let header = libc::CMSG_FIRSTHDR(&message);
    (*header).cmsg_level = libc::SOL_SOCKET;
    (*header).cmsg_type = libc::SCM_RIGHTS;
    (*header).cmsg_len = libc::CMSG_LEN(std::mem::size_of::<libc::c_int>() as u32) as _;
    std::ptr::write_unaligned(libc::CMSG_DATA(header).cast::<libc::c_int>(), fd);
    libc::sendmsg(stream.as_raw_fd(), &message, 0);
  }
}
