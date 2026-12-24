use crate::resampler_mixer::{AdaptiveStereoResampler, SmoothCrossfade};
use crate::rt_thread::{PreparedDeviceAssets, RtAudioThreadGuard, VersionedSlot};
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
const RING_CAPACITY_SAMPLES: usize = 48_000 * 4; // 1.0 sec stereo safety ring for bursty Bluetooth A2DP
const MAX_CAPTURE_PACKET_FRAMES: usize = 4800; // 100 ms @ 48 kHz (38.4 KB stereo / 19.2 KB mono)
const MAX_CAPTURE_BACKLOG_FLOATS: usize = MAX_CAPTURE_PACKET_FRAMES * 2; // 9,600 stereo f32 samples (38.4 KB hard cap)
const MAX_CAPTURE_PACKETS_PER_WAKE: usize = 64;
const MIC_MAX_DEQUE_BYTES: usize = 480 * 4 * 6; // 60 ms max mic capture backlog cap (`ENG-M3`)

/// Decode even stereo pairs of LE-f32 samples into `out` while strictly bounding backlog
/// length (and preventing `Vec::capacity()` from ever exceeding `max_floats`).
fn append_le_f32_bounded(raw_bytes: &[u8], out: &mut Vec<f32>, max_floats: usize) {
    let cap = max_floats & !1;
    let incoming = (raw_bytes.len() / 4) & !1;
    if cap == 0 || incoming == 0 {
        return;
    }
    if incoming >= cap {
        let start_byte = (incoming - cap) * 4;
        let end_byte = start_byte + cap * 4;
        out.clear();
        for chunk in raw_bytes[start_byte..end_byte].as_chunks::<4>().0 {
            out.push(f32::from_le_bytes(*chunk));
        }
        return;
    }
    if out.len() + incoming > cap {
        let drop_count = (out.len() + incoming - cap).min(out.len()) & !1;
        out.drain(..drop_count);
    }
    let end_byte = incoming * 4;
    for chunk in raw_bytes[..end_byte].as_chunks::<4>().0 {
        out.push(f32::from_le_bytes(*chunk));
    }
}

/// Fast contiguous LE-f32 decode from a WASAPI byte deque (`ENG-L1`: avoids 4x pop_front per sample).
fn decode_f32_from_deque(deque: &mut VecDeque<u8>, count: usize, out: &mut Vec<f32>) {
    let byte_count = count * 4;
    if deque.len() < byte_count {
        return;
    }
    let slice = deque.make_contiguous();
    out.clear();
    for chunk in slice[..byte_count].as_chunks::<4>().0 {
        out.push(f32::from_le_bytes(*chunk));
    }
    deque.drain(..byte_count);
}

/// Handle to a running capture worker (either per-app process loopback or endpoint loopback).
pub struct CaptureStreamWorker {
    stop_flag: Arc<AtomicBool>,
    pub failed_flag: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
    pub consumer: Consumer<f32>,
    pub peak_bits: Arc<AtomicU32>,
    pub duck_bits: Arc<AtomicU32>,
    pub target_rule: Arc<VersionedSlot<AppRule>>,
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
        let shared_rule = Arc::new(VersionedSlot::new(rule.clone()));
        let rule_clone = Arc::clone(&shared_rule);

