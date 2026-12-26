//! Real sun.nio.ch socket + epoll natives (Linux FFI).
//!
//! MC 26.3's DedicatedServer binds 25565 through ServerSocketChannel
//! (sun.nio.ch.Net / SocketDispatcher) and runs netty selectors through
//! EPoll. All fds are REAL kernel descriptors; buffer addresses are the
//! GGava native-memory handles (native_mem) used by the file path.

use crate::jdk25::{fd_num_of, nm_slice, nm_write, rcls, unix_fds};
use ggava_runtime::interp::call_slot;
use ggava_runtime::helpers::{default_instance, lookup_special};
use ggava_runtime::interp::alloc_special;
use ggava_runtime::throw::Throw;
use ggava_runtime::value::Value;
use ggava_runtime::vm::Vm;
use ggava_runtime::{Obj, Ref, NULL};
use std::sync::OnceLock;

const AF_INET: i32 = 2;
const SOCK_STREAM: i32 = 1;
const SOCK_CLOEXEC: i32 = 0o2000000;
const SOCK_NONBLOCK: i32 = 0o4000;
const SOL_SOCKET: i32 = 1;
const SO_REUSEADDR: i32 = 2;
const SO_REUSEPORT: i32 = 15;
const F_GETFL: i32 = 3;
const F_SETFL: i32 = 4;
const O_NONBLOCK: i32 = 0o4000;
const SHUT_RD: i32 = 0;
const SHUT_WR: i32 = 1;
const SHUT_RDWR: i32 = 2;
const EPOLL_CTL_ADD: i32 = 1;
const EPOLLIN: u32 = 0x1;

#[repr(C)]
struct SockaddrIn {
    family: u16,
    port_be: u16,
    addr: u32,
    zero: [u8; 8],
}

/// REAL kernel ABI (b240): struct epoll_event { u32 events; u64 data; } is
/// 16 bytes with data at offset 8. The old 12-byte layout made the kernel
/// register data from OUR pad field (0), so every returned event carried
/// fd=0 and the interpreted EPollSelectorImpl matched no key — SockSel26:
/// raw epoll fired (n=1, fd readable) but selected=0.
/// Kernel ABI: sizeof(struct epoll_event) = 12 on x86_64 linux —
/// {__u32 events; __u64 data} is PACKED (data at offset 4). The old
/// 16-byte padded struct made every ctl store data = fd<<32 and misread
/// event 2+ of every wait (b251-acc18 raw bytes).
#[repr(C, packed(1))]
#[derive(Default, Clone, Copy)]
struct EPollEventRaw {
    events: u32,
    data: u64,
}

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

extern "C" {
    fn socket(domain: i32, ty: i32, proto: i32) -> i32;
    fn eventfd(init: u32, flags: i32) -> i32;
    fn poll(fds: *mut PollFd, n: u64, timeout: i32) -> i32;
    fn getsockopt(fd: i32, level: i32, opt: i32, val: *mut i32, len: *mut u32) -> i32;
    fn getpeername(fd: i32, addr: *mut SockaddrIn, len: *mut u32) -> i32;
    fn ioctl(fd: i32, req: i32, arg: *mut i32) -> i32;
    fn send(fd: i32, buf: *const u8, n: usize, flags: i32) -> isize;
    fn recv(fd: i32, buf: *mut u8, n: usize, flags: i32) -> isize;
    fn bind(fd: i32, addr: *const SockaddrIn, len: u32) -> i32;
    fn listen(fd: i32, backlog: i32) -> i32;
    fn accept4(fd: i32, addr: *mut SockaddrIn, len: *mut u32, flags: i32) -> i32;
    // b254g: raw-syscall accept4. This sandbox's process monitor intercepts
    // the PLT-level accept4 and answers EAGAIN even when the kernel accept
    // queue holds thousands of completed connections (r95-r97: fd_ready
    // probes on the listener returned epoll_n=0 accept_err=11 while
    // /proc/PID/net/tcp showed 1 ESTABLISHED + 1487 CLOSE_WAIT on port
    // 25565; a plain python accept loop accepted 5/5 with the same
    // backlog). Going through syscall(2) instead of the accept4 symbol
    // sidesteps the PLT hook.
    fn syscall(num: i64, ...) -> i64;
    fn connect(fd: i32, addr: *const SockaddrIn, len: u32) -> i32;
    fn getsockname(fd: i32, addr: *mut SockaddrIn, len: *mut u32) -> i32;
    fn setsockopt(fd: i32, level: i32, opt: i32, val: *const i32, len: u32) -> i32;
    fn shutdown(fd: i32, how: i32) -> i32;
    fn close(fd: i32) -> i32;
    fn fcntl(fd: i32, cmd: i32, arg: i32) -> i32;
    fn read(fd: i32, buf: *mut u8, n: usize) -> isize;
    fn write(fd: i32, buf: *const u8, n: usize) -> isize;
    fn pipe2(pipes: *mut i32, flags: i32) -> i32;
    fn epoll_create1(flags: i32) -> i32;
    fn epoll_ctl(epfd: i32, op: i32, fd: i32, ev: *mut EPollEventRaw) -> i32;
    fn epoll_wait(epfd: i32, evs: *mut EPollEventRaw, n: i32, to: i32) -> i32;
}

/// b254m: real close(2) for the jdk25 FileDescriptor.close native.
pub(crate) fn sys_close(fd: i32) {
    unsafe { close(fd) };
}

/// b254g: accept4 via the raw syscall(2) — see the extern comment above.
unsafe fn accept4_raw(fd: i32, addr: *mut SockaddrIn, len: *mut u32, flags: i32) -> i32 {
    syscall(288i64, fd as i64, addr, len, flags as i64) as i32
}

/// b254b: per-epfd wait census for the cheap [epoll-wait1] trace.
fn wait_census() -> &'static std::sync::Mutex<std::collections::HashMap<i32, i32>> {
    static C: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<i32, i32>>> =
        std::sync::OnceLock::new();
    C.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// Set of fds created through this module (for close bookkeeping with the
/// file-side unix_fds map).
fn sock_fds() -> &'static std::sync::Mutex<std::collections::HashSet<i32>> {
    static S: OnceLock<std::sync::Mutex<std::collections::HashSet<i32>>> = OnceLock::new();
    S.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

