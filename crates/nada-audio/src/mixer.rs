use std::collections::{HashMap, HashSet};

pub const APP_PREROLL_FRAMES: usize = 1200; // 25.0 ms (2.5 WASAPI 10ms packets)
pub const APP_MAX_BUFFER_FRAMES: usize = 3360; // 70.0 ms latency ceiling
pub const APP_TRIM_TARGET_FRAMES: usize = 1440; // 30.0 ms post-trim cushion
pub const APP_FADE_FRAMES: usize = 192; // 4.0 ms click-free startup/crossfade ramp
pub const APP_REPRIME_EMPTY_FRAMES: usize = 1200; // 25.0 ms empty -> mark unprimed

#[derive(Debug, Clone)]
pub struct AppMixStreamState {
    pub primed: bool,
    pub fade_in_pos: usize,
    pub empty_frames: usize,
    pub last_l: f32,
    pub last_r: f32,
    /// Pre-allocated crossfade tail used when trimming clock drift (`ENG-M5`: zero 4 ms volume dip!)
    pub xfade_pos: usize,
    pub xfade_len: usize,
    pub xfade_old_l: [f32; APP_FADE_FRAMES],
    pub xfade_old_r: [f32; APP_FADE_FRAMES],
}

impl Default for AppMixStreamState {
    fn default() -> Self {
        Self {
            primed: false,
            fade_in_pos: APP_FADE_FRAMES,
            empty_frames: 0,
            last_l: 0.0,
            last_r: 0.0,
            xfade_pos: 0,
            xfade_len: 0,
            xfade_old_l: [0.0; APP_FADE_FRAMES],
            xfade_old_r: [0.0; APP_FADE_FRAMES],
        }
    }
}

