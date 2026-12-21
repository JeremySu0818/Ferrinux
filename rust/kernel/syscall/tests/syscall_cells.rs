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
    fn iopl(&mut self, level: u64) -> i64 {
        if level > 3 {
            -(EINVAL as i64)
        } else {
            level as i64
        }
    }
    fn exit(&mut self, code: u64) -> ! {
        panic!("exit requested: {code}");
    }
}

#[test]
fn init_identity_syscalls() {
    let mut iopl_out = u32::MAX;
    let mut sink = Sink {
        out: Vec::new(),
        fds: Vec::new(),
    };
    for (nr, want) in [
        (SYS_GETPID, 1),
        (SYS_GETTID, 1),
        (SYS_GETUID, 0),
        (SYS_GETGID, 0),
        (SYS_GETPPID, 0),
        (SYS_GETEUID, 0),
        (SYS_GETEGID, 0),
        (SYS_GETSID, 1),
        (SYS_GETPGID, 1),
    ] {
        assert_eq!(
            dispatch(nr, [0; 6], &mut sink, &mut |_, _| {}, &mut iopl_out),
            want
        );
    }
}

#[test]
#[should_panic(expected = "exit requested: 42")]
fn exit_panics_for_init() {
    let mut iopl_out = u32::MAX;
    let mut sink = Sink {
        out: Vec::new(),
        fds: Vec::new(),
    };
    dispatch(SYS_EXIT, [42, 0, 0, 0, 0, 0], &mut sink, &mut |_, _| {}, &mut iopl_out);
}

#[test]
fn write_routes_to_sink() {
    let mut iopl_out = u32::MAX;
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
        &mut iopl_out,
    );
    assert_eq!(r, 6);
    assert_eq!(sink.out, b"hello\n");
    assert_eq!(
        dispatch(
            SYS_WRITE,
            [3, msg.as_ptr() as u64, 1, 0, 0, 0],
            &mut sink,
            &mut |_, _| {},
            &mut iopl_out,
        ),
        -9
    );
}

#[test]
fn uname_fills_identity() {
    let mut iopl_out = u32::MAX;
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
        &mut iopl_out,
    );
    assert_eq!(r, 0);
    assert_eq!(&buf[0..5], b"Linux");
    assert_eq!(&buf[2 * 65..2 * 65 + 5], b"7.3.9");
    assert_eq!(&buf[4 * 65..4 * 65 + 6], b"x86_64");
    assert_eq!(
        dispatch(SYS_UNAME, [0, 0, 0, 0, 0, 0], &mut sink, &mut |_, _| {}, &mut iopl_out),
        -22
    );
}

#[test]
fn iopl_sets_iopl_out_and_validates_level() {
    let mut sink = Sink {
        out: Vec::new(),
        fds: Vec::new(),
    };
    let mut iopl_out = u32::MAX;
    assert_eq!(
        dispatch(
            SYS_IOPL,
            [3, 0, 0, 0, 0, 0],
            &mut sink,
            &mut |_, _| {},
            &mut iopl_out,
        ),
        3
    );
    assert_eq!(iopl_out, 3);
    iopl_out = u32::MAX;
    assert_eq!(
        dispatch(
            SYS_IOPL,
            [4, 0, 0, 0, 0, 0],
            &mut sink,
            &mut |_, _| {},
            &mut iopl_out,
        ),
        -22
    );
    assert_eq!(iopl_out, u32::MAX);
}

#[test]
fn getpid_and_unknown() {
    let mut iopl_out = u32::MAX;
    let mut sink = Sink {
        out: Vec::new(),
        fds: Vec::new(),
    };
    assert_eq!(
        dispatch(SYS_GETPID, [0, 0, 0, 0, 0, 0], &mut sink, &mut |_, _| {}, &mut iopl_out),
        1
    );
    assert_eq!(
        dispatch(999, [0, 0, 0, 0, 0, 0], &mut sink, &mut |_, _| {}, &mut iopl_out),
        -38
    );
    assert_eq!(
        dispatch(
            SYS_REBOOT,
            [0xdead, 0xbeef, LINUX_REBOOT_CMD_RESTART, 0, 0, 0],
            &mut sink,
            &mut |_, _| {},
            &mut iopl_out,
        ),
        -22
    );
}
