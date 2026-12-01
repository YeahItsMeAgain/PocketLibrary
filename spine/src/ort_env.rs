//! ONNX Runtime allows a single process-global environment. All sessions share
//! this one, which also keeps the Android `libonnxruntime.so` loaded once.
//!
//! It also answers how many intra-op threads a session may start: that is a
//! property of the runtime, not of one model, and the alignment worker asks for
//! it here.

use ort::environment::Environment;
use std::sync::OnceLock;

pub fn shared() -> &'static Environment {
    static ENV: OnceLock<Environment> = OnceLock::new();
    ENV.get_or_init(|| {
        ort::init()
            .build()
            .expect("ONNX Runtime environment initialisation failed")
    })
}

/// The most encoder threads worth starting on a machine with `cores` cores.
///
/// The alignment worker runs in the kernel's idle class (`SCHED_IDLE`), and a
/// session's threads are created from it, so they only take a core the
/// interface is not using: the reason to stop short is the phone's big cores
/// and the heat they make, not latency. Measured on a six-core host over a
/// ten-minute window of real narration, with the host itself loaded (load
/// average 8-16, so wall time is pessimistic): one thread 441 s, two 214 s,
/// three 181 s, four 233 s. On a quieter host the paired 5:28 chapter measured
/// 0.76x realtime on one thread and 0.20x on three. Three is where this graph
/// stopped paying; leaving two cores aside keeps the interface and the player
/// out of the queue.
pub fn encoder_threads_for(cores: usize) -> usize {
    cores.saturating_sub(2).clamp(1, 3)
}

/// [`encoder_threads_for`] for the machine this is running on.
pub fn encoder_threads() -> usize {
    encoder_threads_for(
        std::thread::available_parallelism()
            .map(|cores| cores.get())
            .unwrap_or(1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_encoder_uses_spare_cores_but_never_all_of_them() {
        // A phone that reports eight cores gets three encoder threads; a
        // two-core machine still gets one rather than none.
        assert_eq!(encoder_threads_for(1), 1);
        assert_eq!(encoder_threads_for(2), 1);
        assert_eq!(encoder_threads_for(4), 2);
        assert_eq!(encoder_threads_for(6), 3);
        assert_eq!(encoder_threads_for(8), 3);
        assert_eq!(encoder_threads_for(16), 3);
        assert!(encoder_threads() >= 1);
    }
}