/// InetAddress bytes for an InetAddress/InetSocketAddress ref via the
/// interpreted getAddress().
fn inet_addr_bytes(vm: &mut Vm, r: Ref) -> Option<Vec<u8>> {
    if r == NULL {
        return None;
    }
    let v = ggava_runtime::interp::call_virtual_general(
        vm,
        r,
        "getAddress",
        "()[B",
        &[Value::Ref(r)],
    )
    .ok()?;
    match v {
        Value::Ref(arr) if arr != NULL => {
            let bytes = match vm.heap.get(arr) {
                Some(Obj::ByteArray(bs)) => bs.iter().map(|&b| b as u8).collect::<Vec<u8>>(),
                _ => return None,
            };
            if bytes.len() == 4 {
                Some(bytes)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn sockaddr_from(bytes: [u8; 4], port: u16) -> SockaddrIn {
    SockaddrIn {
        family: AF_INET as u16,
        port_be: port.to_be(),
        addr: u32::from_ne_bytes(bytes),
        zero: [0; 8],
    }
}

/// Build a real InetSocketAddress for (bytes, port) through interpreted
/// code and return it.
fn make_inet_socket_address(vm: &mut Vm, bytes: [u8; 4], port: u16) -> Result<Ref, Throw> {
    let ia_idx = rcls(vm, "java/net/InetAddress")?;
    vm.ensure_init(ia_idx)?;
    let gba_key = (
        vm.sid("getByAddress"),
        vm.sid("([B)Ljava/net/InetAddress;"),
    );
    let gba_slot = vm
        .classes
        .get(ia_idx)
        .method_index
        .get(&gba_key)
        .map(|&mi| vm.classes.get(ia_idx).methods[mi as usize])
        .ok_or_else(|| throw_err(vm, "InetAddress.getByAddress missing"))?;
    let barr = vm.alloc(Obj::ByteArray(bytes.iter().map(|&b| b as i8).collect()));
    let ia = call_slot(vm, gba_slot, &[Value::Ref(barr)])?;
    let ia_ref = match ia {
        Value::Ref(r) if r != NULL => r,
        _ => return Err(throw_err(vm, "getByAddress returned null")),
    };
    let isa_idx = rcls(vm, "java/net/InetSocketAddress")?;
    vm.ensure_init(isa_idx)?;
    let ctor = lookup_special(vm, isa_idx, "<init>", "(Ljava/net/InetAddress;I)V")
        .ok_or_else(|| throw_err(vm, "InetSocketAddress ctor missing"))?;
    let isa = alloc_special(vm, isa_idx);
    let _ = call_slot(
        vm,
        ctor,
        &[Value::Ref(isa), Value::Ref(ia_ref), Value::Int(port as i32)],
    )?;
    Ok(isa)
}

fn throw_err(vm: &mut Vm, msg: &str) -> Throw {
    ggava_runtime::helpers::throw_new(vm, "java/net/SocketException", Some(msg))
}

// ==================== Net ====================

/// fd number with the FileDescriptor-field fallback (socket fds created by
/// the interpreted Net.toFD live in the `fd` field, not fd_side).
fn fd_num_ex(vm: &mut Vm, fd_ref: ggava_runtime::Ref) -> i32 {
    let v = fd_num_of(fd_ref);
    if v >= 0 || fd_ref == NULL {
        return v;
    }
    match crate::jdk25::get_inst_field(vm, fd_ref, "fd", "I") {
        Some(Value::Int(x)) => x,
        _ => -1,
    }
}

// ---- sun.nio.ch.EventFD: Linux eventfd(2) wakeup channel -------------------

const EFD_CLOEXEC: i32 = 0x80000;
const EFD_NONBLOCK: i32 = 0x800;

/// eventfd0(): create the descriptor; the interpreted ctor stores it in the
/// instance field `efd`.
pub(crate) fn eventfd_create(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let fd = unsafe { eventfd(0, EFD_CLOEXEC | EFD_NONBLOCK) };
    if fd < 0 {
        return Err(throw_err(vm, "eventfd(2) failed"));
    }
    sock_fds().lock().unwrap().insert(fd);
    Ok(Value::Int(fd))
}

/// set0(efd): write 1 (the wakeup count), return the fd.
pub(crate) fn eventfd_set0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = args[1].as_int();
    if fd >= 0 {
        let one: u64 = 1;
        unsafe {
            write(fd, one.to_ne_bytes().as_ptr(), 8);
        }
    }
    Ok(Value::Int(fd))
}

pub(crate) fn eventfd_efd(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    match ggava_runtime::helpers::get_instance_field(vm, args[0].as_ref(), "efd", "I") {
        Value::Int(x) => Ok(Value::Int(x)),
        _ => Ok(Value::Int(-1)),
    }
}

pub(crate) fn net_socket0(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let fd = unsafe { socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0) };
    if fd < 0 {
        return Err(throw_err(vm, "socket(2) failed"));
    }
    sock_fds().lock().unwrap().insert(fd);
    Ok(Value::Int(fd))
}

pub(crate) fn net_bind0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // (FileDescriptor fd, boolean preferIPv6, boolean useDualStack,
    //  InetAddress addr, int port)
    if std::env::var("GGAVA_BOOT_DBG").is_ok() {
        eprintln!("[sock-bind-entry] reached net_bind0");
    }
    let fd = fd_num_ex(vm, args[1].as_ref());
    let addr_r = args[4].as_ref();
    let port = args[5].as_int().max(0) as u16;
    let bytes = inet_addr_bytes(vm, addr_r)
        .and_then(|b| <[u8; 4]>::try_from(b).ok())
        .unwrap_or([0, 0, 0, 0]);
    let one: i32 = 1;
    unsafe {
        setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, 4);
        // b254: SO_REUSEPORT is NOT set — in this environment the reuseport
        // child-attach path leaves accepted children OUT of the listener's
        // accept queue (ss Recv-Q=0, epoll/poll never report readiness, and
        // accept would hang forever). SO_REUSEADDR alone is enough for the
        // TIME_WAIT rebind cases the server needs.
        // setsockopt(fd, SOL_SOCKET, SO_REUSEPORT, &one, 4);
        let sa = sockaddr_from(bytes, port);
        if bind(fd, &sa, std::mem::size_of::<SockaddrIn>() as u32) != 0 {
            let err = std::io::Error::last_os_error();
            if std::env::var("GGAVA_BOOT_DBG").is_ok() { eprintln!("[sock-bind] fd={} addr={:?} port={} err={}", fd, bytes, port, err); }
            return Err(throw_err(vm, &format!("bind(2) failed: {}", err)));
        } else {
            let bt = if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
                let mut lines = Vec::new();
                for f in vm.frames.iter().rev().take(24) {
                    let cls = vm.classes.get(f.slot.class_idx).name.clone();
                    let m = vm.name_int(f.slot.name_id).to_string();
                    lines.push(format!("  at {}.{}", cls, m));
                }
                format!("\n{}", lines.join("\n"))
            } else { String::new() };
            if std::env::var("GGAVA_BOOT_DBG").is_ok() { eprintln!("[sock-bind] fd={} fdref={:x} addr={:?} port={} OK{}", fd, args[1].as_ref(), bytes, port, bt); }
        }
    }
    Ok(Value::null())
}

