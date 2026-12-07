use nada_dsp::LoadedImpulse;
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::{
    AVRT_PRIORITY_HIGH, AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW,
    AvSetMmThreadPriority,
};
use windows::core::w;

/// Pre-compiled heavy DSP assets (WAV/preset convolution IR, custom HRIR, Linear-Phase FIR)
/// built completely off the real-time audio threads by `"nada-asset-loader"` and shared via `Arc`.
#[derive(Clone, Default)]
pub struct PreparedDeviceAssets {
    pub conv_key: Option<String>,
    pub conv_ir: Option<Arc<LoadedImpulse>>,
    pub hrtf_path: Option<String>,
    pub hrtf_ir: Option<Arc<LoadedImpulse>>,
    pub fir_ir: Option<Arc<LoadedImpulse>>,
}

/// Revision-gated shared slot (`ENG-H1`): real-time audio threads read only a single `AtomicU64`
/// in steady state (ZERO mutex locking, ZERO cloning, ZERO filter redesign). Only when `rev`
/// advances does the RT thread `try_lock` and bump the cheap 8-byte `Arc` refcount.
pub struct VersionedSlot<T> {
    rev: AtomicU64,
    data: Mutex<Arc<T>>,
}

impl<T> VersionedSlot<T> {
    pub fn new(initial: T) -> Self {
        Self {
            rev: AtomicU64::new(1),
            data: Mutex::new(Arc::new(initial)),
        }
    }

    pub fn from_arc(initial: Arc<T>) -> Self {
        Self {
            rev: AtomicU64::new(1),
            data: Mutex::new(initial),
        }
    }

    #[inline]
    pub fn current_rev(&self) -> u64 {
        self.rev.load(Ordering::Acquire)
    }

    pub fn publish_arc(&self, value: Arc<T>) -> u64 {
        *self.data.lock() = value;
        self.rev.fetch_add(1, Ordering::Release).wrapping_add(1)
    }

    pub fn publish(&self, value: T) -> u64 {
        self.publish_arc(Arc::new(value))
    }

    pub fn publish_if_changed(&self, value: &T) -> bool
    where
        T: PartialEq + Clone,
    {
        let mut guard = self.data.lock();
        if **guard == *value {
            return false;
        }
        *guard = Arc::new(value.clone());
        drop(guard);
        self.rev.fetch_add(1, Ordering::Release);
        true
    }

    /// Lock-free steady-state check for real-time audio threads.
    #[inline]
    pub fn get_if_newer(&self, local_rev: &mut u64) -> Option<Arc<T>> {
        let cur = self.rev.load(Ordering::Acquire);
        if cur == *local_rev {
            return None;
        }
        if let Some(guard) = self.data.try_lock() {
            *local_rev = cur;
            Some(Arc::clone(&*guard))
        } else {
            None
        }
    }

    pub fn snapshot(&self) -> Arc<T> {
        Arc::clone(&*self.data.lock())
    }
}

/// RAII Windows MMCSS `"Pro Audio"` real-time thread priority guard (`ENG-M6`).
/// Elevates audio pump, capture, render, and mic threads for glitch-free scheduling under gaming load,
/// automatically reverting on thread exit.
pub struct RtAudioThreadGuard {
    mmcss_handle: Option<HANDLE>,
}

impl RtAudioThreadGuard {
    pub fn enter_pro_audio() -> Self {
        let mut task_index = 0u32;
        let handle = unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task_index).ok() };
        if let Some(h) = handle {
            unsafe {
                let _ = AvSetMmThreadPriority(h, AVRT_PRIORITY_HIGH);
            }
        }
        Self {
            mmcss_handle: handle,
        }
    }
}

impl Drop for RtAudioThreadGuard {
    fn drop(&mut self) {
        if let Some(h) = self.mmcss_handle.take() {
            unsafe {
                let _ = AvRevertMmThreadCharacteristics(h);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versioned_slot_returns_none_when_unchanged_and_updates_on_publish() {
        let slot = VersionedSlot::new(42u32);
        let mut local_rev = 0u64;

        let first = slot.get_if_newer(&mut local_rev).expect("initial fetch");
        assert_eq!(*first, 42);
        assert_eq!(local_rev, 1);

        // Steady-state ticks: returns None without locking
        assert!(slot.get_if_newer(&mut local_rev).is_none());

        // Publishing identical value does not bump rev
        assert!(!slot.publish_if_changed(&42));
        assert!(slot.get_if_newer(&mut local_rev).is_none());

        // Publishing new value bumps rev and yields updated Arc
        assert!(slot.publish_if_changed(&99));
        let second = slot.get_if_newer(&mut local_rev).expect("updated fetch");
        assert_eq!(*second, 99);
        assert!(slot.get_if_newer(&mut local_rev).is_none());
    }
}
