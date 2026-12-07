use crate::resampler_mixer::{AdaptiveStereoResampler, SmoothCrossfade};
use crate::system_volume::SharedSystemVolume;
use nada_core::{AppRule, AutoEqRealtimeConfig, DeviceProfile, MicChainConfig, ResamplerQuality};
use nada_dsp::{ChannelStripPipeline, DeviceMasterPipeline, MicProcessor, UnmaskingBus};
use parking_lot::Mutex;
use rtrb::{Consumer, Producer, RingBuffer};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use wasapi::{AudioClient, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};

pub const INTERNAL_SAMPLE_RATE: u32 = 48_000;
const RING_CAPACITY_SAMPLES: usize = 48_000 * 2; // 0.5 sec stereo safety ring

/// Handle to a running capture worker (either per-app process loopback or endpoint loopback).
pub struct CaptureStreamWorker {
    stop_flag: Arc<AtomicBool>,
    pub failed_flag: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
    pub consumer: Consumer<f32>,
    pub peak_bits: Arc<AtomicU32>,
    pub duck_bits: Arc<AtomicU32>,
    pub target_rule: Arc<Mutex<AppRule>>,
}

impl CaptureStreamWorker {
    /// Start an isolated per-process loopback tap (`AudioClient::new_application_loopback_client(root_pid, true)`).
    /// NOTE: `buffer_duration_hns: 0` is mandatory for Windows Process Loopback!
    pub fn spawn_process_loopback(
        root_pid: u32,
        rule: AppRule,
        unmasking_bus: Arc<UnmaskingBus>,
    ) -> Self {
        let (mut producer, consumer) = RingBuffer::<f32>::new(RING_CAPACITY_SAMPLES);
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);
        let failed_flag = Arc::new(AtomicBool::new(false));
        let failed_clone = Arc::clone(&failed_flag);
        let peak_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let peak_clone = Arc::clone(&peak_bits);
        let duck_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let duck_clone = Arc::clone(&duck_bits);
        let shared_rule = Arc::new(Mutex::new(rule.clone()));
        let rule_clone = Arc::clone(&shared_rule);

        let join = thread::Builder::new()
            .name(format!("nada-cap-pid-{root_pid}"))
            .spawn(move || {
                let _ = wasapi::initialize_mta();
                let mut pipeline =
                    ChannelStripPipeline::new(INTERNAL_SAMPLE_RATE as f32, rule, Some(unmasking_bus));
                let mut attempts = 0u32;
                while !stop_clone.load(Ordering::Relaxed) {
                    match run_process_loopback_loop(
                        root_pid,
                        &stop_clone,
                        &mut producer,
                        &mut pipeline,
                        &rule_clone,
                        &peak_clone,
                        &duck_clone,
                    ) {
                        Ok(()) => break,
                        Err(e) => {
                            attempts += 1;
                            log::debug!(
                                "Process loopback worker for PID {root_pid} attempt {attempts} ended: {e}"
                            );
                            if attempts >= 3 || stop_clone.load(Ordering::Relaxed) {
                                failed_clone.store(true, Ordering::Relaxed);
                                break;
                            }
                            thread::sleep(Duration::from_millis(120));
                        }
                    }
                }
            })
            .ok();