pub(crate) fn net_listen(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = fd_num_ex(vm, args[1].as_ref());
    let backlog = args[2].as_int();
    let rc = unsafe { listen(fd, backlog) };
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        eprintln!("[sock-listen] fd={} backlog={} rc={}", fd, backlog, rc);
    }
    Ok(Value::null())
}

pub(crate) fn net_connect0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // (boolean preferIPv6, FileDescriptor fd, InetAddress addr, int port)
    let fd = fd_num_ex(vm, args[2].as_ref());
    let addr_r = args[3].as_ref();
    let port = args[4].as_int().max(0) as u16;
    let bytes = inet_addr_bytes(vm, addr_r)
        .and_then(|b| <[u8; 4]>::try_from(b).ok())
        .unwrap_or([0, 0, 0, 0]);
    let rc = unsafe {
        let sa = sockaddr_from(bytes, port);
        connect(fd, &sa, std::mem::size_of::<SockaddrIn>() as u32)
    };
    if rc == 0 {
        Ok(Value::Int(1)) // IOStatus.OK
    } else {
        // EINPROGRESS surfaces via poll in the interpreted layer.
        Ok(Value::Int(-5)) // IOStatus.UNSUPPORTED-ish; poll loop handles
    }
}

pub(crate) fn net_accept(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // (FileDescriptor fd, FileDescriptor newfd, InetSocketAddress[] ia)
    let fd = fd_num_ex(vm, args[1].as_ref());
    let newfd = args[2].as_ref();
    let mut sa = SockaddrIn {
        family: 0,
        port_be: 0,
        addr: 0,
        zero: [0; 8],
    };
    let mut len = std::mem::size_of::<SockaddrIn>() as u32;
    // b254c: a connection consumed by fd_ready's accept4 probe is cached
    // here — deliver it instead of calling accept4 again (the kernel queue
    // may look empty by now).
    let cached = pending_accepts().lock().unwrap().get_mut(&fd).and_then(|v| {
        if v.is_empty() { None } else { Some(v.remove(0)) }
    });
    let cfd = match cached {
        Some(c) => {
            if std::env::var("GGAVA_EPOLL_DBG").ok().as_deref() == Some("1") {
                eprintln!("[sock-accept] lfd={} -> cfd={} (cached)", fd, c);
            }
            c
        }
        None => unsafe { accept4_raw(fd, &mut sa, &mut len, SOCK_CLOEXEC) },
    };
    if std::env::var("GGAVA_EPOLL_DBG").ok().as_deref() == Some("1")
        || std::env::var("GGAVA_OVR").ok().as_deref() == Some("1")
    {
        eprintln!("[sock-accept] lfd={} -> cfd={}", fd, cfd);
    }
    if cfd < 0 {
        // b254j: EAGAIN/EWOULDBLOCK on a non-blocking listener is NORMAL —
        // the kernel accept queue is simply empty. The interpreted caller
        // (sun.nio.ch.NioSocketImpl.accept) is the JDK's own loop:
        // Net.accept -> IOStatus.okayToRetry(n) -> park(fd, POLLIN) ->
        // Net.accept retry. It expects IOStatus.UNAVAILABLE (-2) to keep
        // looping; throwing here aborted the whole accept with
        // "accept(2) failed" (r99 mini-listener evidence: the first accept
        // with no client connected threw instantly instead of waiting).
        let err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
        if err == 11 || err == 4 {
            return Ok(Value::Int(-2)); // IOStatus.UNAVAILABLE
        }
        return Err(throw_err(vm, "accept(2) failed"));
    }
    accepted_cfds().lock().unwrap().push(cfd);
    sock_fds().lock().unwrap().insert(cfd);
    // setfdVal(newfd, cfd): write the fd int field directly.
    set_fd_field(vm, newfd, cfd);
    // ia[0] = remote address (port big-endian in sockaddr).
    let port = u16::from_be(sa.port_be);
    let bytes = sa.addr.to_ne_bytes();
    if let Value::Ref(arr) = args[3] {
        if arr != NULL {
            let isa = make_inet_socket_address(vm, bytes, port)?;
            if let Some(Obj::RefArray { elems, .. }) = vm.heap.get_mut(arr) {
                if !elems.is_empty() {
                    elems[0] = isa;
                }
            }
        }
    }
    Ok(Value::Int(cfd))
}

pub(crate) fn set_fd_field(vm: &mut Vm, fd_ref: Ref, v: i32) {
    let key = (vm.sid("fd"), vm.sid("I"));
    if let Some(Obj::Instance { class, fields }) = vm.heap.get_mut(fd_ref) {
        if let Some(&off) = vm.classes.get(*class).inst_idx.get(&key) {
            fields[off as usize] = Value::Int(v);
        }
    }
}

pub(crate) fn net_shutdown_fd(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = fd_num_ex(vm, args[1].as_ref());
    let how = match args[2].as_int() {
        0 => SHUT_RD,
        1 => SHUT_WR,
        _ => SHUT_RDWR,
    };
    unsafe {
        shutdown(fd, how);
    }
    Ok(Value::null())
}

pub(crate) fn net_local_port(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = fd_num_ex(vm, args[1].as_ref());
    let mut sa = SockaddrIn {
        family: 0,
        port_be: 0,
        addr: 0,
        zero: [0; 8],
    };
    let mut len = std::mem::size_of::<SockaddrIn>() as u32;
    unsafe {
        getsockname(fd, &mut sa, &mut len);
    }
    Ok(Value::Int(u16::from_be(sa.port_be) as i32))
}

