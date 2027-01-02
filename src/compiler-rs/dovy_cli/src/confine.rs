// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The operating system's confinement of `dovy script-worker` (31.5,
//! `Isolation.Process`): once the worker has its folder, it gives up what a
//! script never needs, so that a bug in the checker or the interpreter
//! cannot reach the machine either. On Linux, a seccomp filter refuses
//! starting programs, sockets, tracing, mounts, namespaces, kernel modules
//! and the like, and Landlock (where the kernel has it) lets the worker
//! write only inside its own folder. On macOS, the sandbox denies the
//! network, starting programs and writing outside the folder. Elsewhere,
//! nothing is confined. Each part is best effort: what the kernel lacks is
//! reported, not fatal.

use std::path::PathBuf;

/// What the confinement achieved, for the worker's `confinement` answer.
#[derive(Default, Debug, Clone)]
pub struct Confined {
    pub seccomp: bool,
    pub landlock: bool,
    pub sandbox: bool,
}

#[cfg(target_os = "linux")]
pub fn confine(folders: &[PathBuf]) -> Confined {
    let mut c = Confined::default();
    // SAFETY: plain system calls on this thread's own process state.
    unsafe {
        if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
            return c;
        }
    }
    c.landlock = landlock(folders);
    c.seccomp = seccomp();
    c
}

#[cfg(target_os = "linux")]
fn seccomp() -> bool {
    // The system calls refused, with EPERM.
    let refused: &[libc::c_long] = &[
        libc::SYS_execve,
        libc::SYS_execveat,
        libc::SYS_socket,
        libc::SYS_connect,
        libc::SYS_bind,
        libc::SYS_listen,
        libc::SYS_accept,
        libc::SYS_accept4,
        libc::SYS_ptrace,
        libc::SYS_process_vm_readv,
        libc::SYS_process_vm_writev,
        libc::SYS_mount,
        libc::SYS_umount2,
        libc::SYS_pivot_root,
        libc::SYS_chroot,
        libc::SYS_unshare,
        libc::SYS_setns,
        libc::SYS_bpf,
        libc::SYS_perf_event_open,
        libc::SYS_init_module,
        libc::SYS_finit_module,
        libc::SYS_delete_module,
        libc::SYS_kexec_load,
        libc::SYS_reboot,
        libc::SYS_swapon,
        libc::SYS_swapoff,
        libc::SYS_keyctl,
        libc::SYS_add_key,
        libc::SYS_request_key,
        // Arm has neither: its C library forks with `clone`.
        #[cfg(target_arch = "x86_64")]
        libc::SYS_fork,
        #[cfg(target_arch = "x86_64")]
        libc::SYS_vfork,
    ];
    let arch: u32 = if cfg!(target_arch = "x86_64") {
        0xC000_003E // AUDIT_ARCH_X86_64
    } else if cfg!(target_arch = "aarch64") {
        0xC000_00B7 // AUDIT_ARCH_AARCH64
    } else {
        return false;
    };
    const LD_W_ABS: u16 = 0x20;
    const JEQ_K: u16 = 0x15;
    const RET_K: u16 = 0x06;
    const ALLOW: u32 = 0x7FFF_0000;
    const KILL: u32 = 0x8000_0000; // SECCOMP_RET_KILL_PROCESS
    let errno = 0x0005_0000 | libc::EPERM as u32;
    let stmt = |code: u16, k: u32| libc::sock_filter { code, jt: 0, jf: 0, k };
    let jump = |k: u32, jt: u8, jf: u8| libc::sock_filter { code: JEQ_K, jt, jf, k };
    // The architecture (offset 4 of seccomp_data), then the number (offset 0).
    let mut prog = vec![stmt(LD_W_ABS, 4), jump(arch, 1, 0), stmt(RET_K, KILL), stmt(LD_W_ABS, 0)];
    for nr in refused {
        prog.push(jump(*nr as u32, 0, 1));
        prog.push(stmt(RET_K, errno));
    }
    prog.push(stmt(RET_K, ALLOW));
    let fprog = libc::sock_fprog { len: prog.len() as u16, filter: prog.as_mut_ptr() };
    // SAFETY: the filter lives until the call returns; the kernel copies it.
    // TSYNC applies it to every thread of the worker.
    unsafe {
        libc::syscall(
            libc::SYS_seccomp,
            1 as libc::c_ulong, // SECCOMP_SET_MODE_FILTER
            1 as libc::c_ulong, // SECCOMP_FILTER_FLAG_TSYNC
            &fprog as *const libc::sock_fprog,
        ) == 0
    }
}