        Self {
            stop_flag,
            failed_flag,
            join,
            consumer,
            peak_bits,
            duck_bits,
            target_rule: shared_rule,
        }
    }

    /// Start a passive system endpoint loopback capture (used in safe `PassiveMonitor` mode
    /// or as fallback stream on a device).
    pub fn spawn_endpoint_loopback(device_id: Option<String>) -> Self {
        let (mut producer, consumer) = RingBuffer::<f32>::new(RING_CAPACITY_SAMPLES);
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);
        let failed_flag = Arc::new(AtomicBool::new(false));
        let failed_clone = Arc::clone(&failed_flag);
        let peak_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let peak_clone = Arc::clone(&peak_bits);
        let duck_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let shared_rule = Arc::new(Mutex::new(AppRule::new("system", "System Mix")));

        let join = thread::Builder::new()
            .name("nada-cap-endpoint".into())
            .spawn(move || {
                let _ = wasapi::initialize_mta();
                let mut attempts = 0u32;
                while !stop_clone.load(Ordering::Relaxed) {
                    match run_endpoint_loopback_loop(
                        device_id.as_deref(),
                        &stop_clone,
                        &mut producer,
                        &peak_clone,
                    ) {
                        Ok(()) => break,
                        Err(e) => {
                            attempts += 1;
                            log::debug!("Endpoint loopback worker attempt {attempts} ended: {e}");
                            if attempts >= 3 || stop_clone.load(Ordering::Relaxed) {
                                failed_clone.store(true, Ordering::Relaxed);
                                break;
                            }
                            thread::sleep(Duration::from_millis(120));
                        }
                    }
                }
            })
            .ok();

        Self {
            stop_flag,
            failed_flag,
            join,
            consumer,
            peak_bits,
            duck_bits,
            target_rule: shared_rule,
        }
    }

    pub fn is_failed(&self) -> bool {
        self.failed_flag.load(Ordering::Relaxed)
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

impl Drop for CaptureStreamWorker {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_process_loopback_loop(
    root_pid: u32,
    stop: &AtomicBool,
    producer: &mut Producer<f32>,
    pipeline: &mut ChannelStripPipeline,
    shared_rule: &Mutex<AppRule>,
    peak_bits: &AtomicU32,
    duck_bits: &AtomicU32,
) -> Result<(), String> {
    let desired = WaveFormat::new(32, 32, SampleType::Float, INTERNAL_SAMPLE_RATE as usize, 2, None);
    let mut audio_client = AudioClient::new_application_loopback_client(root_pid, true)
        .map_err(|e| format!("new_application_loopback_client({root_pid}): {e}"))?;

    // CRITICAL: buffer_duration_hns MUST be 0 for Windows process loopback
    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: 0,
    };
    audio_client
        .initialize_client(&desired, Direction::Capture, mode, None)
        .map_err(|e| format!("initialize_client: {e}"))?;

    let h_event = audio_client
        .set_get_eventhandle()
        .map_err(|e| format!("set_get_eventhandle: {e}"))?;
    let capture_client = audio_client
        .get_audiocaptureclient()
        .map_err(|e| format!("get_audiocaptureclient: {e}"))?;

    audio_client
        .start_stream()
        .map_err(|e| format!("start_stream: {e}"))?;

    let mut raw_deque: VecDeque<u8> = VecDeque::with_capacity(480 * 8 * 8);
    let mut f32_buf: Vec<f32> = Vec::with_capacity(4096);

    while !stop.load(Ordering::Relaxed) {
        // Non-blocking try_lock to pick up rule updates without ever blocking audio thread
        if let Some(guard) = shared_rule.try_lock() {
            pipeline.update_rule(guard.clone());
        }

        // Drain ALL queued WASAPI packets per wakeup (prevents Bluetooth burst lag/accumulation)
        loop {
            match capture_client.get_next_packet_size() {
                Ok(Some(frames)) if frames > 0 => {
                    capture_client
                        .read_from_device_to_deque(&mut raw_deque)
                        .map_err(|e| format!("read_from_device: {e}"))?;
                }
                Ok(_) => break,
                Err(e) => return Err(format!("get_next_packet_size: {e}")),
            }
        }

        let avail_floats = raw_deque.len() / 4;
        let even_floats = avail_floats & !1; // stereo pairs
        if even_floats > 0 {
            f32_buf.clear();
            for _ in 0..even_floats {
                let b0 = raw_deque.pop_front().unwrap_or(0);
                let b1 = raw_deque.pop_front().unwrap_or(0);
                let b2 = raw_deque.pop_front().unwrap_or(0);
                let b3 = raw_deque.pop_front().unwrap_or(0);
                f32_buf.push(f32::from_le_bytes([b0, b1, b2, b3]));
            }
            pipeline.process_interleaved_stereo(&mut f32_buf);
            duck_bits.store(pipeline.max_unmask_duck_db().to_bits(), Ordering::Relaxed);

            let mut peak = 0.0f32;
            for &s in &f32_buf {
                peak = peak.max(s.abs());
                let _ = producer.push(s);
            }
            peak_bits.store(peak.to_bits(), Ordering::Relaxed);
        }

        let _ = h_event.wait_for_event(50);
    }

    let _ = audio_client.stop_stream();
    Ok(())
}

fn run_endpoint_loopback_loop(
    device_id: Option<&str>,
    stop: &AtomicBool,
    producer: &mut Producer<f32>,
    peak_bits: &AtomicU32,
) -> Result<(), String> {
    let enumerator = DeviceEnumerator::new().map_err(|e| format!("DeviceEnumerator: {e}"))?;
    let device = match device_id {
        Some(id) => enumerator
            .get_device(id)
            .map_err(|e| format!("get_device({id}): {e}"))?,
        None => enumerator
            .get_default_device(Direction::Render)
            .map_err(|e| format!("get_default_device: {e}"))?,
    };

    let mut audio_client = device
        .get_iaudioclient()
        .map_err(|e| format!("get_iaudioclient: {e}"))?;
    let desired = WaveFormat::new(32, 32, SampleType::Float, INTERNAL_SAMPLE_RATE as usize, 2, None);
    let (def_time, _min_time) = audio_client.get_device_period().unwrap_or((100_000, 100_000));
    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: def_time,
    };

    // Direction::Capture on a Render device automatically enables WASAPI Loopback!
    audio_client
        .initialize_client(&desired, Direction::Capture, mode, None)
        .map_err(|e| format!("initialize_client loopback: {e}"))?;

    let h_event = audio_client
        .set_get_eventhandle()
        .map_err(|e| format!("set_get_eventhandle: {e}"))?;
    let capture_client = audio_client
        .get_audiocaptureclient()
        .map_err(|e| format!("get_audiocaptureclient: {e}"))?;
    audio_client
        .start_stream()
        .map_err(|e| format!("start_stream: {e}"))?;

    let mut raw_deque: VecDeque<u8> = VecDeque::with_capacity(480 * 8 * 8);

    while !stop.load(Ordering::Relaxed) {
        loop {
            match capture_client.get_next_packet_size() {
                Ok(Some(frames)) if frames > 0 => {
                    capture_client
                        .read_from_device_to_deque(&mut raw_deque)
                        .map_err(|e| format!("read_from_device: {e}"))?;
                }
                Ok(_) => break,
                Err(e) => return Err(format!("get_next_packet_size: {e}")),
            }
        }
        let even_floats = (raw_deque.len() / 4) & !1;
        if even_floats > 0 {
            let mut peak = 0.0f32;
            for _ in 0..even_floats {
                let b0 = raw_deque.pop_front().unwrap_or(0);
                let b1 = raw_deque.pop_front().unwrap_or(0);
                let b2 = raw_deque.pop_front().unwrap_or(0);
                let b3 = raw_deque.pop_front().unwrap_or(0);
                let s = f32::from_le_bytes([b0, b1, b2, b3]);
                peak = peak.max(s.abs());
                let _ = producer.push(s);
            }
            peak_bits.store(peak.to_bits(), Ordering::Relaxed);
        }
        let _ = h_event.wait_for_event(50);
    }

    let _ = audio_client.stop_stream();
    Ok(())
}