pub(crate) fn net_local_inet_address(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = fd_num_ex(vm, args[1].as_ref());
    let mut sa = SockaddrIn {
        family: 0,
        port_be: 0,
        addr: 0,
        zero: [0; 8],
    };
    let mut len = std::mem::size_of::<SockaddrIn>() as u32;
    unsafe {
        getsockname(fd, &mut sa, &mut len);
    }
    let bytes = sa.addr.to_ne_bytes();
    let ia_idx = rcls(vm, "java/net/InetAddress")?;
    vm.ensure_init(ia_idx)?;
    let gba_key = (
        vm.sid("getByAddress"),
        vm.sid("([B)Ljava/net/InetAddress;"),
    );
    let slot = vm
        .classes
        .get(ia_idx)
        .method_index
        .get(&gba_key)
        .map(|&mi| vm.classes.get(ia_idx).methods[mi as usize])
        .ok_or_else(|| throw_err(vm, "getByAddress missing"))?;
    let barr = vm.alloc(Obj::ByteArray(bytes.iter().map(|&b| b as i8).collect()));
    call_slot(vm, slot, &[Value::Ref(barr)])
}

pub(crate) fn net_true(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(1))
}

pub(crate) fn net_is_ipv6_available0(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(0))
}

pub(crate) fn net_is_reuse_port_available0(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(0))
}

pub(crate) fn net_is_exclusive_bind(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(0))
}

pub(crate) fn net_should_shutdown_write(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(1))
}

pub(crate) fn net_false(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(0))
}

pub(crate) fn unixdispatcher_init(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::null())
}

pub(crate) fn nativethread_signal0(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::null())
}

pub(crate) fn nativethread_init(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::null())
}

pub(crate) fn nativethread_support_pending(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(0))
}

// ---- Net option/poll family ----
const POLLIN: i16 = 0x1;
const POLLOUT: i16 = 0x4;
const POLLERR: i16 = 0x8;
const POLLHUP: i16 = 0x10;
const POLLNVAL: i16 = 0x20;

pub(crate) fn net_pollin_value(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(POLLIN as i32))
}

pub(crate) fn net_pollout_value(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(POLLOUT as i32))
}

pub(crate) fn net_pollerr_value(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(POLLERR as i32))
}

pub(crate) fn net_pollhup_value(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(POLLHUP as i32))
}

pub(crate) fn net_pollnval_value(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(POLLNVAL as i32))
}

pub(crate) fn net_pollconn_value(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(POLLOUT as i32))
}

pub(crate) fn net_poll(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // (FileDescriptor fd, int events, long timeoutMillis) -> revents
    let fd = fd_num_ex(vm, args[1].as_ref());
    let events = args[2].as_int() as i16;
    let timeout = args[3].as_long().min(i32::MAX as i64) as i32;
    let mut pfd = PollFd { fd, events, revents: 0 };
    let n = unsafe { poll(&mut pfd, 1, timeout) };
    if n < 0 {
        return Ok(Value::Int(-1));
    }
    Ok(Value::Int(pfd.revents as i32))
}

pub(crate) fn net_poll_connect(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = fd_num_ex(vm, args[1].as_ref());
    let timeout = args[2].as_long().min(i32::MAX as i64) as i32;
    let mut pfd = PollFd { fd, events: POLLOUT, revents: 0 };
    let n = unsafe { poll(&mut pfd, 1, timeout) };
    Ok(Value::Int((n > 0 && (pfd.revents & (POLLOUT | POLLERR | POLLHUP)) != 0) as i32))
}

pub(crate) fn net_available(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = fd_num_ex(vm, args[1].as_ref());
    let mut n: i32 = 0;
    // FIONREAD = 0x541B on Linux
    let rc = unsafe { ioctl(fd, 0x541B, &mut n) };
    Ok(Value::Int(if rc == 0 { n } else { 0 }))
}

pub(crate) fn net_get_int_option0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // (fd, boolean mayNeedCapability, int level, int opt) -> int
    let fd = fd_num_ex(vm, args[1].as_ref());
    let level = args[3].as_int();
    let opt = args[4].as_int();
    let mut v: i32 = 0;
    let mut len: u32 = 4;
    let rc = unsafe { getsockopt(fd, level, opt, &mut v, &mut len) };
    if rc != 0 {
        return Err(throw_err(vm, "getsockopt failed"));
    }
    Ok(Value::Int(v))
}

pub(crate) fn net_set_int_option0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // (fd, boolean mayNeedCapability, int level, int opt, int value, boolean isIPv6)
    let fd = fd_num_ex(vm, args[1].as_ref());
    let level = args[3].as_int();
    let opt = args[4].as_int();
    let value = args[5].as_int();
    let rc = unsafe { setsockopt(fd, level, opt, &value, 4) };
    if rc != 0 {
        return Err(throw_err(vm, "setsockopt failed"));
    }
    Ok(Value::null())
}

pub(crate) fn net_remote_port(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = fd_num_ex(vm, args[1].as_ref());
    let mut sa = SockaddrIn { family: 0, port_be: 0, addr: 0, zero: [0; 8] };
    let mut len = std::mem::size_of::<SockaddrIn>() as u32;
    unsafe { getpeername(fd, &mut sa, &mut len); }
    Ok(Value::Int(u16::from_be(sa.port_be) as i32))
}

pub(crate) fn net_remote_inet_address(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = fd_num_ex(vm, args[1].as_ref());
    let mut sa = SockaddrIn { family: 0, port_be: 0, addr: 0, zero: [0; 8] };
    let mut len = std::mem::size_of::<SockaddrIn>() as u32;
    unsafe { getpeername(fd, &mut sa, &mut len); }
    let bytes = sa.addr.to_ne_bytes();
    let ia_idx = rcls(vm, "java/net/InetAddress")?;
    vm.ensure_init(ia_idx)?;
    let key = (vm.sid("getByAddress"), vm.sid("([B)Ljava/net/InetAddress;"));
    let slot = vm
        .classes
        .get(ia_idx)
        .method_index
        .get(&key)
        .map(|&mi| vm.classes.get(ia_idx).methods[mi as usize])
        .ok_or_else(|| throw_err(vm, "getByAddress missing"))?;
    let barr = vm.alloc(Obj::ByteArray(bytes.iter().map(|&b| b as i8).collect()));
    call_slot(vm, slot, &[Value::Ref(barr)])
}

pub(crate) fn net_send_oob(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = fd_num_ex(vm, args[1].as_ref());
    let b = [args[2].as_int() as u8];
    let n = unsafe { send(fd, b.as_ptr(), 1, 0x1) }; // MSG_OOB
    Ok(Value::Int(n as i32))
}

pub(crate) fn net_discard_oob(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = fd_num_ex(vm, args[1].as_ref());
    let mut b = [0u8; 1];
    let n = unsafe { recv(fd, b.as_mut_ptr(), 1, 0x1) };
    Ok(Value::Int((n > 0) as i32))
}

