// The line between Dive and its tools: a socket in Dive's own folder, which only the user can open. Rust has these for Windows only in its unfinished part.
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::os::windows::io::FromRawSocket;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;
use windows::Win32::Networking::WinSock::{ADDRESS_FAMILY, AF_UNIX, INVALID_SOCKET, SOCK_STREAM, SOCKADDR, SOCKADDR_UN, SOCKET, WSADATA, WSAStartup, accept, bind, closesocket, connect, listen, socket};

pub struct UnixStream(TcpStream);
pub struct UnixListener(SOCKET);

unsafe impl Send for UnixListener {}

fn made(path: &Path) -> io::Result<(SOCKET, SOCKADDR_UN)> {
    static READY: OnceLock<i32> = OnceLock::new();
    READY.get_or_init(|| unsafe { WSAStartup(0x0202, &mut WSADATA::default()) });
    let name = path.to_string_lossy();
    let mut to = SOCKADDR_UN { sun_family: ADDRESS_FAMILY(AF_UNIX), ..Default::default() };
    if name.len() >= to.sun_path.len() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "the path of Dive's folder is too long"));
    }
    to.sun_path.iter_mut().zip(name.as_bytes()).for_each(|(a, b)| *a = *b as _);
    let s = unsafe { socket(i32::from(AF_UNIX), SOCK_STREAM, 0) }.map_err(|_| io::Error::last_os_error())?;
    Ok((s, to))
}

fn failed(s: SOCKET) -> io::Error {
    let e = io::Error::last_os_error();
    unsafe { closesocket(s) };
    e
}

const SIZE: i32 = size_of::<SOCKADDR_UN>() as i32;

impl UnixListener {
    pub fn bind(path: impl AsRef<Path>) -> io::Result<Self> {
        let (s, to) = made(path.as_ref())?;
        if unsafe { bind(s, (&raw const to).cast::<SOCKADDR>(), SIZE) != 0 || listen(s, 32) != 0 } {
            return Err(failed(s));
        }
        Ok(Self(s))
    }

    pub fn incoming(&self) -> impl Iterator<Item = io::Result<UnixStream>> {
        std::iter::repeat_with(|| match unsafe { accept(self.0, None, None) } {
            Ok(s) if s != INVALID_SOCKET => Ok(unsafe { UnixStream(TcpStream::from_raw_socket(s.0 as u64)) }),
            _ => {
                std::thread::sleep(Duration::from_millis(50));
                Err(io::Error::last_os_error())
            }
        })
    }
}

impl UnixStream {
    pub fn connect(path: impl AsRef<Path>) -> io::Result<Self> {
        let (s, to) = made(path.as_ref())?;
        if unsafe { connect(s, (&raw const to).cast::<SOCKADDR>(), SIZE) } != 0 {
            return Err(failed(s));
        }
        Ok(unsafe { Self(TcpStream::from_raw_socket(s.0 as u64)) })
    }

    pub fn set_nonblocking(&self, on: bool) -> io::Result<()> {
        self.0.set_nonblocking(on)
    }

    pub fn set_read_timeout(&self, most: Option<Duration>) -> io::Result<()> {
        self.0.set_read_timeout(most)
    }
}

impl Read for UnixStream {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.0.read(b)
    }
}

impl Read for &UnixStream {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        (&self.0).read(b)
    }
}

impl Write for UnixStream {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.0.write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Write for &UnixStream {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        (&self.0).write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