/// Physical Hardware Output Render Worker: pulls mixed stereo audio via `rtrb`, applies
/// per-device `DeviceMasterPipeline` (Master EQ + Comfort + Delay Sync + Convolution + Limiter),
/// runs adaptive `rubato 5.1` clock-drift resampling + 40ms Raised-Cosine fade-in, and renders via WASAPI.
pub struct OutputRenderWorker {
    pub device_id: String,
    stop_flag: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
    pub producer: Producer<f32>,
    pub profile: Arc<Mutex<DeviceProfile>>,
    pub global_bypass: Arc<AtomicBool>,
    pub master_autoeq: Arc<Mutex<AutoEqRealtimeConfig>>,
    pub failed_flag: Arc<AtomicBool>,
    pub exclusive_active: Arc<AtomicBool>,
    pub requested_exclusive: bool,
    pub resampler_quality: ResamplerQuality,
    pub apply_sys_vol_in_dsp: Arc<AtomicBool>,
    pub endpoint_self_muted: Arc<AtomicBool>,
    pub live_lufs_bits: Arc<AtomicU32>,
    pub live_freeze: Arc<AtomicBool>,
    pub live_autoeq_gains: Arc<Mutex<[f32; nada_core::AUTOEQ_RT_BAND_COUNT]>>,
    pub learned_ref_db: Arc<Mutex<[f32; nada_core::AUTOEQ_RT_BAND_COUNT]>>,
}