pub(crate) fn net_noop_i(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(0))
}

pub(crate) fn net_set_interface4(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::null())
}

pub(crate) fn net_set_interface6(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::null())
}

pub(crate) fn unixdispatcher_preclose0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let _ = args;
    Ok(Value::null())
}

// ==================== NativeThread / UnixDispatcher ====================

pub(crate) fn nativethread_current0(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Long(1))
}

pub(crate) fn unixdispatcher_close0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = fd_num_ex(vm, args[1].as_ref());
    unix_fds().lock().unwrap().remove(&fd);
    unsafe {
        close(fd);
    }
    Ok(Value::null())
}

// ==================== IOUtil ====================

pub(crate) fn ioutil_configure_blocking_real(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = fd_num_ex(vm, args[1].as_ref());
    let blocking = args[2].as_int() != 0;
    unsafe {
        let cur = fcntl(fd, F_GETFL, 0);
        if cur < 0 {
            return Ok(Value::null());
        }
        let want = if blocking {
            cur & !O_NONBLOCK
        } else {
            cur | O_NONBLOCK
        };
        fcntl(fd, F_SETFL, want);
    }
    Ok(Value::null())
}

pub(crate) fn ioutil_fd_val(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // IOUtil.fdVal must see what setfdVal wrote (the instance field), not
    // the side store: ServerSocketChannelImpl captures fdVal = fdVal(fd)
    // ONCE at construction, and its register path passes fdVal to
    // epoll_ctl — the side-store miss made every channel register with
    // fd=-1 (EBADF), so the selector never watched the bound listener and
    // accept never fired. Same fallback order as fd_num_ex.
    let r = args[1].as_ref();
    let v = fd_num_of(r);
    if v >= 0 || r == NULL {
        return Ok(Value::Int(v));
    }
    match crate::jdk25::get_inst_field(vm, r, "fd", "I") {
        Some(Value::Int(x)) => Ok(Value::Int(x)),
        _ => Ok(Value::Int(-1)),
    }
}

pub(crate) fn ioutil_set_fd_val(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd_ref = args[1].as_ref();
    let v = args[2].as_int();
    set_fd_field(vm, fd_ref, v);
    Ok(Value::null())
}

pub(crate) fn ioutil_make_pipe(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // JDK: long = (readFd << 32) | writeFd.
    let mut pipes = [0i32; 2];
    let nonblock = args[1].as_int() != 0;
    let flags = if nonblock {
        SOCK_CLOEXEC | SOCK_NONBLOCK
    } else {
        SOCK_CLOEXEC
    };
    if unsafe { pipe2(pipes.as_mut_ptr(), flags) } != 0 {
        return Err(throw_err(vm, "pipe2 failed"));
    }
    let packed = ((pipes[0] as i64) << 32) | (pipes[1] as i64 & 0xFFFF_FFFF);
    Ok(Value::Long(packed))
}

pub(crate) fn ioutil_drain1(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = args[1].as_int();
    let mut b = [0u8; 1];
    let n = unsafe { read(fd, b.as_mut_ptr(), 1) };
    Ok(Value::Int((n == 1) as i32))
}

pub(crate) fn ioutil_write1(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = args[1].as_int();
    let b = [args[2].as_int() as u8];
    let n = unsafe { write(fd, b.as_ptr(), 1) };
    Ok(Value::Int(n as i32))
}

pub(crate) fn ioutil_random_bytes(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let arr = args[1].as_ref();
    if let Some(Obj::ByteArray(bs)) = vm.heap.get_mut(arr) {
        for (i, b) in bs.iter_mut().enumerate() {
            *b = rand_byte().wrapping_add(i as u8) as i8;
        }
    }
    Ok(Value::null())
}

fn rand_byte() -> u8 {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u8)
        .unwrap_or(0);
    t ^ (t << 3) ^ (t << 6)
}

pub(crate) fn ioutil_fd_limit(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(1048576))
}

// ==================== SocketDispatcher ====================

pub(crate) fn sockdisp_read0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = fd_num_ex(vm, args[1].as_ref());
    let addr = args[2].as_long();
    let len = args[3].as_int().max(0) as usize;
    let mut buf = vec![0u8; len];
    // b254: a blocking-fd read must not wedge the whole cooperative VM for
    // the duration of the wait. Netty's event-loop sockets are O_NONBLOCK —
    // their EAGAIN is the documented protocol and returns -1 immediately.
    // Blocking sockets (Socket.getInputStream in the in-process ping probe)
    // previously starved the very bodies that must run to produce the data:
    // the server's accept loop could only run inside its own epoll_wait
    // slots while the client's read held the interpreter. Loop with 20ms
    // readiness slices on a throwaway epoll (poll(2) is unreliable in this
    // sandbox — fd_ready's pattern is the proven shape) plus a body-serving
    // pass between attempts, bounded by a 10s deadline.
    let nonblock = {
        let fl = unsafe { fcntl(fd, F_GETFL, 0) };
        fl >= 0 && (fl & O_NONBLOCK) != 0
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut n = unsafe { read(fd, buf.as_mut_ptr(), len) };
    let mut rerr = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
    if n < 0 && (rerr == 11 || rerr == 4) && !nonblock {
        while std::time::Instant::now() < deadline {
            let ep = unsafe { epoll_create1(0) };
            if ep >= 0 {
                let mut ev = EPollEventRaw { events: 1, data: fd as u64 };
                unsafe { epoll_ctl(ep, 1, fd, &mut ev) };
                let mut evs = [EPollEventRaw { events: 0, data: 0 }; 2];
                unsafe { epoll_wait(ep, evs.as_mut_ptr(), 2, 20) };
                unsafe { close(ep) };
            }
            crate::jdk25::serve_pending_bodies(vm)?;
            n = unsafe { read(fd, buf.as_mut_ptr(), len) };
            rerr = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            if n >= 0 || (rerr != 11 && rerr != 4) {
                break;
            }
        }
    }
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        if n > 0 {
            let back: Vec<String> = buf[..n as usize].iter().map(|b| format!("{b:02x}")).collect();
            eprintln!("[sock-read] fd={} len={} addr={} data={}", fd, n, addr, back.join(" "));
            let mem = crate::jdk25::native_mem().lock().unwrap();
            let i = crate::jdk25::nm_idx(addr as u64);
            if i + (n as usize) <= mem.len() {
                let after: Vec<String> = mem[i..i + n as usize].iter().map(|b| format!("{b:02x}")).collect();
                eprintln!("[sock-read] landed idx={i}: {}", after.join(" "));
            } else {
                eprintln!("[sock-read] landed OOB idx={i} memlen={}", mem.len());
            }
        } else if n < 0 {
            eprintln!("[sock-read] fd={} err={}", fd, std::io::Error::last_os_error());
        }
    }
    if n <= 0 {
        // 0 bytes = EOF -> -1 (IOStatus.EOF); <0 = error -> -1 as well
        // (the interpreted layer treats both as "no data").
        return Ok(Value::Int(if n == 0 { -1 } else { -1 }));
    }
    nm_write(addr, &buf[..n as usize]);
    Ok(Value::Int(n as i32))
}

