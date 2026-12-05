//! What Pounce and an OpenFX helper say to each other over the socket that is the helper's standard input: a length (u32, little endian) and that
//! many bytes of JSON. Shared memory goes along as file descriptors (SCM_RIGHTS) with the first bytes of a message, so that only the helper gets it.
use pn_base::{Context, Result, bail, ensure};
use serde_json::Value;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::os::unix::net::UnixStream;

const LONGEST: usize = 64 << 20;
const MOST_FDS: usize = 4;

pub fn send(s: &mut UnixStream, v: &Value, fds: &[BorrowedFd]) -> Result<()> {
    let body = serde_json::to_vec(v)?;
    ensure!(body.len() <= LONGEST && fds.len() <= MOST_FDS, "a message of {} bytes", body.len());
    let head = (body.len() as u32).to_le_bytes();
    if fds.is_empty() {
        s.write_all(&head)?;
    } else {
        let raw: Vec<i32> = fds.iter().map(|f| f.as_raw_fd()).collect();
        let n = std::mem::size_of_val(&raw[..]);
        // SAFETY: CMSG_SPACE is arithmetic.
        let space = unsafe { libc::CMSG_SPACE(n as u32) } as usize;
        let mut ctl = vec![0u8; space];
        let mut iov = libc::iovec { iov_base: head.as_ptr() as *mut _, iov_len: head.len() };
        // SAFETY: msghdr is plain data.
        let mut m: libc::msghdr = unsafe { std::mem::zeroed() };
        m.msg_iov = &mut iov;
        m.msg_iovlen = 1;
        m.msg_control = ctl.as_mut_ptr() as *mut _;
        m.msg_controllen = space as _;
        // SAFETY: the control buffer has room for one header with `n` bytes of descriptors (CMSG_SPACE); the iovec points at `head`, which lives.
        let sent = unsafe {
            let c = libc::CMSG_FIRSTHDR(&m);
            (*c).cmsg_level = libc::SOL_SOCKET;
            (*c).cmsg_type = libc::SCM_RIGHTS;
            (*c).cmsg_len = libc::CMSG_LEN(n as u32) as _;
            std::ptr::copy_nonoverlapping(raw.as_ptr() as *const u8, libc::CMSG_DATA(c), n);
            libc::sendmsg(s.as_raw_fd(), &m, 0)
        };
        ensure!(sent == head.len() as isize, "{}", std::io::Error::last_os_error());
    }
    s.write_all(&body)?;
    Ok(())
}
/// A message and the descriptors that came with it.
pub fn receive(s: &mut UnixStream) -> Result<(Value, Vec<OwnedFd>)> {
    let mut head = [0u8; 4];
    let mut ctl = vec![0u8; 256];
    let mut iov = libc::iovec { iov_base: head.as_mut_ptr() as *mut _, iov_len: head.len() };
    // SAFETY: msghdr is plain data.
    let mut m: libc::msghdr = unsafe { std::mem::zeroed() };
    m.msg_iov = &mut iov;
    m.msg_iovlen = 1;
    m.msg_control = ctl.as_mut_ptr() as *mut _;
    m.msg_controllen = ctl.len() as _;
    // SAFETY: buffers that live through the call.
    let got = unsafe { libc::recvmsg(s.as_raw_fd(), &mut m, 0) };
    if got < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if got == 0 {
        return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into());
    }
    let mut fds = vec![];
    // SAFETY: walking the control messages that the kernel wrote into `ctl`; descriptors of SCM_RIGHTS are new ones of this process.
    unsafe {
        let mut c = libc::CMSG_FIRSTHDR(&m);
        while !c.is_null() {
            if (*c).cmsg_level == libc::SOL_SOCKET && (*c).cmsg_type == libc::SCM_RIGHTS {
                let n = ((*c).cmsg_len as usize - libc::CMSG_LEN(0) as usize) / 4;
                let p = libc::CMSG_DATA(c) as *const i32;
                for i in 0..n {
                    fds.push(OwnedFd::from_raw_fd(p.add(i).read_unaligned()))
                }
            }
            c = libc::CMSG_NXTHDR(&m, c);
        }
    }
    ensure!(m.msg_flags & libc::MSG_CTRUNC == 0, "descriptors were cut off");
    if (got as usize) < head.len() {
        s.read_exact(&mut head[got as usize..])?;
    }
    let n = u32::from_le_bytes(head) as usize;
    ensure!(n <= LONGEST, "a message of {n} bytes");
    let mut body = vec![0u8; n];
    s.read_exact(&mut body)?;
    Ok((serde_json::from_slice(&body).context("a message that is no JSON")?, fds))
}
/// What went wrong, from an answer.
pub fn answer(v: Value) -> Result<Value> {
    match v.get("error").and_then(Value::as_str) {
        Some(e) => bail!("{e}"),
        None => Ok(v),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::os::fd::AsFd;
    #[test]
    fn messages_and_descriptors_travel() {
        let (mut a, mut b) = UnixStream::pair().unwrap();
        // (a message larger than the socket holds: the other side reads while it is sent; nothing waits for ever)
        b.set_read_timeout(Some(std::time::Duration::from_secs(20))).unwrap();
        let m = pn_gpu::Shared::new(4096).unwrap();
        m.copy_in(0, b"OFX!");
        let sent = {
            let m = m.clone();
            std::thread::spawn(move || {
                send(&mut a, &json!({"op": "buffers", "big": "x".repeat(100_000)}), &[m.fd(), m.fd()]).unwrap();
                send(&mut a, &json!({"op": "render"}), &[]).unwrap();
                a
            })
        };
        let (v, fds) = receive(&mut b).unwrap();
        assert_eq!((v["op"].as_str(), v["big"].as_str().map(str::len), fds.len()), (Some("buffers"), Some(100_000), 2));
        let other = pn_gpu::Shared::open(fds.into_iter().next().unwrap(), m.len()).unwrap();
        assert_eq!(other.copy_out(0, 4), b"OFX!");
        let (v, fds) = receive(&mut b).unwrap();
        assert_eq!((v["op"].as_str(), fds.len()), (Some("render"), 0));
        assert!(answer(json!({"error": "no"})).is_err() && answer(json!({"ok": true})).is_ok());
        drop(sent.join().unwrap());
        assert!(receive(&mut b).is_err());
        let _ = m.fd().as_fd();
    }
}