impl OutputRenderWorker {
    pub fn spawn(
        device_id: String,
        profile: DeviceProfile,
        global_bypass: Arc<AtomicBool>,
        master_autoeq: Arc<Mutex<AutoEqRealtimeConfig>>,
        resampler_quality: ResamplerQuality,
        shared_sys_vol: Arc<SharedSystemVolume>,
    ) -> Self {
        let (producer, consumer) = RingBuffer::<f32>::new(RING_CAPACITY_SAMPLES);
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);
        let failed_flag = Arc::new(AtomicBool::new(false));
        let failed_clone = Arc::clone(&failed_flag);
        let exclusive_active = Arc::new(AtomicBool::new(false));
        let exclusive_clone = Arc::clone(&exclusive_active);
        let requested_exclusive = profile.exclusive_mode;
        let apply_sys_vol_in_dsp = Arc::new(AtomicBool::new(requested_exclusive));
        let apply_dsp_clone = Arc::clone(&apply_sys_vol_in_dsp);
        let endpoint_self_muted = Arc::new(AtomicBool::new(false));
        let self_muted_clone = Arc::clone(&endpoint_self_muted);
        let shared_profile = Arc::new(Mutex::new(profile.clone()));
        let prof_clone = Arc::clone(&shared_profile);
        let bypass_clone = Arc::clone(&global_bypass);
        let autoeq_clone = Arc::clone(&master_autoeq);
        let live_lufs_bits = Arc::new(AtomicU32::new((-70.0f32).to_bits()));
        let lufs_clone = Arc::clone(&live_lufs_bits);
        let live_freeze = Arc::new(AtomicBool::new(false));
        let freeze_clone = Arc::clone(&live_freeze);
        let live_autoeq_gains = Arc::new(Mutex::new([0.0f32; nada_core::AUTOEQ_RT_BAND_COUNT]));
        let gains_clone = Arc::clone(&live_autoeq_gains);
        let learned_ref_db = Arc::new(Mutex::new([0.0f32; nada_core::AUTOEQ_RT_BAND_COUNT]));
        let learned_clone = Arc::clone(&learned_ref_db);
        let dev_id_clone = device_id.clone();

        let join = thread::Builder::new()
            .name("nada-render-out".into())
            .spawn(move || {
                let _ = wasapi::initialize_mta();
                let mut master = DeviceMasterPipeline::new(INTERNAL_SAMPLE_RATE as f32, profile);
                if let Err(e) = run_render_loop(
                    &dev_id_clone,
                    &stop_clone,
                    consumer,
                    &mut master,
                    &prof_clone,
                    &bypass_clone,
                    &autoeq_clone,
                    &shared_sys_vol,
                    &apply_dsp_clone,
                    &self_muted_clone,
                    requested_exclusive,
                    resampler_quality,
                    &exclusive_clone,
                    &lufs_clone,
                    &freeze_clone,
                    &gains_clone,
                    &learned_clone,
                ) {
                    log::warn!("Render worker for {} stopped: {}", dev_id_clone, e);
                    failed_clone.store(true, Ordering::Relaxed);
                }
            })
            .ok();

        Self {
            device_id,
            stop_flag,
            join,
            producer,
            profile: shared_profile,
            global_bypass,
            master_autoeq,
            failed_flag,
            exclusive_active,
            requested_exclusive,
            resampler_quality,
            apply_sys_vol_in_dsp,
            endpoint_self_muted,
            live_lufs_bits,
            live_freeze,
            live_autoeq_gains,
            learned_ref_db,
        }
    }

    pub fn is_exclusive_active(&self) -> bool {
        self.exclusive_active.load(Ordering::Relaxed)
    }

    pub fn is_failed(&self) -> bool {
        self.failed_flag.load(Ordering::Relaxed)
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

impl Drop for OutputRenderWorker {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Debug, Clone, Copy)]
enum OutputSampleFormat {
    Float32,
    Int32Pcm,
    Int16Pcm,
}