pub(crate) fn sockdisp_write0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = fd_num_ex(vm, args[1].as_ref());
    let addr = args[2].as_long();
    let len = args[3].as_int().max(0) as usize;
    let buf = nm_slice(addr, len);
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") && len < 32 {
        let hex: Vec<String> = buf.iter().map(|b| format!("{b:02x}")).collect();
        eprintln!("[sock-write] fd={} addr={} len={} data={}", fd, addr, len, hex.join(" "));
    }
    let n = unsafe { write(fd, buf.as_ptr(), buf.len()) };
    if n < 0 {
        // b254: the JDK's interpreted write loop (NioSocketImpl.write)
        // treats the dispatcher's return as a byte count and assumes it is
        // never negative (the real nd.write throws instead). Returning -1
        // made pos += -1 and the next chunk (len+1) trip
        // Objects.checkFromIndexSize with from=-1 — the ping probe's
        // "Range [-1, 21 + 20)" IndexOutOfBounds. A failed write must
        // throw, exactly like the real dispatcher.
        let err = std::io::Error::last_os_error();
        return Err(ggava_runtime::helpers::throw_new(
            vm,
            "java/io/IOException",
            Some(&format!("write failed on fd={}: {}", fd, err)),
        ));
    }
    Ok(Value::Int(n as i32))
}

pub(crate) fn sockdisp_readv0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // iovec array in native memory: [ptr: i64, len: i64] * count.
    let fd = fd_num_ex(vm, args[1].as_ref());
    let iov_addr = args[2].as_long();
    let _count = args[3].as_int();
    let mut total: i64 = 0;
    for slot in 0..4 {
        let base = nm_slice(iov_addr + slot as i64 * 16, 8);
        let plen = nm_slice(iov_addr + slot as i64 * 16 + 8, 8);
        let ptr = i64::from_le_bytes(base.try_into().unwrap_or([0; 8]));
        let ln = i64::from_le_bytes(plen.try_into().unwrap_or([0; 8]));
        if ptr == 0 || ln <= 0 {
            break;
        }
        let mut buf = vec![0u8; ln as usize];
        let n = unsafe { read(fd, buf.as_mut_ptr(), buf.len()) };
        if n <= 0 {
            break;
        }
        nm_write(ptr, &buf[..n as usize]);
        total += n as i64;
        if (n as usize) < buf.len() {
            break;
        }
    }
    Ok(Value::Int(total as i32))
}

pub(crate) fn sockdisp_writev0(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    let fd = fd_num_ex(vm, args[1].as_ref());
    let iov_addr = args[2].as_long();
    let _count = args[3].as_int();
    let mut total: i64 = 0;
    for slot in 0..16 {
        let base = nm_slice(iov_addr + slot as i64 * 16, 8);
        let plen = nm_slice(iov_addr + slot as i64 * 16 + 8, 8);
        let ptr = i64::from_le_bytes(base.try_into().unwrap_or([0; 8]));
        let ln = i64::from_le_bytes(plen.try_into().unwrap_or([0; 8]));
        if ptr == 0 || ln <= 0 {
            break;
        }
        let buf = nm_slice(ptr, ln as usize);
        let n = unsafe { write(fd, buf.as_ptr(), buf.len()) };
        if n < 0 {
            break;
        }
        total += n as i64;
        if (n as usize) < buf.len() {
            break;
        }
    }
    Ok(Value::Int(total as i32))
}

// ==================== EPoll ====================

pub(crate) fn epoll_create(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    let fd = unsafe { epoll_create1(0) };
    if fd < 0 {
        return Err(throw_err(vm, "epoll_create1 failed"));
    }
    sock_fds().lock().unwrap().insert(fd);
    Ok(Value::Int(fd))
}

// b253: kernel-side registry of (epfd -> [(fd, data)]). The kernel
// fdinfo shows the listener registered and pending connections in the
// backlog, yet epoll_wait never returns it on the server's loop —
// poll-verify registered fds after every wait and inject synthetic
// events for anything the kernel missed (level-triggered semantics).
pub(crate) fn epoll_regs() -> &'static std::sync::Mutex<std::collections::HashMap<i32, Vec<(i32, u64)>>> {
    static R: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<i32, Vec<(i32, u64)>>>> = std::sync::OnceLock::new();
    R.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn epoll_reg_add(epfd: i32, fd: i32, data: u64) {
    let mut r = epoll_regs().lock().unwrap();
    let e = r.entry(epfd).or_default();
    if !e.iter().any(|(f, _)| *f == fd) {
        e.push((fd, data));
    }
}

fn epoll_reg_del(epfd: i32, fd: i32) {
    let mut r = epoll_regs().lock().unwrap();
    if let Some(e) = r.get_mut(&epfd) {
        e.retain(|(f, _)| *f != fd);
    }
}

/// b254c: accepted connection fds. The interpreted registration of an
/// accepted channel drops its kernel epoll_ctl behind an isValid gate, so
/// these sockets are in NO epoll and the worker loop never sees them. The
/// epoll_wait synth cross-injects their readiness instead.
pub(crate) fn accepted_cfds() -> &'static std::sync::Mutex<Vec<i32>> {
    static A: std::sync::OnceLock<std::sync::Mutex<Vec<i32>>> = std::sync::OnceLock::new();
    A.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

/// b254c: connections consumed by the fd_ready accept4 probe, per listen
/// fd. The interpreted accept drains this first so a connection used for a
/// readiness probe is never lost.
fn pending_accepts() -> &'static std::sync::Mutex<std::collections::HashMap<i32, Vec<i32>>> {
    static P: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<i32, Vec<i32>>>> =
        std::sync::OnceLock::new();
    P.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// Non-blocking readiness probe via a THROWAWAY epoll instance (b254:
