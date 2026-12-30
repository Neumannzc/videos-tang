//! Supervised, bounded pipes. Child arguments are never passed through a shell.
use crate::common::*;
use std::{
    io::{self, Read, Write},
    os::unix::{
        io::{AsRawFd, RawFd},
        process::CommandExt,
    },
    process::{Child, Command, Stdio},
};

pub fn isolated(bin: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(bin);
    cmd.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("LANG", "C.UTF-8")
        .env("TZ", "Asia/Shanghai")
        .env("OMP_NUM_THREADS", "2")
        .env("OPENBLAS_NUM_THREADS", "1")
        .env("AV_LOG_FORCE_NOCOLOR", "1");
    for name in ["SSL_CERT_DIR", "SSL_CERT_FILE", "CUDA_VISIBLE_DEVICES"] {
        if let Some(v) = std::env::var_os(name) {
            cmd.env(name, v);
        }
    }
    cmd
}
pub struct ChildGroup(pub Child);
impl Drop for ChildGroup {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            unsafe {
                libc::kill(-(self.0.id() as i32), libc::SIGKILL);
            }
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
pub fn spawn(cmd: &mut Command, limit_mib: u64) -> Result<ChildGroup> {
    let p = std::process::id() as libc::pid_t;
    // The GPU driver can reserve a large virtual address range; use the memory
    // ceiling only for CPU-only workers, not hardware encoder sessions.
    unsafe {
        cmd.process_group(0).pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 || libc::getppid() != p {
                return Err(io::Error::last_os_error());
            }
            let limit = |kind, n| {
                let mut r = libc::rlimit {
                    rlim_cur: n,
                    rlim_max: n,
                };
                if libc::getrlimit(kind, &mut r) == 0 {
                    r.rlim_cur = n.min(r.rlim_max);
                    libc::setrlimit(kind, &r);
                }
            };
            limit(libc::RLIMIT_CORE, 0);
            limit(libc::RLIMIT_NOFILE, 512);
            if limit_mib > 0 {
                limit(libc::RLIMIT_AS, limit_mib * 1048576)
            }
            Ok(())
        });
    }
    Ok(ChildGroup(cmd.spawn().context("无法启动本地处理组件")?))
}
pub fn nonblock(fd: RawFd) -> Result<()> {
    unsafe {
        ensure!(
            libc::fcntl(
                fd,
                libc::F_SETFL,
                libc::fcntl(fd, libc::F_GETFL) | libc::O_NONBLOCK
            ) >= 0,
            "管道设置失败"
        )
    };
    Ok(())
}
fn event(fd: RawFd, events: i16) -> libc::pollfd {
    libc::pollfd {
        fd,
        events,
        revents: 0,
    }
}
pub fn pipe(
    cmd: &mut Command,
    input: &[u8],
    stop: &Cancel,
    seconds: u64,
    memory: u64,
    mut sink: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    stop.check()?;
    let start = Instant::now();
    let mut child = spawn(
        cmd.stdin(if input.is_empty() {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped()),
        memory,
    )?;
    let mut out = child.0.stdout.take().unwrap();
    let mut err = child.0.stderr.take().unwrap();
    let mut stdin = child.0.stdin.take();
    let mut fds = [
        event(out.as_raw_fd(), libc::POLLIN),
        event(err.as_raw_fd(), libc::POLLIN),
        event(
            stdin.as_ref().map(AsRawFd::as_raw_fd).unwrap_or(-1),
            libc::POLLOUT,
        ),
    ];
    for f in &fds {
        if f.fd >= 0 {
            nonblock(f.fd)?
        }
    }
    let mut bytes = vec![0u8; 65536];
    let mut message = Vec::new();
    let mut written = 0;
    let status = loop {
        stop.check()?;
        ensure!(start.elapsed().as_secs() < seconds, "本地处理超时");
        if fds[0].fd < 0 && fds[1].fd < 0 {
            if let Some(s) = child.0.try_wait()? {
                break s;
            }
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        let n = unsafe { libc::poll(fds.as_mut_ptr(), 3, 100) };
        if n < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e.into());
        }
        for (i, f) in fds.iter_mut().enumerate() {
            if f.revents == 0 {
                continue;
            }
            if i == 2 {
                if let Some(w) = stdin.as_mut() {
                    match w.write(&input[written..]) {
                        Ok(n) => written += n,
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => {
                            f.fd = -1;
                            stdin.take();
                            continue;
                        }
                        Err(e) => return Err(e.into()),
                    }
                }
                if written == input.len() {
                    f.fd = -1;
                    stdin.take();
                }
                continue;
            }
            let data = if i == 0 {
                out.read(&mut bytes)
            } else {
                err.read(&mut bytes)
            };
            match data {
                Ok(0) => f.fd = -1,
                Ok(len) => {
                    if i == 0 {
                        sink(&bytes[..len])?
                    } else {
                        message.extend_from_slice(&bytes[..len]);
                        if message.len() > 4096 {
                            message.drain(..message.len() - 4096);
                        }
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e.into()),
            }
        }
    };
    stop.check()?;
    if !status.success() {
        let msg = String::from_utf8_lossy(&message);
        let reason = msg.trim().chars().take(520).collect::<String>();
        bail!("处理组件退出（{status}） {reason}");
    }
    ensure!(written == input.len(), "子进程没有读完请求");
    Ok(())
}
pub fn capture(
    cmd: &mut Command,
    input: &[u8],
    stop: &Cancel,
    seconds: u64,
    max: usize,
) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    pipe(cmd, input, stop, seconds, 0, |chunk| {
        ensure!(data.len() + chunk.len() <= max, "处理组件输出过大");
        data.extend_from_slice(chunk);
        Ok(())
    })?;
    Ok(data)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_duplex() {
        let data = vec![5; 1024 * 1024];
        assert_eq!(
            capture(
                &mut isolated("/bin/cat"),
                &data,
                &Cancel::new(),
                3,
                data.len()
            )
            .unwrap(),
            data
        );
        assert!(capture(&mut isolated("/bin/cat"), &data, &Cancel::new(), 3, 16).is_err());
    }
    #[test]
    fn kill_children() {
        let c = Cancel::new();
        let cc = c.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            cc.stop(2);
        });
        let now = Instant::now();
        assert!(capture(isolated("/bin/sleep").arg("10"), &[], &c, 4, 0).is_err());
        assert!(now.elapsed().as_secs() < 2)
    }
}