#[allow(clippy::too_many_arguments)]
fn run_render_loop(
    device_id: &str,
    stop: &AtomicBool,
    mut consumer: Consumer<f32>,
    master: &mut DeviceMasterPipeline,
    shared_profile: &Mutex<DeviceProfile>,
    global_bypass: &AtomicBool,
    master_autoeq: &Mutex<AutoEqRealtimeConfig>,
    shared_sys_vol: &SharedSystemVolume,
    apply_sys_vol_in_dsp: &AtomicBool,
    endpoint_self_muted: &AtomicBool,
    requested_exclusive: bool,
    resampler_quality: ResamplerQuality,
    exclusive_active: &AtomicBool,
    live_lufs_bits: &AtomicU32,
    live_freeze: &AtomicBool,
    live_autoeq_gains: &Mutex<[f32; nada_core::AUTOEQ_RT_BAND_COUNT]>,
    learned_ref_db: &Mutex<[f32; nada_core::AUTOEQ_RT_BAND_COUNT]>,
) -> Result<(), String> {
    let enumerator = DeviceEnumerator::new().map_err(|e| format!("DeviceEnumerator: {e}"))?;
    let device = enumerator
        .get_device(device_id)
        .map_err(|e| format!("get_device({device_id}): {e}"))?;
    let mut audio_client = device
        .get_iaudioclient()
        .map_err(|e| format!("get_iaudioclient: {e}"))?;

    let (def_time, _min_time) = audio_client.get_device_period().unwrap_or((100_000, 100_000));
    let native_sr = audio_client
        .get_mixformat()
        .ok()
        .map(|wf| wf.get_samplespersec())
        .unwrap_or(INTERNAL_SAMPLE_RATE);

    let mut output_rate = INTERNAL_SAMPLE_RATE;
    let mut out_fmt = OutputSampleFormat::Float32;
    let mut bytes_per_frame = 8usize;
    let mut initialized_exclusive = false;

    // Try WASAPI Hardware Exclusive Mode if enabled (bypasses Windows Mixer & APOs)
    if requested_exclusive {
        let candidates = [
            (
                WaveFormat::new(32, 32, SampleType::Float, native_sr as usize, 2, None),
                OutputSampleFormat::Float32,
                8usize,
            ),
            (
                WaveFormat::new(32, 24, SampleType::Int, native_sr as usize, 2, None),
                OutputSampleFormat::Int32Pcm,
                8usize,
            ),
            (
                WaveFormat::new(32, 32, SampleType::Int, native_sr as usize, 2, None),
                OutputSampleFormat::Int32Pcm,
                8usize,
            ),
            (
                WaveFormat::new(16, 16, SampleType::Int, native_sr as usize, 2, None),
                OutputSampleFormat::Int16Pcm,
                4usize,
            ),
        ];

        for (cand_wf, cand_fmt, bpf) in candidates {
            if let Ok(supported) = audio_client.is_supported_exclusive_with_quirks(&cand_wf) {
                let excl_mode = StreamMode::EventsExclusive {
                    period_hns: def_time.max(30_000),
                };
                if audio_client
                    .initialize_client(&supported, Direction::Render, excl_mode, None)
                    .is_ok()
                {
                    output_rate = supported.get_samplespersec();
                    out_fmt = cand_fmt;
                    bytes_per_frame = bpf;
                    initialized_exclusive = true;
                    break;
                }
                // Recreate AudioClient after a failed initialize attempt
                if let Ok(fresh) = device.get_iaudioclient() {
                    audio_client = fresh;
                }
            }
        }
    }

    exclusive_active.store(initialized_exclusive, Ordering::Relaxed);
    apply_sys_vol_in_dsp.store(initialized_exclusive, Ordering::Relaxed);

    // Graceful fallback to Shared Mode if Exclusive wasn't requested or DAC rejected Exclusive lock
    if !initialized_exclusive {
        let desired = WaveFormat::new(32, 32, SampleType::Float, INTERNAL_SAMPLE_RATE as usize, 2, None);
        let mode = StreamMode::EventsShared {
            autoconvert: true,
            buffer_duration_hns: def_time,
        };
        audio_client
            .initialize_client(&desired, Direction::Render, mode, None)
            .map_err(|e| format!("initialize_client render: {e}"))?;
        output_rate = INTERNAL_SAMPLE_RATE;
        out_fmt = OutputSampleFormat::Float32;
        bytes_per_frame = 8;
    }

    let h_event = audio_client
        .set_get_eventhandle()
        .map_err(|e| format!("set_get_eventhandle: {e}"))?;
    let render_client = audio_client
        .get_audiorenderclient()
        .map_err(|e| format!("get_audiorenderclient: {e}"))?;

    // 40ms click-free Raised-Cosine fade-in when connecting/reconnecting
    let mut crossfade = SmoothCrossfade::new(output_rate, 40.0);
    crossfade.trigger_fade_in();

    // Adaptive rubato 5.1 resampler (128-frame = 2.67ms granularity for tight low-jitter A2DP/DAC sync)
    const RESAMP_CHUNK_FRAMES: usize = 128;
    let mut resampler = AdaptiveStereoResampler::new_with_quality(
        INTERNAL_SAMPLE_RATE,
        output_rate,
        RESAMP_CHUNK_FRAMES,
        resampler_quality,
    )?;
    let mut resamp_in = vec![0.0f32; RESAMP_CHUNK_FRAMES * 2];
    let mut out_fifo: VecDeque<f32> = VecDeque::with_capacity(8192);
    let mut work: Vec<f32> = Vec::with_capacity(4096);
    let mut byte_buf: Vec<u8> = Vec::with_capacity(8192 * 4);
    let mut dither_rng: u32 = 0x51A7_9D31;

    // Pre-roll 20ms jitter cushion before unmuting so Bluetooth A2DP never clicks/starves on startup
    let preroll_floats = ((output_rate as usize) / 50).max(480) * 2; // 20 ms stereo
    let reprime_empty_limit = (output_rate as usize / 20).max(1024); // 50 ms true silence
    let mut priming = true;
    let mut empty_frames_since_audio: usize = 0;
    let mut last_l = 0.0f32;
    let mut last_r = 0.0f32;

    // Pre-fill initial silence to prime stream cleanly
    let init_frames = audio_client.get_available_space_in_frames().unwrap_or(480) as usize;
    byte_buf.resize(init_frames * bytes_per_frame, 0);
    let _ = render_client.write_to_device(&byte_buf, None);
    audio_client
        .start_stream()
        .map_err(|e| format!("start_stream: {e}"))?;

    while !stop.load(Ordering::Relaxed) {
        if let Some(guard) = shared_profile.try_lock() {
            master.update_profile(guard.clone());
        }
        master.set_global_bypass(global_bypass.load(Ordering::Relaxed));
        let sys_vol = shared_sys_vol.volume();
        let sys_muted = shared_sys_vol.is_muted() || endpoint_self_muted.load(Ordering::Relaxed);
        let apply_in_dsp = apply_sys_vol_in_dsp.load(Ordering::Relaxed);
        master.update_system_volume(sys_vol, sys_muted, apply_in_dsp);
        if let Some(guard) = master_autoeq.try_lock() {
            master.update_master_autoeq(guard.clone());
        }

        // Pull chunks through adaptive resampler
        let avail_frames = consumer.slots() / 2;
        resampler.update_drift_control(avail_frames + out_fifo.len() / 2, 1200); // target ~25ms total cushion
        while consumer.slots() >= RESAMP_CHUNK_FRAMES * 2 && out_fifo.len() < 8192 {
            for s in resamp_in.iter_mut() {
                *s = consumer.pop().unwrap_or(0.0);
            }
            // Apply Master DSP at internal 48kHz before upsampling to high-rate DAC (96/192kHz)
            master.process_interleaved_stereo(&mut resamp_in);
            if let Ok(resampled) = resampler.process_chunk(&resamp_in) {
                out_fifo.extend(resampled.iter().copied());
            }
        }

        let space_frames = audio_client
            .get_available_space_in_frames()
            .map_err(|e| format!("get_available_space: {e}"))? as usize;

        if space_frames > 0 {
            let needed_floats = space_frames * 2;
            work.resize(needed_floats, 0.0);

            if priming {
                if out_fifo.len() >= preroll_floats {
                    priming = false;
                    empty_frames_since_audio = 0;
                    crossfade.trigger_fade_in();
                } else {
                    work.fill(0.0);
                }
            }

            if !priming {
                if out_fifo.len() >= needed_floats {
                    for s in work.iter_mut() {
                        *s = out_fifo.pop_front().unwrap_or(0.0);
                    }
                    if needed_floats >= 2 {
                        last_l = work[needed_floats - 2];
                        last_r = work[needed_floats - 1];
                    }
                    empty_frames_since_audio = 0;
                } else {
                    let avail = out_fifo.len() & !1;
                    for s in &mut work[..avail] {
                        *s = out_fifo.pop_front().unwrap_or(0.0);
                    }
                    if avail >= 2 {
                        last_l = work[avail - 2];
                        last_r = work[avail - 1];
                    }
                    // Smooth exponential decay from last sample instead of a hard step click to 0.0
                    for frame in work[avail..].as_chunks_mut::<2>().0 {
                        last_l *= 0.94;
                        last_r *= 0.94;
                        frame[0] = last_l;
                        frame[1] = last_r;
                    }
                    empty_frames_since_audio =
                        empty_frames_since_audio.saturating_add((needed_floats - avail) / 2);
                    if empty_frames_since_audio > reprime_empty_limit {
                        priming = true;
                        last_l = 0.0;
                        last_r = 0.0;
                    }
                }
            }
            crossfade.apply_fade_in_stereo(&mut work);
            live_lufs_bits.store(master.short_term_lufs().to_bits(), Ordering::Relaxed);
            live_freeze.store(master.is_silence_frozen(), Ordering::Relaxed);
            if let Some(mut g) = live_autoeq_gains.try_lock() {
                *g = master.live_autoeq_gains_db();
            }
            if let Some(mut r) = learned_ref_db.try_lock() {
                *r = master.learned_reference_db();
            }

            byte_buf.clear();
            match out_fmt {
                OutputSampleFormat::Float32 => {
                    for &s in &work {
                        byte_buf.extend_from_slice(&s.to_le_bytes());
                    }
                }
                OutputSampleFormat::Int32Pcm => {
                    for &s in &work {
                        let v = (s.clamp(-1.0, 1.0) * 2_147_483_647.0).round() as i32;
                        byte_buf.extend_from_slice(&v.to_le_bytes());
                    }
                }
                OutputSampleFormat::Int16Pcm => {
                    for &s in &work {
                        // TPDF dither for transparent 16-bit DAC quantization
                        dither_rng = dither_rng.wrapping_mul(1664525).wrapping_add(1013904223);
                        let r1 = (dither_rng >> 16) as f32 / 65536.0;
                        dither_rng = dither_rng.wrapping_mul(1664525).wrapping_add(1013904223);
                        let r2 = (dither_rng >> 16) as f32 / 65536.0;
                        let tpdf = (r1 - r2) / 32768.0;
                        let v = ((s + tpdf).clamp(-1.0, 1.0) * 32767.0).round() as i16;
                        byte_buf.extend_from_slice(&v.to_le_bytes());
                    }
                }
            }
            render_client
                .write_to_device(&byte_buf, None)
                .map_err(|e| format!("write_to_device: {e}"))?;
        }

        if h_event.wait_for_event(250).is_err() && !stop.load(Ordering::Relaxed) {
            return Err("Render event wait timed out (device disconnected)".into());
        }
    }

    let _ = audio_client.stop_stream();
    exclusive_active.store(false, Ordering::Relaxed);
    Ok(())
}