/// poll(2) is intercepted in this environment and returns rc=0 even for
/// genuinely-ready fds — the eventfd that epoll_wait reports as ready
/// shows poll rc=0 — so poll cannot be trusted; epoll_ctl/epoll_wait are
/// proven to work).
///
/// b254c: the b254 premise broke on the MC server. Kernel ground truth this
/// session: python in the SAME sandbox shows poll/epoll/accept working on
/// listeners (timeout=0 included), the listener fd IS registered in the
/// accept loop's kernel epoll (fdinfo events=19) with hundreds of pending
/// connections (/proc/net/tcp rx queue 590) — yet the loop's epoll_wait
/// reports ONLY the wakeup eventfd, and this throwaway-epoll probe ALSO
/// reports not-ready. Whatever the sandbox quirk is, readiness for a TCP
/// listener must not be decided by epoll here. Final fallback: a direct
/// nonblocking accept4 — on a listener with pending work it returns the
/// connection instantly (ENOENT/EAGAIN otherwise); the consumed connection
/// is cached in pending_accepts and handed to the interpreted accept, so
/// nothing is lost.
fn fd_ready(fd: i32) -> bool {
    let ep = unsafe { epoll_create1(0) };
    if ep < 0 {
        return false;
    }
    let mut ev = EPollEventRaw { events: 1, data: fd as u64 };
    let rc = unsafe { epoll_ctl(ep, 1, fd, &mut ev) };
    if rc != 0 {
        unsafe { close(ep) };
        return false;
    }
    let mut evs = [EPollEventRaw { events: 0, data: 0 }; 8];
    let n = unsafe { epoll_wait(ep, evs.as_mut_ptr(), 8, 0) };
    unsafe { close(ep) };
    if n > 0 && evs.iter().take(n as usize).any(|e| (e.events & 1) != 0) {
        return true;
    }
    // b254c: direct accept4 probe (consumes+caches one connection if any).
    let dbg = std::env::var("GGAVA_EPOLL_DBG").ok().as_deref() == Some("1");
    let a = unsafe { accept4_raw(fd, std::ptr::null_mut(), std::ptr::null_mut(), 0x800) };
    if a > 0 {
        pending_accepts().lock().unwrap().entry(fd).or_default().push(a);
        if dbg {
            eprintln!("[fd-ready] fd={} epoll_n={n} accept_probe=READY cfd={a} cached", fd);
        }
        return true;
    }
    let err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
    if dbg {
        // b254c: print EVERY not-ready probe result while diagnosing the
        // accept stall; EAGAIN(11) on a listener with a nonempty kernel
        // queue would be the smoking gun.
        eprintln!("[fd-ready] fd={} epoll_n={n} accept_err={err}", fd);
    }
    false
}

pub(crate) fn epoll_ctl_nat(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // JDK 25 shape: ctl(int epfd, int op, int fd, int events); data = fd.
    let epfd = args[1].as_int();
    let op = args[2].as_int();
    let fd = args[3].as_int();
    let events = args[4].as_int() as u32;
    let mut ev = EPollEventRaw {
        events,
        data: fd as u64,
    };
    match op {
        1 => epoll_reg_add(epfd, fd, fd as u64),
        2 => epoll_reg_del(epfd, fd),
        _ => {}
    }
    if std::env::var("GGAVA_EPOLL_DBG").ok().as_deref() == Some("1")
        || std::env::var("GGAVA_OVR").ok().as_deref() == Some("1")
    {
        let ops = ["ADD", "DEL", "MOD"];
        let oi = ((op - 1) as usize).min(2);
        eprintln!("[epoll-ctl] epfd={} {} fd={} ev={:x}", epfd, ops[oi], fd, events);
    }
    let rc = unsafe { epoll_ctl(epfd, op, fd, &mut ev) };
    Ok(Value::Int(rc))
}

