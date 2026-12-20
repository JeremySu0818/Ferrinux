use kernel_syscall::*;

struct Sink {
    out: Vec<u8>,
    fds: Vec<u64>,
}

impl SyscallSink for Sink {
    fn write(&mut self, fd: u64, buf: *const u8, count: usize) -> i64 {
        self.fds.push(fd);
        let bytes = unsafe { core::slice::from_raw_parts(buf, count) };
        self.out.extend_from_slice(bytes);
        count as i64
    }
    fn shutdown(&mut self) -> ! {
        panic!("shutdown requested");
    }
}

#[test]
fn write_routes_to_sink() {
    let mut sink = Sink {
        out: Vec::new(),
        fds: Vec::new(),
    };
    let msg = b"hello\n";
    let r = dispatch(
        SYS_WRITE,
        [1, msg.as_ptr() as u64, msg.len() as u64, 0, 0, 0],
        &mut sink,
        &mut |_, _| {},
    );
    assert_eq!(r, 6);
    assert_eq!(sink.out, b"hello\n");
    assert_eq!(
        dispatch(
            SYS_WRITE,
            [3, msg.as_ptr() as u64, 1, 0, 0, 0],
            &mut sink,
            &mut |_, _| {}
        ),
        -9
    );
}

#[test]
fn uname_fills_identity() {
    let mut sink = Sink {
        out: Vec::new(),
        fds: Vec::new(),
    };
    let mut buf = vec![0u8; UTSNAME_SIZE];
    let r = dispatch(
        SYS_UNAME,
        [buf.as_mut_ptr() as u64, 0, 0, 0, 0, 0],
        &mut sink,
        &mut |p, b| unsafe { core::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len()) },
    );
    assert_eq!(r, 0);
    assert_eq!(&buf[0..5], b"Linux");
    assert_eq!(&buf[2 * 65..2 * 65 + 5], b"7.3.9");
    assert_eq!(&buf[4 * 65..4 * 65 + 6], b"x86_64");
    assert_eq!(
        dispatch(SYS_UNAME, [0, 0, 0, 0, 0, 0], &mut sink, &mut |_, _| {}),
        -22
    );
}

#[test]
fn getpid_and_unknown() {
    let mut sink = Sink {
        out: Vec::new(),
        fds: Vec::new(),
    };
    assert_eq!(
        dispatch(SYS_GETPID, [0, 0, 0, 0, 0, 0], &mut sink, &mut |_, _| {}),
        1
    );
    assert_eq!(
        dispatch(999, [0, 0, 0, 0, 0, 0], &mut sink, &mut |_, _| {}),
        -38
    );
    assert_eq!(
        dispatch(
            SYS_REBOOT,
            [0xdead, 0xbeef, LINUX_REBOOT_CMD_RESTART, 0, 0, 0],
            &mut sink,
            &mut |_, _| {}
        ),
        -22
    );
}