/// Real-Time Microphone AI Studio worker (captures physical mic -> MicProcessor -> optional virtual mic/monitor).
pub struct MicStudioWorker {
    stop_flag: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
    pub config: Arc<Mutex<MicChainConfig>>,
    pub vad_bits: Arc<AtomicU32>,
}

impl MicStudioWorker {
    pub fn spawn(initial: MicChainConfig) -> Self {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);
        let shared_cfg = Arc::new(Mutex::new(initial.clone()));
        let cfg_clone = Arc::clone(&shared_cfg);
        let vad_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let vad_clone = Arc::clone(&vad_bits);

        let join = thread::Builder::new()
            .name("nada-mic-studio".into())
            .spawn(move || {
                let _ = wasapi::initialize_mta();
                let mut proc = MicProcessor::new(INTERNAL_SAMPLE_RATE as f32, initial);
                run_mic_supervision_loop(&stop_clone, &cfg_clone, &mut proc, &vad_clone);
            })
            .ok();

        Self {
            stop_flag,
            join,
            config: shared_cfg,
            vad_bits,
        }
    }

    pub fn vad_probability(&self) -> f32 {
        f32::from_bits(self.vad_bits.load(Ordering::Relaxed))
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

impl Drop for MicStudioWorker {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_mic_supervision_loop(
    stop: &AtomicBool,
    shared_cfg: &Mutex<MicChainConfig>,
    processor: &mut MicProcessor,
    vad_bits: &AtomicU32,
) {
    while !stop.load(Ordering::Relaxed) {
        let cfg = shared_cfg.lock().clone();
        if !cfg.enabled {
            vad_bits.store(0.0f32.to_bits(), Ordering::Relaxed);
            thread::sleep(Duration::from_millis(120));
            continue;
        }
        processor.update_config(cfg.clone());
        let _ = run_mic_active_session(&cfg, stop, shared_cfg, processor, vad_bits);
        thread::sleep(Duration::from_millis(250));
    }
}

fn run_mic_active_session(
    initial_cfg: &MicChainConfig,
    stop: &AtomicBool,
    shared_cfg: &Mutex<MicChainConfig>,
    processor: &mut MicProcessor,
    vad_bits: &AtomicU32,
) -> Result<(), String> {
    let enumerator = DeviceEnumerator::new().map_err(|e| format!("DeviceEnumerator: {e}"))?;
    let input_dev = match &initial_cfg.input_device_id {
        Some(id) => enumerator
            .get_device(id)
            .map_err(|e| format!("mic get_device: {e}"))?,
        None => enumerator
            .get_default_device(Direction::Capture)
            .map_err(|e| format!("default mic: {e}"))?,
    };

    let mut cap_client = input_dev
        .get_iaudioclient()
        .map_err(|e| format!("mic iaudioclient: {e}"))?;
    let mono_fmt = WaveFormat::new(32, 32, SampleType::Float, INTERNAL_SAMPLE_RATE as usize, 1, None);
    let (def_time, _) = cap_client.get_device_period().unwrap_or((100_000, 100_000));
    cap_client
        .initialize_client(
            &mono_fmt,
            Direction::Capture,
            StreamMode::EventsShared {
                autoconvert: true,
                buffer_duration_hns: def_time,
            },
            None,
        )
        .map_err(|e| format!("mic init: {e}"))?;

    let h_event = cap_client
        .set_get_eventhandle()
        .map_err(|e| format!("mic event: {e}"))?;
    let capture = cap_client
        .get_audiocaptureclient()
        .map_err(|e| format!("mic capture client: {e}"))?;

    // Optional output render stream (Virtual Mic playback input / self-monitor)
    let mut out_client = initial_cfg
        .output_virtual_mic_id
        .as_deref()
        .and_then(|id| enumerator.get_device(id).ok())
        .and_then(|d| d.get_iaudioclient().ok())
        .and_then(|mut ac| {
            let st_fmt = WaveFormat::new(32, 32, SampleType::Float, INTERNAL_SAMPLE_RATE as usize, 2, None);
            let (dt, _) = ac.get_device_period().unwrap_or((100_000, 100_000));
            ac.initialize_client(
                &st_fmt,
                Direction::Render,
                StreamMode::EventsShared {
                    autoconvert: true,
                    buffer_duration_hns: dt,
                },
                None,
            )
            .ok()?;
            let rc = ac.get_audiorenderclient().ok()?;
            ac.start_stream().ok()?;
            Some((ac, rc))
        });

    cap_client
        .start_stream()
        .map_err(|e| format!("mic start: {e}"))?;

    let mut raw_deque: VecDeque<u8> = VecDeque::with_capacity(480 * 4 * 4);
    let mut mono_buf: Vec<f32> = Vec::with_capacity(960);
    let mut stereo_bytes: Vec<u8> = Vec::with_capacity(960 * 8);

    while !stop.load(Ordering::Relaxed) {
        if let Some(guard) = shared_cfg.try_lock() {
            if !guard.enabled || guard.input_device_id != initial_cfg.input_device_id {
                break;
            }
            processor.update_config(guard.clone());
        }

        if let Ok(Some(frames)) = capture.get_next_packet_size()
            && frames > 0 {
                let _ = capture.read_from_device_to_deque(&mut raw_deque);
            }

        let avail = raw_deque.len() / 4;
        if avail >= 480 {
            mono_buf.clear();
            for _ in 0..480 {
                let b0 = raw_deque.pop_front().unwrap_or(0);
                let b1 = raw_deque.pop_front().unwrap_or(0);
                let b2 = raw_deque.pop_front().unwrap_or(0);
                let b3 = raw_deque.pop_front().unwrap_or(0);
                mono_buf.push(f32::from_le_bytes([b0, b1, b2, b3]));
            }
            let vad = processor.process_mono(&mut mono_buf);
            vad_bits.store(vad.to_bits(), Ordering::Relaxed);

            if let Some((ref ac, ref rc)) = out_client
                && let Ok(space) = ac.get_available_space_in_frames() {
                    let write_frames = (space as usize).min(mono_buf.len());
                    if write_frames > 0 {
                        stereo_bytes.clear();
                        for &s in &mono_buf[..write_frames] {
                            let bytes = s.to_le_bytes();
                            stereo_bytes.extend_from_slice(&bytes);
                            stereo_bytes.extend_from_slice(&bytes);
                        }
                        let _ = rc.write_to_device(&stereo_bytes, None);
                    }
                }
        }
        let _ = h_event.wait_for_event(50);
    }

    let _ = cap_client.stop_stream();
    if let Some((ac, _)) = out_client.take() {
        let _ = ac.stop_stream();
    }
    Ok(())
}