        let join = thread::Builder::new()
            .name(format!("nada-cap-pid-{root_pid}"))
            .spawn(move || {
                let _ = wasapi::initialize_mta();
                let _mmcss = RtAudioThreadGuard::enter_pro_audio();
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

    /// Start a passive system endpoint loopback capture (used in safe `PassiveMonitor` mode).
    pub fn spawn_endpoint_loopback(device_id: Option<String>) -> Self {
        let (mut producer, consumer) = RingBuffer::<f32>::new(RING_CAPACITY_SAMPLES);
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);
        let failed_flag = Arc::new(AtomicBool::new(false));
        let failed_clone = Arc::clone(&failed_flag);
        let peak_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let peak_clone = Arc::clone(&peak_bits);
        let duck_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let shared_rule = Arc::new(VersionedSlot::new(AppRule::new("system", "System Mix")));

        let join = thread::Builder::new()
            .name("nada-cap-endpoint".into())
            .spawn(move || {
                let _ = wasapi::initialize_mta();
                let _mmcss = RtAudioThreadGuard::enter_pro_audio();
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
    shared_rule: &VersionedSlot<AppRule>,
    peak_bits: &AtomicU32,
    duck_bits: &AtomicU32,
) -> Result<(), String> {
    let desired = WaveFormat::new(
        32,
        32,
        SampleType::Float,
        INTERNAL_SAMPLE_RATE as usize,
        2,
        None,
    );
    let mut audio_client = AudioClient::new_application_loopback_client(root_pid, true)
        .map_err(|e| format!("new_application_loopback_client({root_pid}): {e}"))?;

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

    let mut packet_buf: Vec<u8> = vec![0u8; MAX_CAPTURE_PACKET_FRAMES * 8];
    let mut f32_buf: Vec<f32> = Vec::with_capacity(MAX_CAPTURE_BACKLOG_FLOATS);
    let mut rule_rev = shared_rule.current_rev();

    while !stop.load(Ordering::Relaxed) {
        // Lock-free steady-state check (`ENG-H1`): only apply rule when revision advances!
        if let Some(rule_arc) = shared_rule.get_if_newer(&mut rule_rev) {
            pipeline.update_rule((*rule_arc).clone());
        }

        f32_buf.clear();
        for _ in 0..MAX_CAPTURE_PACKETS_PER_WAKE {
            match capture_client.get_next_packet_size() {
                Ok(Some(frames)) if frames > 0 => {
                    match capture_client.read_from_device(&mut packet_buf) {
                        Ok((0, _)) => break,
                        Ok((frames_read, _)) => {
                            let bytes = (frames_read as usize)
                                .saturating_mul(8)
                                .min(packet_buf.len());
                            append_le_f32_bounded(
                                &packet_buf[..bytes],
                                &mut f32_buf,
                                MAX_CAPTURE_BACKLOG_FLOATS,
                            );
                        }
                        Err(wasapi::WasapiError::DataLengthTooShort { .. }) => {
                            // `read_from_device` already called `ReleaseBuffer`, dropping oversized
                            // post-sleep silent gap packets with zero heap allocation.
                            f32_buf.clear();
                        }
                        Err(e) => return Err(format!("read_from_device: {e}")),
                    }
                }
                Ok(_) => break,
                Err(e) => return Err(format!("get_next_packet_size: {e}")),
            }
        }

        if !f32_buf.is_empty() {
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
    let desired = WaveFormat::new(
        32,
        32,
        SampleType::Float,
        INTERNAL_SAMPLE_RATE as usize,
        2,
        None,
    );
    let (def_time, _min_time) = audio_client.get_device_period().unwrap_or((100_000, 100_000));
    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: def_time,
    };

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

    let mut packet_buf: Vec<u8> = vec![0u8; MAX_CAPTURE_PACKET_FRAMES * 8];
    let mut f32_buf: Vec<f32> = Vec::with_capacity(MAX_CAPTURE_BACKLOG_FLOATS);

    while !stop.load(Ordering::Relaxed) {
        f32_buf.clear();
        for _ in 0..MAX_CAPTURE_PACKETS_PER_WAKE {
            match capture_client.get_next_packet_size() {
                Ok(Some(frames)) if frames > 0 => {
                    match capture_client.read_from_device(&mut packet_buf) {
                        Ok((0, _)) => break,
                        Ok((frames_read, _)) => {
                            let bytes = (frames_read as usize)
                                .saturating_mul(8)
                                .min(packet_buf.len());
                            append_le_f32_bounded(
                                &packet_buf[..bytes],
                                &mut f32_buf,
                                MAX_CAPTURE_BACKLOG_FLOATS,
                            );
                        }
                        Err(wasapi::WasapiError::DataLengthTooShort { .. }) => {
                            f32_buf.clear();
                        }
                        Err(e) => return Err(format!("read_from_device: {e}")),
                    }
                }
                Ok(_) => break,
                Err(e) => return Err(format!("get_next_packet_size: {e}")),
            }
        }
        if !f32_buf.is_empty() {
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

/// Physical Hardware Output Render Worker: pulls mixed stereo audio via `rtrb`, applies
/// revision-gated `DeviceMasterPipeline` (zero steady-state cloning/I/O/reconfiguration),
/// runs adaptive `rubato 5.1` clock-drift resampling + 40 ms Raised-Cosine fade-in, and renders via WASAPI.
pub struct OutputRenderWorker {
    pub device_id: String,
    stop_flag: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
    pub producer: Producer<f32>,
    pub profile: Arc<VersionedSlot<DeviceProfile>>,
    pub global_bypass: Arc<AtomicBool>,
    pub master_autoeq: Arc<VersionedSlot<AutoEqRealtimeConfig>>,
    pub prepared_assets: Arc<VersionedSlot<PreparedDeviceAssets>>,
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
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        device_id: String,
        profile: DeviceProfile,
        global_bypass: Arc<AtomicBool>,
        master_autoeq: Arc<VersionedSlot<AutoEqRealtimeConfig>>,
        prepared_assets: Arc<VersionedSlot<PreparedDeviceAssets>>,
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
        let shared_profile = Arc::new(VersionedSlot::new(profile.clone()));
        let prof_clone = Arc::clone(&shared_profile);
        let bypass_clone = Arc::clone(&global_bypass);
        let autoeq_clone = Arc::clone(&master_autoeq);
        let assets_clone = Arc::clone(&prepared_assets);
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
                let _mmcss = RtAudioThreadGuard::enter_pro_audio();
                let mut master = DeviceMasterPipeline::new(INTERNAL_SAMPLE_RATE as f32, profile);
                if let Err(e) = run_render_loop(
                    &dev_id_clone,
                    &stop_clone,
                    consumer,
                    &mut master,
                    &prof_clone,
                    &bypass_clone,
                    &autoeq_clone,
                    &assets_clone,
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
            prepared_assets,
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

fn is_likely_wireless_or_bursty(friendly_name_lower: &str, def_time_hns: i64) -> bool {
    if def_time_hns >= 150_000 {
        return true;
    }
    if friendly_name_lower.contains("bluetooth")
        || friendly_name_lower.contains("buds")
        || friendly_name_lower.contains("airpods")
        || friendly_name_lower.contains("wireless")
        || friendly_name_lower.contains("bth")
    {
        return true;
    }
    // Windows Bluetooth A2DP endpoints commonly appear as "Headphones (<BT Brand>)",
    // while wired jacks usually include "Realtek", "High Definition Audio", or "USB" (`ENG-L3`).
    friendly_name_lower.starts_with("headphones (")
        && !friendly_name_lower.contains("realtek")
        && !friendly_name_lower.contains("high definition audio")
        && !friendly_name_lower.contains("usb")
}

#[allow(clippy::too_many_arguments)]
fn run_render_loop(
    device_id: &str,
    stop: &AtomicBool,
    mut consumer: Consumer<f32>,
    master: &mut DeviceMasterPipeline,
    shared_profile: &VersionedSlot<DeviceProfile>,
    global_bypass: &AtomicBool,
    master_autoeq: &VersionedSlot<AutoEqRealtimeConfig>,
    prepared_assets: &VersionedSlot<PreparedDeviceAssets>,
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
        .unwrap_or(INTERNAL_SAMPLE_RATE)
        .clamp(16_000, 192_000);

    let mut output_rate = INTERNAL_SAMPLE_RATE;
    let mut out_fmt = OutputSampleFormat::Float32;
    let mut bytes_per_frame = 8usize;
    let mut initialized_exclusive = false;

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
                if let Ok(fresh) = device.get_iaudioclient() {
                    audio_client = fresh;
                }
            }
        }
    }

    exclusive_active.store(initialized_exclusive, Ordering::Relaxed);
    apply_sys_vol_in_dsp.store(initialized_exclusive, Ordering::Relaxed);

    if !initialized_exclusive {
        let shared_buf_hns = (def_time.saturating_mul(8)).clamp(800_000, 1_200_000);
        let mode = StreamMode::EventsShared {
            autoconvert: true,
            buffer_duration_hns: shared_buf_hns,
        };
        let desired_native =
            WaveFormat::new(32, 32, SampleType::Float, native_sr as usize, 2, None);
        if audio_client
            .initialize_client(&desired_native, Direction::Render, mode, None)
            .is_ok()
        {
            output_rate = native_sr;
        } else {
            audio_client = device
                .get_iaudioclient()
                .map_err(|e| format!("re-get_iaudioclient: {e}"))?;
            let desired_48k = WaveFormat::new(
                32,
                32,
                SampleType::Float,
                INTERNAL_SAMPLE_RATE as usize,
                2,
                None,
            );
            audio_client
                .initialize_client(&desired_48k, Direction::Render, mode, None)
                .map_err(|e| format!("initialize_client render: {e}"))?;
            output_rate = INTERNAL_SAMPLE_RATE;
        }
        out_fmt = OutputSampleFormat::Float32;
        bytes_per_frame = 8;
    }

    let buffer_capacity_frames = audio_client.get_buffer_size().unwrap_or(4800) as usize;
    let h_event = audio_client
        .set_get_eventhandle()
        .map_err(|e| format!("set_get_eventhandle: {e}"))?;
    let render_client = audio_client
        .get_audiorenderclient()
        .map_err(|e| format!("get_audiorenderclient: {e}"))?;

    let mut crossfade = SmoothCrossfade::new(output_rate, 40.0);
    crossfade.trigger_fade_in();

    const RESAMP_CHUNK_FRAMES: usize = 128;
    let mut resampler = AdaptiveStereoResampler::new_with_quality(
        INTERNAL_SAMPLE_RATE,
        output_rate,
        RESAMP_CHUNK_FRAMES,
        resampler_quality,
    )?;
    let mut resamp_in = vec![0.0f32; RESAMP_CHUNK_FRAMES * 2];
    let mut out_fifo: VecDeque<f32> = VecDeque::with_capacity(16_384);
    let mut work: Vec<f32> = Vec::with_capacity(8192);
    let mut byte_buf: Vec<u8> = Vec::with_capacity(16_384 * 4);
    let mut dither_rng: u32 = 0x51A7_9D31;

    let lower_name = shared_profile.snapshot().friendly_name.to_ascii_lowercase();
    let target_cushion_ms = if is_likely_wireless_or_bursty(&lower_name, def_time) {
        65
    } else {
        35
    };
    let target_cushion_frames = ((output_rate as usize * target_cushion_ms) / 1000).max(960);
    let preroll_floats = target_cushion_frames * 2;
    let low_water_frames = (output_rate as usize / 100).max(240);
    let reprime_empty_limit = (output_rate as usize / 12).max(1920);
    let mut priming = true;
    let mut empty_frames_since_audio: usize = 0;
    let mut last_l = 0.0f32;
    let mut last_r = 0.0f32;

    let mut prof_rev = 0u64;
    let mut aeq_rev = 0u64;
    let mut assets_rev = 0u64;

    let init_avail = audio_client.get_available_space_in_frames().unwrap_or(480) as usize;
    let init_frames = if initialized_exclusive {
        init_avail
    } else {
        ((output_rate as usize) / 50).min(init_avail)
    };
    if init_frames > 0 {
        byte_buf.resize(init_frames * bytes_per_frame, 0);
        let _ = render_client.write_to_device(&byte_buf, None);
    }
    audio_client
        .start_stream()
        .map_err(|e| format!("start_stream: {e}"))?;

    while !stop.load(Ordering::Relaxed) {
        // Revision-gated zero-clone updates (`ENG-H1`, `DSP-H1`): ZERO lock/clone/filter-redesign in steady state!
        if let Some(prof) = shared_profile.get_if_newer(&mut prof_rev) {
            master.update_profile_rt(&prof);
        }
        if let Some(assets) = prepared_assets.get_if_newer(&mut assets_rev) {
            master.install_prepared_assets(
                assets.conv_key.clone(),
                assets.conv_ir.clone(),
                assets.hrtf_path.clone(),
                assets.hrtf_ir.clone(),
                assets.fir_ir.as_ref(),
            );
        }
        if let Some(aeq) = master_autoeq.get_if_newer(&mut aeq_rev) {
            master.update_master_autoeq((*aeq).clone());
        }

        master.set_global_bypass(global_bypass.load(Ordering::Relaxed));
        let sys_vol = shared_sys_vol.volume();
        let sys_muted = shared_sys_vol.is_muted() || endpoint_self_muted.load(Ordering::Relaxed);
        let apply_in_dsp = apply_sys_vol_in_dsp.load(Ordering::Relaxed);
        master.update_system_volume(sys_vol, sys_muted, apply_in_dsp);

        let queued_wasapi_frames = audio_client
            .get_current_padding()
            .map_err(|e| format!("get_current_padding: {e}"))? as usize;
        let space_frames = buffer_capacity_frames.saturating_sub(queued_wasapi_frames);

        let in_frames_48k = consumer.slots() / 2;
        let in_frames_scaled = ((in_frames_48k as f64)
            * (output_rate as f64 / INTERNAL_SAMPLE_RATE as f64)) as usize;
        let total_buffered_frames = in_frames_scaled + (out_fifo.len() / 2) + queued_wasapi_frames;
        if !priming {
            resampler.update_drift_control(total_buffered_frames, target_cushion_frames);
        }
        while consumer.slots() >= RESAMP_CHUNK_FRAMES * 2 && out_fifo.len() < 24_576 {
            for s in resamp_in.iter_mut() {
                *s = consumer.pop().unwrap_or(0.0);
            }
            master.process_interleaved_stereo(&mut resamp_in);
            if let Ok(resampled) = resampler.process_chunk(&resamp_in) {
                out_fifo.extend(resampled.iter().copied());
            }
        }

        let mut frames_to_write = 0usize;

        if space_frames > 0 {
            if !initialized_exclusive {
                if priming {
                    if out_fifo.len() >= preroll_floats {
                        priming = false;
                        empty_frames_since_audio = 0;
                        crossfade.trigger_fade_in();
                    } else if queued_wasapi_frames < low_water_frames {
                        frames_to_write = low_water_frames.min(space_frames);
                        work.resize(frames_to_write * 2, 0.0);
                        work.fill(0.0);
                    }
                }

                if !priming {
                    let avail_fifo_frames = out_fifo.len() / 2;
                    let real_frames = avail_fifo_frames.min(space_frames);
                    if real_frames > 0 {
                        frames_to_write = real_frames;
                        let needed_floats = real_frames * 2;
                        work.resize(needed_floats, 0.0);
                        for s in work.iter_mut() {
                            *s = out_fifo.pop_front().unwrap_or(0.0);
                        }
                        if needed_floats >= 2 {
                            last_l = work[needed_floats - 2];
                            last_r = work[needed_floats - 1];
                        }
                        empty_frames_since_audio = 0;
                    } else if queued_wasapi_frames < low_water_frames {
                        let tail_frames = low_water_frames.min(space_frames);
                        frames_to_write = tail_frames;
                        work.resize(tail_frames * 2, 0.0);
                        for frame in work.as_chunks_mut::<2>().0 {
                            last_l *= 0.95;
                            last_r *= 0.95;
                            frame[0] = last_l;
                            frame[1] = last_r;
                        }
                        empty_frames_since_audio =
                            empty_frames_since_audio.saturating_add(tail_frames);
                        if empty_frames_since_audio > reprime_empty_limit {
                            priming = true;
                            last_l = 0.0;
                            last_r = 0.0;
                            resampler.reset_drift();
                        }
                    }
                }
            } else {
                frames_to_write = space_frames;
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
                        for frame in work[avail..].as_chunks_mut::<2>().0 {
                            last_l *= 0.95;
                            last_r *= 0.95;
                            frame[0] = last_l;
                            frame[1] = last_r;
                        }
                        empty_frames_since_audio =
                            empty_frames_since_audio.saturating_add((needed_floats - avail) / 2);
                        if empty_frames_since_audio > reprime_empty_limit {
                            priming = true;
                            last_l = 0.0;
                            last_r = 0.0;
                            resampler.reset_drift();
                        }
                    }
                }
            }
        }

        live_lufs_bits.store(master.short_term_lufs().to_bits(), Ordering::Relaxed);
        live_freeze.store(master.is_silence_frozen(), Ordering::Relaxed);
        if let Some(mut g) = live_autoeq_gains.try_lock() {
            *g = master.live_autoeq_gains_db();
        }
        if let Some(mut r) = learned_ref_db.try_lock() {
            *r = master.learned_reference_db();
        }

        if frames_to_write > 0 {
            let active_floats = frames_to_write * 2;
            crossfade.apply_fade_in_stereo(&mut work[..active_floats]);

            byte_buf.clear();
            match out_fmt {
                OutputSampleFormat::Float32 => {
                    for &s in &work[..active_floats] {
                        byte_buf.extend_from_slice(&s.to_le_bytes());
                    }
                }
                OutputSampleFormat::Int32Pcm => {
                    for &s in &work[..active_floats] {
                        let v = (s.clamp(-1.0, 1.0) * 2_147_483_647.0).round() as i32;
                        byte_buf.extend_from_slice(&v.to_le_bytes());
                    }
                }
                OutputSampleFormat::Int16Pcm => {
                    for &s in &work[..active_floats] {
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

        if h_event.wait_for_event(500).is_err() && !stop.load(Ordering::Relaxed) {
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
    pub config: Arc<VersionedSlot<MicChainConfig>>,
    pub vad_bits: Arc<AtomicU32>,
}

impl MicStudioWorker {
    pub fn spawn(initial: MicChainConfig) -> Self {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);
        let shared_cfg = Arc::new(VersionedSlot::new(initial.clone()));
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
    shared_cfg: &VersionedSlot<MicChainConfig>,
    processor: &mut MicProcessor,
    vad_bits: &AtomicU32,
) {
    while !stop.load(Ordering::Relaxed) {
        let cfg = shared_cfg.snapshot();
        if !cfg.enabled {
            vad_bits.store(0.0f32.to_bits(), Ordering::Relaxed);
            thread::sleep(Duration::from_millis(120));
            continue;
        }
        processor.update_config((*cfg).clone());
        let _ = run_mic_active_session(&cfg, stop, shared_cfg, processor, vad_bits);
        thread::sleep(Duration::from_millis(250));
    }
}

fn run_mic_active_session(
    initial_cfg: &MicChainConfig,
    stop: &AtomicBool,
    shared_cfg: &VersionedSlot<MicChainConfig>,
    processor: &mut MicProcessor,
    vad_bits: &AtomicU32,
) -> Result<(), String> {
    let _mmcss = RtAudioThreadGuard::enter_pro_audio();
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
    let mono_fmt = WaveFormat::new(
        32,
        32,
        SampleType::Float,
        INTERNAL_SAMPLE_RATE as usize,
        1,
        None,
    );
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

    let mut out_client = initial_cfg
        .output_virtual_mic_id
        .as_deref()
        .and_then(|id| enumerator.get_device(id).ok())
        .and_then(|d| d.get_iaudioclient().ok())
        .and_then(|mut ac| {
            let st_fmt = WaveFormat::new(
                32,
                32,
                SampleType::Float,
                INTERNAL_SAMPLE_RATE as usize,
                2,
                None,
            );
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

    let mut packet_buf: Vec<u8> = vec![0u8; MAX_CAPTURE_PACKET_FRAMES * 4];
    let mut raw_deque: VecDeque<u8> = VecDeque::with_capacity(480 * 4 * 8);
    let mut mono_buf: Vec<f32> = Vec::with_capacity(480);
    let mut stereo_bytes: Vec<u8> = Vec::with_capacity(480 * 8);
    let mut cfg_rev = shared_cfg.current_rev();

    while !stop.load(Ordering::Relaxed) {
        if let Some(cfg) = shared_cfg.get_if_newer(&mut cfg_rev) {
            // Restart session if disabled OR if either input or virtual mic output changed (`ENG-M4`)
            if !cfg.enabled
                || cfg.input_device_id != initial_cfg.input_device_id
                || cfg.output_virtual_mic_id != initial_cfg.output_virtual_mic_id
            {
                break;
            }
            processor.update_config((*cfg).clone());
        }

        // Drain queued WASAPI capture packets with strict per-packet and wake bounds (`ENG-M3`).
        for _ in 0..MAX_CAPTURE_PACKETS_PER_WAKE {
            match capture.get_next_packet_size() {
                Ok(Some(frames)) if frames > 0 => match capture.read_from_device(&mut packet_buf) {
                    Ok((0, _)) => break,
                    Ok((frames_read, _)) => {
                        let bytes = (frames_read as usize)
                            .saturating_mul(4)
                            .min(packet_buf.len());
                        raw_deque.extend(&packet_buf[..bytes]);
                    }
                    Err(wasapi::WasapiError::DataLengthTooShort { .. }) => {
                        raw_deque.clear();
                    }
                    Err(_) => break,
                },
                Ok(_) => break,
                Err(_) => break,
            }
        }

        // Hard ceiling on capture deque so latency and heap capacity can never creep upwards
        if raw_deque.len() > MIC_MAX_DEQUE_BYTES {
            let excess = (raw_deque.len() - 480 * 4 * 2) & !3;
            raw_deque.drain(..excess);
        }
        if raw_deque.capacity() > MIC_MAX_DEQUE_BYTES * 4 {
            raw_deque.shrink_to(MIC_MAX_DEQUE_BYTES);
        }

        // Process ALL available 480-sample chunks in one wakeup (`ENG-M3`)
        while raw_deque.len() >= 480 * 4 {
            decode_f32_from_deque(&mut raw_deque, 480, &mut mono_buf);
            let vad = processor.process_mono(&mut mono_buf);
            vad_bits.store(vad.to_bits(), Ordering::Relaxed);

            if let Some((ref ac, ref rc)) = out_client
                && let Ok(space) = ac.get_available_space_in_frames()
            {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn floats_to_le_bytes(vals: &[f32]) -> Vec<u8> {
        let mut out = Vec::with_capacity(vals.len() * 4);
        for &v in vals {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out
    }

    #[test]
    fn append_le_f32_bounded_preserves_order_and_stereo_alignment() {
        let mut buf: Vec<f32> = Vec::with_capacity(8);
        let b1 = floats_to_le_bytes(&[1.0, 2.0, 3.0, 4.0]);
        append_le_f32_bounded(&b1, &mut buf, 8);
        assert_eq!(buf, vec![1.0, 2.0, 3.0, 4.0]);

        // Pushing 6 floats into a 4-left / 8-cap buffer drops oldest stereo pair (1.0, 2.0)
        let b2 = floats_to_le_bytes(&[5.0, 6.0, 7.0, 8.0, 9.0, 10.0]);
        append_le_f32_bounded(&b2, &mut buf, 8);
        assert_eq!(buf, vec![3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0]);
        assert!(buf.capacity() <= 8);

        // Odd trailing float ignored so stereo L/R channels stay aligned
        let b3 = floats_to_le_bytes(&[11.0, 12.0, 99.0]);
        append_le_f32_bounded(&b3, &mut buf, 8);
        assert_eq!(buf, vec![5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0]);
        assert!(buf.capacity() <= 8);
    }

    #[test]
    fn append_le_f32_bounded_caps_oversized_burst_without_growing_capacity() {
        let mut buf: Vec<f32> = Vec::with_capacity(MAX_CAPTURE_BACKLOG_FLOATS);
        let burst: Vec<f32> = (0..(MAX_CAPTURE_BACKLOG_FLOATS * 3))
            .map(|i| i as f32)
            .collect();
        let bytes = floats_to_le_bytes(&burst);
        append_le_f32_bounded(&bytes, &mut buf, MAX_CAPTURE_BACKLOG_FLOATS);
        assert_eq!(buf.len(), MAX_CAPTURE_BACKLOG_FLOATS);
        assert_eq!(buf.capacity(), MAX_CAPTURE_BACKLOG_FLOATS);
        assert_eq!(
            buf[0],
            (MAX_CAPTURE_BACKLOG_FLOATS * 2) as f32
        );
        assert_eq!(
            buf[MAX_CAPTURE_BACKLOG_FLOATS - 1],
            (MAX_CAPTURE_BACKLOG_FLOATS * 3 - 1) as f32
        );
    }
}