/// Landlock, ABI 1: read anywhere, write only beneath `folder`.
#[cfg(target_os = "linux")]
fn landlock(folders: &[PathBuf]) -> bool {
    use std::os::unix::ffi::OsStrExt;
    const EXECUTE: u64 = 1;
    const WRITE_FILE: u64 = 1 << 1;
    const READ_FILE: u64 = 1 << 2;
    const READ_DIR: u64 = 1 << 3;
    const REMOVE_DIR: u64 = 1 << 4;
    const REMOVE_FILE: u64 = 1 << 5;
    const MAKE_CHAR: u64 = 1 << 6;
    const MAKE_DIR: u64 = 1 << 7;
    const MAKE_REG: u64 = 1 << 8;
    const MAKE_SOCK: u64 = 1 << 9;
    const MAKE_FIFO: u64 = 1 << 10;
    const MAKE_BLOCK: u64 = 1 << 11;
    const MAKE_SYM: u64 = 1 << 12;
    const ALL: u64 = (1 << 13) - 1;
    const SYS_CREATE: libc::c_long = 444;
    const SYS_ADD_RULE: libc::c_long = 445;
    const SYS_RESTRICT: libc::c_long = 446;
    #[repr(C)]
    struct Ruleset {
        handled_access_fs: u64,
    }
    #[repr(C, packed)]
    struct PathBeneath {
        allowed_access: u64,
        parent_fd: i32,
    }
    let ruleset = Ruleset { handled_access_fs: ALL };
    // SAFETY: Landlock's own system calls, with structures of its layout;
    // every descriptor opened here is closed here.
    unsafe {
        let fd = libc::syscall(SYS_CREATE, &ruleset as *const Ruleset, std::mem::size_of::<Ruleset>(), 0u32);
        if fd < 0 {
            return false;
        }
        let fd = fd as i32;
        let add = |path: &[u8], access: u64| -> bool {
            let mut p = path.to_vec();
            p.push(0);
            let dir = libc::open(p.as_ptr().cast(), libc::O_PATH | libc::O_CLOEXEC);
            if dir < 0 {
                return false;
            }
            let rule = PathBeneath { allowed_access: access, parent_fd: dir };
            let ok = libc::syscall(SYS_ADD_RULE, fd, 1u32, &rule as *const PathBeneath, 0u32) == 0;
            libc::close(dir);
            ok
        };
        let read = READ_FILE | READ_DIR;
        let write = WRITE_FILE | REMOVE_DIR | REMOVE_FILE | MAKE_DIR | MAKE_REG | MAKE_SYM;
        let ok = add(b"/", read)
            && folders.iter().all(|f| add(f.as_os_str().as_bytes(), read | write))
            // `/dev/null` and the like stay writable.
            && add(b"/dev", read | WRITE_FILE);
        let _ = (EXECUTE, MAKE_CHAR, MAKE_SOCK, MAKE_FIFO, MAKE_BLOCK);
        let done = ok && libc::syscall(SYS_RESTRICT, fd, 0u32) == 0;
        libc::close(fd);
        done
    }
}

#[cfg(target_os = "macos")]
pub fn confine(folders: &[PathBuf]) -> Confined {
    unsafe extern "C" {
        fn sandbox_init(profile: *const libc::c_char, flags: u64, errorbuf: *mut *mut libc::c_char) -> libc::c_int;
    }
    let quoted: Vec<String> = folders
        .iter()
        .map(|f| {
            let dir = f.canonicalize().unwrap_or_else(|_| f.to_path_buf());
            format!("(subpath \"{}\")", dir.display().to_string().replace('\\', "\\\\").replace('"', "\\\""))
        })
        .collect();
    let quoted = quoted.join(" ");
    let profile = format!(
        "(version 1)(allow default)(deny network*)(deny process-exec*)(deny process-fork)\
         (deny file-write* (require-not (require-any {quoted} (literal \"/dev/null\") (literal \"/dev/stdout\") (literal \"/dev/stderr\"))))"
    );
    let Ok(text) = std::ffi::CString::new(profile) else { return Confined::default() };
    let mut err: *mut libc::c_char = std::ptr::null_mut();
    // SAFETY: a profile string and an out-parameter, as sandbox(7) documents.
    let ok = unsafe { sandbox_init(text.as_ptr(), 0, &mut err) } == 0;
    Confined { sandbox: ok, ..Confined::default() }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn confine(_folders: &[PathBuf]) -> Confined {
    Confined::default()
}