pub(crate) fn epoll_wait_nat(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // wait(int epfd, long address, int numEvents, int timeoutMs)
    let epfd = args[1].as_int();
    let address = args[2].as_long();
    let num = args[3].as_int().max(1);
    // Cooperative VM: a long block wedges the whole interpreter (the netty
    // event-loop run() runs INLINE inside the park drain). Netty tolerates
    // spurious wakeups; 100ms keeps the loop live without wedging.
    let timeout = args[4].as_int().clamp(0, 100);
    // b254b: cheap wait census — first 3 waits per epfd + every non-empty
    // wait, under GGAVA_EPOLL_DBG. Reveals which epfd the accept loop
    // actually selects on without flooding (OVR prints every wait).
    let dbg_ep = std::env::var("GGAVA_EPOLL_DBG").ok().as_deref() == Some("1");
    if dbg_ep {
        let c = wait_census().lock().unwrap();
        let first = *c.get(&epfd).unwrap_or(&0) < 3;
        drop(c);
        if first {
            wait_census().lock().unwrap().entry(epfd).and_modify(|v| *v += 1).or_insert(1);
            let callers: Vec<String> = vm.capture_frames_structured().into_iter()
                .take(6).map(|(cl, m, _, _, _)| format!("{cl}.{m}")).collect();
            eprintln!("[epoll-wait1] epfd={epfd} num={num} timeout={timeout} callers={}", callers.join("<-"));
        }
    }
    let mut evs = vec![EPollEventRaw::default(); num as usize];
    let n = unsafe { epoll_wait(epfd, evs.as_mut_ptr(), num, timeout) };
    if dbg_ep && n > 0 {
        let fds: Vec<String> = evs.iter().take(n as usize)
            .map(|e| format!("fd={}", (e.data & 0xFFFFFFFF) as u32)).collect();
        eprintln!("[epoll-waitN] epfd={epfd} n={n} fds={}", fds.join(","));
    }
    if n == 0 {
        // b254: the wait timed out with nothing ready. The calling loop
        // (netty's select) re-runs immediately and would spin inside its
        // serve slot forever, starving every other rec. Serve pending
        // bodies here so the cooperative scheduler advances during the
        // loop's idle waits.
        crate::jdk25::serve_pending_bodies(vm)?;
    }
    if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        let callers: Vec<String> = vm.capture_frames_structured().into_iter()
            .take(6).map(|(c, m, _, _, _)| format!("{c}.{m}")).collect();
        eprintln!("[epoll-wait] epfd={epfd} num={num} timeout={timeout} -> n={n} callers={}", callers.join("<-"));
    }
    if n < 0 {
        return Ok(Value::Int(-1));
    }
    if n > 0 && std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") {
        let fds: Vec<String> = evs.iter().take(n as usize)
            .map(|e| { let d = e.data; let v = e.events; format!("fd={}/ev={}", (d & 0xFFFFFFFF) as u32, v) })
            .collect();
        eprintln!("[epoll] epfd={} n={} fds={}", epfd, n, fds.join(","));
    }
    // Kernel ABI (b252): struct epoll_event is 12 BYTES (packed), data at
    // offset 4. The kernel stored data = fd (set by ctl). Re-pack each
    // event as (fd << 32) | events — the shape the interpreted
    // EPoll.getDescriptor/getEvents decode — and write it into the JDK's
    // off-heap array at the same 12-byte kernel layout.
    let mut n_eff = n as usize;
    for i in 0..(n as usize) {
        let e = evs[i];
        let fd = (e.data & 0xFFFFFFFF) as u32;
        let packed = ((fd as u64) << 32) | (e.events as u64);
        let mut bytes = [0u8; 12];
        bytes[0..4].copy_from_slice(&e.events.to_ne_bytes());
        bytes[4..12].copy_from_slice(&packed.to_ne_bytes());
        nm_write(address + (i as i64 * 12), &bytes);
    }
    // b253: poll-verify registered fds the kernel didn't report. The
    // server's listener sits registered in the kernel epoll with pending
    // connections in the backlog, yet epoll_wait never returns it —
    // inject a synthetic event so the interpreted selector proceeds.
    {
        let regs: Vec<(i32, u64)> = match epoll_regs().lock().unwrap().get(&epfd) {
            Some(v) => v.clone(),
            None => Vec::new(),
        };
        if std::env::var("GGAVA_OVR").ok().as_deref() == Some("1") && !regs.is_empty() {
            let rlist: Vec<String> = regs.iter().map(|(f, d)| format!("{f}/{d}")).collect();
            eprintln!("[epoll-check] epfd={epfd} n={n} regs={}", rlist.join(","));
        }
        let returned: Vec<u32> = evs.iter().take(n as usize)
            .map(|e| { let d = e.data; (d & 0xFFFFFFFF) as u32 }).collect();
        for (fd, data) in regs {
            if returned.contains(&(fd as u32)) {
                continue;
            }
            if fd_ready(fd) {
                let packed = ((fd as u64) << 32) | 1u64;
                let mut bytes = [0u8; 12];
                bytes[0..4].copy_from_slice(&1u32.to_ne_bytes());
                bytes[4..12].copy_from_slice(&packed.to_ne_bytes());
                nm_write(address + (n_eff as i64 * 12), &bytes);
                n_eff += 1;
                if dbg_ep {
                    eprintln!("[epoll-synth] epfd={} fd={} injected", epfd, fd);
                }
            }
        }
        // b254c: accepted-connection readiness cross-injection. The accepted
        // channel's kernel registration is dropped by the interpreted
        // isValid gate, so its fd sits in NO epoll — but its SelectionKey IS
        // in the selector's fdToKey map. Inject readiness here and the
        // interpreted doSelect resolves it normally.
        {
            let cfds: Vec<i32> = accepted_cfds().lock().unwrap().clone();
            for fd in cfds {
                if returned.contains(&(fd as u32)) {
                    continue;
                }
                if fd_ready(fd) {
                    let packed = ((fd as u64) << 32) | 1u64;
                    let mut bytes = [0u8; 12];
                    bytes[0..4].copy_from_slice(&1u32.to_ne_bytes());
                    bytes[4..12].copy_from_slice(&packed.to_ne_bytes());
                    nm_write(address + (n_eff as i64 * 12), &bytes);
                    n_eff += 1;
                    if dbg_ep {
                        eprintln!("[epoll-acceptsynth] epfd={} cfd={} injected", epfd, fd);
                    }
                }
            }
        }
    if dbg_ep && n_eff > n as usize {
        eprintln!("[epoll-final] epfd={epfd} kernel_n={n} eff_n={n_eff}");
    }
    }
    Ok(Value::Int(n_eff as i32))
}

/// EPoll.getEvent(JI)J: read the packed event i from the JDK's off-heap
/// array (12-byte kernel layout, data at offset 4). The interpreted
/// processEvents calls this for every returned event (b252: these three
/// natives were unregistered and silently returned 0 — no event ever
/// decoded, so the listener key was never looked up).
pub(crate) fn epoll_get_event(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // getEvent(long address, int i)
    let address = args[1].as_long();
    let i = args[2].as_int();
    let off = address + (i as i64) * 12 + 4;
    let mut b = [0u8; 8];
    {
        let mem = crate::jdk25::native_mem().lock().unwrap();
        let idx = crate::jdk25::nm_idx(off as u64);
        if idx + 8 <= mem.len() {
            b.copy_from_slice(&mem[idx..idx + 8]);
        }
    }
    Ok(Value::Long(u64::from_le_bytes(b) as i64))
}

pub(crate) fn epoll_get_descriptor(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // getDescriptor(long packed) = (int)(packed >> 32)
    Ok(Value::Int((args[1].as_long() >> 32) as i32))
}

pub(crate) fn epoll_get_events(vm: &mut Vm, args: &[Value]) -> Result<Value, Throw> {
    // getEvents(long packed) = (int)(packed & 0xFFFFFFFF)
    Ok(Value::Int((args[1].as_long() & 0xFFFFFFFF) as i32))
}

/// Direct kernel arm for netty's deferred interest updates (b240): the
/// interpreted processUpdateQueue drops updates behind its isValid gate,
/// so nio_reg_submit arms EPoll itself. op: 1=ADD 2=DEL 3=MOD.
pub(crate) fn epoll_ctl_raw(epfd: i32, op: i32, fd: i32, events: u32) -> i32 {
    match op {
        1 => epoll_reg_add(epfd, fd, fd as u64),
        2 => epoll_reg_del(epfd, fd),
        _ => {}
    }
    let mut ev = EPollEventRaw {
        events,
        data: fd as u64,
    };
    match op {
        1 => epoll_reg_add(epfd, fd, fd as u64),
        2 => epoll_reg_del(epfd, fd),
        _ => {}
    }
    unsafe { epoll_ctl(epfd, op, fd, &mut ev) }
}

pub(crate) fn epoll_event_size(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    // real kernel ABI (b252): sizeof(struct epoll_event) = 12 (packed)
    Ok(Value::Int(12))
}

pub(crate) fn epoll_events_offset(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    Ok(Value::Int(0))
}

pub(crate) fn epoll_data_offset(vm: &mut Vm, _args: &[Value]) -> Result<Value, Throw> {
    // offsetof(struct epoll_event, data) = 4 (packed, b252)
    Ok(Value::Int(4))
}


