//! Let alignment yield to the interface.
//!
//! Alignment is minutes of continuous inference on a phone. Running it at the
//! same class as the webview makes taps, page turns and scrolling stutter while
//! a window transcribes, which is exactly what a listener notices. `SCHED_IDLE`
//! is the kernel's answer: the thread only runs when nothing else wants that
//! CPU, so a busy interface keeps its cores and an idle phone still gets the
//! whole machine. The session's ONNX threads are created after this call and
//! inherit the class, so the whole encoder takes part.
//!
//! The class belongs to the *thread*, and Tauri's blocking pool hands the same
//! thread other work afterwards. `restore` puts it back to `SCHED_OTHER` before
//! the worker returns, so no unrelated command inherits idle priority.

#[cfg(any(target_os = "android", target_os = "linux"))]
const SCHED_IDLE_CLASS: libc::c_int = 5;
/// `SCHED_OTHER`, the kernel's default class. Older libc bindings omit the
/// constant for Android, and the value is fixed for Linux.
#[cfg(any(target_os = "android", target_os = "linux"))]
const SCHED_OTHER_CLASS: libc::c_int = 0;

/// Put the calling thread in the idle class. Returns false where unsupported.
#[cfg(any(target_os = "android", target_os = "linux"))]
pub fn idle_this_thread() -> bool {
    let param = libc::sched_param { sched_priority: 0 };
    // SAFETY: pid 0 means the calling thread; the parameter block outlives the
    // call and `SCHED_IDLE` requires priority 0.
    unsafe { libc::sched_setscheduler(0, SCHED_IDLE_CLASS, &param) == 0 }
}

/// Put the calling thread back in the default class. Returns false if it would
/// not change.
#[cfg(any(target_os = "android", target_os = "linux"))]
pub fn restore_this_thread() -> bool {
    let param = libc::sched_param { sched_priority: 0 };
    // SAFETY: as above; `SCHED_OTHER` is the kernel's default class.
    unsafe { libc::sched_setscheduler(0, SCHED_OTHER_CLASS, &param) == 0 }
}

/// Put the calling thread's storage traffic in the idle class.
///
/// `SCHED_IDLE` covers only the CPU. A background copy through a document
/// provider queues its reads and writes at the ordinary class, so the
/// filesystem still serves it before the player's next chunk. `IOPRIO_CLASS_IDLE`
/// — best effort, `ioprio_set` needs no privilege for a lower class — makes the
/// kernel hand those bytes over only when nothing else is waiting for the
/// device. Returns false where the call is unsupported or refused.
#[cfg(target_os = "android")]
pub fn idle_io() -> bool {
    /// `IOPRIO_WHO_PROCESS`: the id names a thread, here the caller.
    const WHO_PROCESS: libc::c_int = 1;
    /// `IOPRIO_CLASS_IDLE`, shifted into the class bits of the priority word.
    const CLASS_IDLE: libc::c_int = 3 << 13;
    // SAFETY: `ioprio_set` takes three integers and touches no memory.
    unsafe { libc::syscall(libc::SYS_ioprio_set, WHO_PROCESS, 0, CLASS_IDLE) == 0 }
}

#[cfg(not(target_os = "android"))]
pub fn idle_io() -> bool {
    false
}

#[cfg(not(any(target_os = "android", target_os = "linux")))]
pub fn idle_this_thread() -> bool {
    false
}

#[cfg(not(any(target_os = "android", target_os = "linux")))]
pub fn restore_this_thread() -> bool {
    false
}

/// Free memory the kernel says is available, when the platform exposes it.
///
/// Alignment keeps a quantised model and a ten-minute clip of samples in this
/// process; asking first is how it declines instead of being killed.
#[cfg(target_os = "android")]
pub fn available_memory_bytes() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("MemAvailable:") else {
            continue;
        };
        let kb = rest.split_whitespace().next()?.parse::<u64>().ok()?;
        return Some(kb.saturating_mul(1024));
    }
    None
}

#[cfg(not(target_os = "android"))]
pub fn available_memory_bytes() -> Option<u64> {
    None
}