/// Drain exact wall-clock frames from a per-app `rtrb::Consumer<f32>` into the master preview
/// and per-device mix buffers with pre-roll jitter buffering, crossfaded drift trimming (`ENG-M5`),
/// and zero steady-state heap allocations (`ENG-H2`).
#[allow(clippy::too_many_arguments)]
pub fn drain_app_into_mix(
    st: &mut AppMixStreamState,
    consumer: &mut rtrb::Consumer<f32>,
    mix_frames: usize,
    muted_by_solo: bool,
    pre_buf: &mut [f32],
    post_buf: &mut [f32],
    targets: &[String],
    device_mix_buffers: &mut HashMap<String, Vec<f32>>,
    active_output_devs: &mut HashSet<String>,
) -> bool {
    let mix_samples = mix_frames * 2;
    let mut avail_frames = consumer.slots() / 2;

    if avail_frames > APP_MAX_BUFFER_FRAMES {
        // Capture current head samples BEFORE trimming excess frames so we smoothly crossfade
        // old -> post-trim audio over 4 ms instead of dropping to 0.0 (`ENG-M5`)!
        let excess_frames = avail_frames - APP_TRIM_TARGET_FRAMES;
        let xfade_frames = APP_FADE_FRAMES.min(excess_frames);
        for i in 0..xfade_frames {
            st.xfade_old_l[i] = consumer.pop().unwrap_or(0.0);
            st.xfade_old_r[i] = consumer.pop().unwrap_or(0.0);
        }
        let rem_drop = excess_frames.saturating_sub(xfade_frames) * 2;
        for _ in 0..rem_drop {
            let _ = consumer.pop();
        }
        st.xfade_pos = 0;
        st.xfade_len = xfade_frames;
        avail_frames = consumer.slots() / 2;
    }

    if !st.primed {
        if avail_frames < APP_PREROLL_FRAMES {
            return false;
        }
        st.primed = true;
        st.fade_in_pos = 0;
        st.empty_frames = 0;
        st.xfade_len = 0;
        st.xfade_pos = 0;
    }

    let take_frames = avail_frames.min(mix_frames);
    if muted_by_solo {
        for _ in 0..(take_frames * 2) {
            let _ = consumer.pop();
        }
        if take_frames == mix_frames {
            st.empty_frames = 0;
        } else {
            st.empty_frames = st.empty_frames.saturating_add(mix_frames - take_frames);
            if st.empty_frames >= APP_REPRIME_EMPTY_FRAMES {
                st.primed = false;
                st.last_l = 0.0;
                st.last_r = 0.0;
            }
        }
        return false;
    }

    // Zero-allocation steady-state target setup (`ENG-H2`: only clone String when unseen!)
    for t in targets {
        if !active_output_devs.contains(t.as_str()) {
            active_output_devs.insert(t.clone());
        }
        if let Some(entry) = device_mix_buffers.get_mut(t.as_str()) {
            if entry.len() < mix_samples {
                entry.resize(mix_samples, 0.0);
            }
        } else {
            device_mix_buffers.insert(t.clone(), vec![0.0; mix_samples.max(4096 * 2)]);
        }
    }

    for f in 0..take_frames {
        let mut l = consumer.pop().unwrap_or(0.0);
        let mut r = consumer.pop().unwrap_or(0.0);

        if st.xfade_pos < st.xfade_len {
            let t = (st.xfade_pos + 1) as f32 / (st.xfade_len + 1) as f32;
            let old_l = st.xfade_old_l[st.xfade_pos];
            let old_r = st.xfade_old_r[st.xfade_pos];
            l = old_l * (1.0 - t) + l * t;
            r = old_r * (1.0 - t) + r * t;
            st.xfade_pos += 1;
        } else if st.fade_in_pos < APP_FADE_FRAMES {
            let g = st.fade_in_pos as f32 / APP_FADE_FRAMES as f32;
            l *= g;
            r *= g;
            st.fade_in_pos += 1;
        }

        st.last_l = l;
        st.last_r = r;
        let idx = f * 2;
        pre_buf[idx] += l;
        pre_buf[idx + 1] += r;
        post_buf[idx] += l;
        post_buf[idx + 1] += r;
        for t in targets {
            if let Some(entry) = device_mix_buffers.get_mut(t.as_str()) {
                entry[idx] += l;
                entry[idx + 1] += r;
            }
        }
    }

    if take_frames == mix_frames {
        st.empty_frames = 0;
    } else {
        for f in take_frames..mix_frames {
            st.last_l *= 0.95;
            st.last_r *= 0.95;
            let idx = f * 2;
            pre_buf[idx] += st.last_l;
            pre_buf[idx + 1] += st.last_r;
            post_buf[idx] += st.last_l;
            post_buf[idx + 1] += st.last_r;
            for t in targets {
                if let Some(entry) = device_mix_buffers.get_mut(t.as_str()) {
                    entry[idx] += st.last_l;
                    entry[idx + 1] += st.last_r;
                }
            }
        }
        st.empty_frames = st.empty_frames.saturating_add(mix_frames - take_frames);
        if st.empty_frames >= APP_REPRIME_EMPTY_FRAMES {
            st.primed = false;
            st.last_l = 0.0;
            st.last_r = 0.0;
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use rtrb::RingBuffer;

    #[test]
    fn multi_app_wallclock_mixer_eliminates_staggered_packet_dropouts() {
        let (mut p1, mut c1) = RingBuffer::<f32>::new(48_000 * 2);
        let (mut p2, mut c2) = RingBuffer::<f32>::new(48_000 * 2);
        let (_p3, mut c3) = RingBuffer::<f32>::new(48_000 * 2);

        let mut st1 = AppMixStreamState::default();
        let mut st2 = AppMixStreamState::default();
        let mut st3 = AppMixStreamState::default();

        let targets = vec!["bt_edifier".to_string()];
        let mut dev_bufs: HashMap<String, Vec<f32>> = HashMap::new();
        let mut active_devs: HashSet<String> = HashSet::new();
        let mut pre = vec![0.0f32; 512 * 2];
        let mut post = vec![0.0f32; 512 * 2];

        let mut out_left: Vec<f32> = Vec::new();
        let mut sine_clock: usize = 0;
        let mut acc1_ms: f64 = 0.0;
        let mut acc2_ms: f64 = 4.0;

        for _tick in 0..200 {
            acc1_ms += 3.0;
            while acc1_ms >= 10.0 {
                acc1_ms -= 10.0;
                for _ in 0..480 {
                    let s = (std::f32::consts::TAU * 1000.0 * sine_clock as f32 / 48_000.0).sin()
                        * 0.5;
                    sine_clock += 1;
                    let _ = p1.push(s);
                    let _ = p1.push(s);
                }
            }

            acc2_ms += 3.0;
            while acc2_ms >= 10.0 {
                acc2_ms -= 10.0;
                for _ in 0..(480 * 2) {
                    let _ = p2.push(0.0);
                }
            }

            let mix_frames = 144usize;
            let mix_samples = mix_frames * 2;
            pre[..mix_samples].fill(0.0);
            post[..mix_samples].fill(0.0);
            for b in dev_bufs.values_mut() {
                b[..mix_samples].fill(0.0);
            }
            active_devs.clear();

            let m1 = drain_app_into_mix(
                &mut st1,
                &mut c1,
                mix_frames,
                false,
                &mut pre[..mix_samples],
                &mut post[..mix_samples],
                &targets,
                &mut dev_bufs,
                &mut active_devs,
            );
            let m2 = drain_app_into_mix(
                &mut st2,
                &mut c2,
                mix_frames,
                false,
                &mut pre[..mix_samples],
                &mut post[..mix_samples],
                &targets,
                &mut dev_bufs,
                &mut active_devs,
            );
            let m3 = drain_app_into_mix(
                &mut st3,
                &mut c3,
                mix_frames,
                false,
                &mut pre[..mix_samples],
                &mut post[..mix_samples],
                &targets,
                &mut dev_bufs,
                &mut active_devs,
            );

            if (m1 || m2 || m3) && active_devs.contains("bt_edifier") {
                let mix = &dev_bufs["bt_edifier"][..mix_samples];
                for f in 0..mix_frames {
                    out_left.push(mix[f * 2]);
                }
            }
        }

        assert!(out_left.len() <= 200 * 144 && out_left.len() >= 180 * 144);
        let steady = &out_left[1000..];
        for (idx, chunk) in steady.as_chunks::<144>().0.iter().enumerate() {
            let peak = chunk.iter().fold(0.0f32, |m, &v| m.max(v.abs()));
            assert!(
                peak > 0.45,
                "Dropout hole detected at steady chunk #{idx}: peak={peak}"
            );
        }
    }

    #[test]
    fn mixer_trim_crossfades_without_zero_dip_and_handles_solo_and_reprime() {
        let (mut prod, mut cons) = RingBuffer::<f32>::new(48_000 * 2);
        let mut st = AppMixStreamState::default();
        let targets = vec!["dac".to_string()];
        let mut dev_bufs = HashMap::new();
        let mut active_devs = HashSet::new();
        let mut pre = vec![0.0f32; 512 * 2];
        let mut post = vec![0.0f32; 512 * 2];

        // Overfill beyond APP_MAX_BUFFER_FRAMES with constant DC 0.6 -> crossfaded trim must stay at ~0.6 (never dip to 0!)
        st.primed = true;
        st.fade_in_pos = APP_FADE_FRAMES;
        for _ in 0..((APP_MAX_BUFFER_FRAMES + 400) * 2) {
            let _ = prod.push(0.6);
        }
        let mixed = drain_app_into_mix(
            &mut st,
            &mut cons,
            256,
            false,
            &mut pre[..512],
            &mut post[..512],
            &targets,
            &mut dev_bufs,
            &mut active_devs,
        );
        assert!(mixed);
        for &s in &dev_bufs["dac"][..512] {
            assert!(
                (s - 0.6).abs() < 0.02,
                "Crossfaded trim must not dip volume to zero, got {s}"
            );
        }

        // Solo mute drains frames without mixing output
        pre.fill(0.0);
        post.fill(0.0);
        dev_bufs.get_mut("dac").unwrap().fill(0.0);
        active_devs.clear();
        let solo_mixed = drain_app_into_mix(
            &mut st,
            &mut cons,
            256,
            true,
            &mut pre[..512],
            &mut post[..512],
            &targets,
            &mut dev_bufs,
            &mut active_devs,
        );
        assert!(!solo_mixed);
        assert!(active_devs.is_empty());

        // Drain empty until APP_REPRIME_EMPTY_FRAMES -> stream unprimes cleanly
        while cons.pop().is_ok() {}
        for _ in 0..10 {
            let _ = drain_app_into_mix(
                &mut st,
                &mut cons,
                256,
                false,
                &mut pre[..512],
                &mut post[..512],
                &targets,
                &mut dev_bufs,
                &mut active_devs,
            );
        }
        assert!(!st.primed, "stream should unprime after extended silence");
    }
}
