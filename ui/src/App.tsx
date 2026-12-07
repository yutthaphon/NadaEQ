import React, { useEffect, useRef, useState } from 'react';
import {
  Activity,
  AudioLines,
  Disc3,
  Headphones,
  Info,
  Mic,
  Orbit,
  Settings,
  Sliders,
  Zap,
} from 'lucide-react';
import { AboutPanel } from './components/AboutPanel';
import { AppMixerPanel } from './components/AppMixerPanel';
import { DevicePriorityPanel } from './components/DevicePriorityPanel';
import { EqStudioPanel } from './components/EqStudioPanel';
import { FxRackPanel } from './components/FxRackPanel';
import { MicStudioPanel } from './components/MicStudioPanel';
import { SettingsModal } from './components/SettingsModal';
import { SpatialStudioPanel } from './components/SpatialStudioPanel';
import { extractHudMetrics, TopTransportBar } from './components/TopTransportBar';
import {
  commitLearnedReference,
  getAppAboutInfo,
  getEngineSnapshot,
  getEngineSnapshotDelta,
  getFactoryPresets,
  getGlobalConfig,
  getInitialTab,
  installVirtualDriver,
  isTauriRuntime,
  minimizeToTray,
  openExternalUrl,
  pollVisualizerBinary,
  resetHearingDose,
  setDevicePriority,
  setEngineMode,
  setGlobalBypass,
  setRtaActive,
  setSystemMasterMute,
  setSystemMasterVolume,
  setTestSignal,
  setVisualizerActive,
  updateAppRule,
  updateDeviceProfile,
  updateGlobalSettings,
  updateMasterAutoeq,
  updateMicConfig,
  updateProAudioSettings,
} from './ipc/bridge';
import {
  StudioVisualizerRenderer,
  type VisualizerMode,
} from './renderers/VisualizerCanvas';
import type {
  AppAboutInfo,
  AppRule,
  AutoEqRealtimeConfig,
  AutoSwitchRule,
  DecodedVisFrame,
  DeviceProfile,
  EngineMode,
  EngineSnapshot,
  EqProfile,
  GlobalConfig,
  HearingSafetyConfig,
  HotkeyConfig,
  MicChainConfig,
  ResamplerQuality,
} from './types/nada';

type NavTab = 'studio' | 'fx' | 'spatial' | 'apps' | 'devices' | 'mic' | 'settings' | 'about';

export const App: React.FC = () => {
  const [tab, setTab] = useState<NavTab>('studio');
  const [visMode, setVisMode] = useState<VisualizerMode>('split');
  const [config, setConfig] = useState<GlobalConfig | null>(null);
  const [snapshot, setSnapshot] = useState<EngineSnapshot | null>(null);
  const [aboutInfo, setAboutInfo] = useState<AppAboutInfo | null>(null);
  const [presets, setPresets] = useState<EqProfile[]>([]);
  const [editTarget, setEditTarget] = useState<
    { kind: 'device'; id: string } | { kind: 'app'; exeKey: string }
  >({ kind: 'device', id: '' });
  const [errorToast, setErrorToast] = useState<string | null>(null);
  const [infoToast, setInfoToast] = useState<string | null>(null);
  const [installingDriver, setInstallingDriver] = useState(false);
  const [visHud, setVisHud] = useState(() => extractHudMetrics(null));

  const visContainerRef = useRef<HTMLDivElement>(null);
  const visCanvasRef = useRef<HTMLCanvasElement>(null);
  const rendererRef = useRef<StudioVisualizerRenderer | null>(null);
  const latestFrameRef = useRef<DecodedVisFrame | null>(null);
  const snapshotSeqRef = useRef<number>(0);
  const tabRef = useRef<NavTab>(tab);
  tabRef.current = tab;

  // Initial state hydration + Zero-Churn Delta EngineSnapshot sync (only serializes when state changes!)
  useEffect(() => {
    if (!isTauriRuntime()) return;
    let alive = true;

    const loadAll = async () => {
      try {
        const [cfg, delta, fac, initTab, about] = await Promise.all([
          getGlobalConfig(),
          getEngineSnapshotDelta(0),
          getFactoryPresets(),
          getInitialTab().catch(() => 'studio'),
          getAppAboutInfo().catch(() => null),
        ]);
        if (!alive) return;
        const snap = delta ? delta.snapshot : await getEngineSnapshot();
        if (!alive) return;
        snapshotSeqRef.current = delta?.seq ?? 0;
        setConfig(cfg);
        setSnapshot(snap);
        setAboutInfo(about);
        setPresets(fac);
        setVisHud((prev) => ({
          ...prev,
          systemVolume: snap.system_volume ?? prev.systemVolume,
          systemMuted: snap.system_muted ?? prev.systemMuted,
        }));
        if (
          initTab === 'studio' ||
          initTab === 'fx' ||
          initTab === 'spatial' ||
          initTab === 'apps' ||
          initTab === 'devices' ||
          initTab === 'mic' ||
          initTab === 'settings' ||
          initTab === 'about'
        ) {
          setTab(initTab);
        }
        if (snap.active_primary_device_id) {
          setEditTarget((prev) =>
            prev.kind === 'device' && !prev.id
              ? { kind: 'device', id: snap.active_primary_device_id! }
              : prev,
          );
        }
      } catch (err) {
        if (alive) setErrorToast(String(err));
      }
    };
    loadAll();

    const timer = window.setInterval(async () => {
      if (document.visibilityState === 'hidden') return;
      try {
        const delta = await getEngineSnapshotDelta(snapshotSeqRef.current);
        if (alive && delta) {
          snapshotSeqRef.current = delta.seq;
          setSnapshot(delta.snapshot);
        }
      } catch {}
    }, 1000);

    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, []);

  const isReady = Boolean(config && snapshot);

  // Enable 256-bin FFT RTA payload ONLY on the EQ Studio tab (-72% binary IPC bytes on all other tabs!)
  useEffect(() => {
    if (!isReady || !isTauriRuntime()) return;
    setRtaActive(document.visibilityState === 'visible' && tab === 'studio').catch(() => {});
  }, [tab, isReady]);

  // Smart Visualizer Sleep + Adaptive 50/10 Hz Binary IPC + 60/10 FPS Canvas Loop
  useEffect(() => {
    if (!isReady) return;
    const canvas = visCanvasRef.current;
    const container = visContainerRef.current;
    if (!canvas || !container) return;

    const renderer = new StudioVisualizerRenderer(canvas);
    renderer.setMode(visMode);
    rendererRef.current = renderer;

    const syncResize = () => {
      const r = container.getBoundingClientRect();
      renderer.resize(r.width, r.height);
    };
    syncResize();
    const ro = new ResizeObserver(syncResize);
    ro.observe(container);

    const onVisibility = () => {
      if (isTauriRuntime()) {
        const visible = document.visibilityState === 'visible';
        setVisualizerActive(visible).catch(() => {});
        setRtaActive(visible && tabRef.current === 'studio').catch(() => {});
      }
    };
    document.addEventListener('visibilitychange', onVisibility);
    if (isTauriRuntime()) {
      setVisualizerActive(true).catch(() => {});
      setRtaActive(tabRef.current === 'studio').catch(() => {});
    }

    let alive = true;
    let rafId = 0;
    let inFlight = false;
    let lastPollMs = 0;
    let lastDrawMs = 0;
    let lastHudMs = 0;
    let lastSignalMs = performance.now();

    const tick = () => {
      if (!alive) return;
      if (document.visibilityState === 'visible') {
        const nowMs = performance.now();
        const isSilentIdle = nowMs - lastSignalMs > 1500;
        const pollInterval = isSilentIdle ? 100 : 20; // 50 Hz active, 10 Hz silent
        const drawInterval = isSilentIdle ? 100 : 16; // 60 FPS active, 10 FPS silent

        if (isTauriRuntime() && !inFlight && nowMs - lastPollMs >= pollInterval) {
          inFlight = true;
          lastPollMs = nowMs;
          pollVisualizerBinary()
            .then((frame) => {
              if (frame) {
                latestFrameRef.current = frame;
                const tNow = performance.now();
                if (frame.peakL > 0.0004 || frame.peakR > 0.0004) {
                  lastSignalMs = tNow;
                }
                const nextHud = extractHudMetrics(frame);
                const hudDue = tNow - lastHudMs >= 120;
                if (hudDue) {
                  lastHudMs = tNow;
                }
                setVisHud((prev) => {
                  const volChanged =
                    Math.abs(nextHud.systemVolume - prev.systemVolume) >= 0.005 ||
                    nextHud.systemMuted !== prev.systemMuted;
                  if (!hudDue && !volChanged) return prev;
                  if (
                    !volChanged &&
                    Math.abs(nextHud.lufs - prev.lufs) < 0.1 &&
                    Math.abs(nextHud.peakDb - prev.peakDb) < 0.2 &&
                    Math.abs(nextHud.dosePct - prev.dosePct) < 0.1 &&
                    nextHud.clipping === prev.clipping &&
                    nextHud.hearingWarning === prev.hearingWarning &&
                    nextHud.silenceFreeze === prev.silenceFreeze
                  ) {
                    return prev;
                  }
                  return nextHud;
                });
              }
            })
            .catch(() => {})
            .finally(() => {
              inFlight = false;
            });
        }
        if (nowMs - lastDrawMs >= drawInterval) {
          lastDrawMs = nowMs;
          renderer.render(latestFrameRef.current);
        }
      }
      rafId = requestAnimationFrame(tick);
    };
    rafId = requestAnimationFrame(tick);

    return () => {
      alive = false;
      cancelAnimationFrame(rafId);
      ro.disconnect();
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [isReady]);

  useEffect(() => {
    rendererRef.current?.setMode(visMode);
  }, [visMode]);

  const showError = (err: unknown) => {
    setErrorToast(String(err));
    window.setTimeout(() => setErrorToast(null), 5000);
  };

  const showInfo = (msg: string) => {
    setInfoToast(msg);
    window.setTimeout(() => setInfoToast(null), 5000);
  };

  const handleInstallDriver = async () => {
    if (installingDriver) return;
    setInstallingDriver(true);
    try {
      const snap = await installVirtualDriver();
      const cfg = await getGlobalConfig();
      setSnapshot(snap);
      setConfig(cfg);
      showInfo(
        `ติดตั้ง WHQL Virtual Audio Driver สำเร็จแล้ว (${cfg.virtual_sink_name ?? 'VB-Audio Virtual Cable'})`,
      );
    } catch (e) {
      showError(e);
    } finally {
      setInstallingDriver(false);
    }
  };

  const handleToggleBypass = async () => {
    if (!config) return;
    try {
      setConfig(await setGlobalBypass(!config.global_bypass));
    } catch (e) {
      showError(e);
    }
  };

  const handleToggleTestSignal = async () => {
    if (!snapshot) return;
    try {
      const next = await setTestSignal(!snapshot.test_signal_active);
      setSnapshot((s) => (s ? { ...s, test_signal_active: next } : s));
    } catch (e) {
      showError(e);
    }
  };

  const handleChangeMode = async (mode: EngineMode, sinkId: string | null) => {
    try {
      setConfig(await setEngineMode(mode, sinkId));
      setSnapshot(await getEngineSnapshot());
    } catch (e) {
      showError(e);
    }
  };

  const handleSetPriority = async (ids: string[]) => {
    try {
      setConfig(await setDevicePriority(ids));
      setSnapshot(await getEngineSnapshot());
    } catch (e) {
      showError(e);
    }
  };

  const handleUpdateDeviceProfile = async (profile: DeviceProfile) => {
    try {
      setConfig(await updateDeviceProfile(profile));
    } catch (e) {
      showError(e);
    }
  };

  const handleUpdateAppRule = async (rule: AppRule) => {
    try {
      setConfig(await updateAppRule(rule));
      setSnapshot(await getEngineSnapshot());
    } catch (e) {
      showError(e);
    }
  };

  const handleUpdateMasterAutoeq = async (autoeq: AutoEqRealtimeConfig) => {
    try {
      setConfig(await updateMasterAutoeq(autoeq));
    } catch (e) {
      showError(e);
    }
  };

  const handleCommitLearnedRef = async () => {
    try {
      setConfig(await commitLearnedReference());
    } catch (e) {
      showError(e);
    }
  };

  const handleUpdateMic = async (mic: MicChainConfig) => {
    try {
      setConfig(await updateMicConfig(mic));
    } catch (e) {
      showError(e);
    }
  };

  const handleSaveSettings = async (params: {
    destroyWebviewOnClose: boolean;
    startWithWindows: boolean;
    startMinimized: boolean;
    hearingSafety: HearingSafetyConfig;
    hotkeys: HotkeyConfig;
  }) => {
    try {
      setConfig(await updateGlobalSettings(params));
    } catch (e) {
      showError(e);
    }
  };

  const handleSaveProAudio = async (params: {
    resamplerQuality: ResamplerQuality;
    foregroundAutoswitchEnabled: boolean;
    foregroundRules: AutoSwitchRule[];
  }) => {
    try {
      setConfig(await updateProAudioSettings(params));
      setSnapshot(await getEngineSnapshot());
    } catch (e) {
      showError(e);
    }
  };

  const handleResetDose = async () => {
    try {
      await resetHearingDose();
      setVisHud((h) => ({ ...h, dosePct: 0, hearingWarning: false }));
    } catch (e) {
      showError(e);
    }
  };

  const handleSetMasterVolume = async (vol: number) => {
    const clamped = Math.max(0, Math.min(1, vol));
    setVisHud((h) => ({
      ...h,
      systemVolume: clamped,
      systemMuted: clamped > 0.001 && h.systemMuted ? false : h.systemMuted,
    }));
    try {
      const snap = await setSystemMasterVolume(clamped);
      setSnapshot(snap);
    } catch (e) {
      showError(e);
    }
  };

  const handleSetMasterMute = async (muted: boolean) => {
    setVisHud((h) => ({ ...h, systemMuted: muted }));
    try {
      const snap = await setSystemMasterMute(muted);
      setSnapshot(snap);
    } catch (e) {
      showError(e);
    }
  };

  const handleOpenUrl = async (url: string) => {
    try {
      if (isTauriRuntime()) {
        await openExternalUrl(url);
      } else {
        window.open(url, '_blank', 'noopener,noreferrer');
      }
    } catch (e) {
      showError(e);
    }
  };

  if (!config || !snapshot) {
    return (
      <div
        style={{
          height: '100vh',
          display: 'grid',
          placeItems: 'center',
          color: 'var(--text-secondary)',
        }}
      >
        <div style={{ textAlign: 'center' }}>
          <Activity size={28} style={{ color: 'var(--sig-accent)', marginBottom: 8 }} />
          <div className="mono">Initializing NadaEQ Rust Audio Engine...</div>
        </div>
      </div>
    );
  }

  return (
    <div className="app-shell">
      <TopTransportBar
        config={config}
        snapshot={snapshot}
        visHud={visHud}
        installingDriver={installingDriver}
        appVersion={aboutInfo?.version}
        onOpenAbout={() => setTab('about')}
        onToggleBypass={handleToggleBypass}
        onToggleTestSignal={handleToggleTestSignal}
        onChangeMode={handleChangeMode}
        onInstallDriver={handleInstallDriver}
        onResetDose={handleResetDose}
        onSetMasterVolume={handleSetMasterVolume}
        onSetMasterMute={handleSetMasterMute}
        onMinimizeToTray={() => {
          minimizeToTray().catch(showError);
        }}
      />

      <div className="workspace-body">
        <aside className="side-nav">
          <div className="nav-section-label">Workspace</div>
          <button
            className={`nav-btn ${tab === 'studio' ? 'active' : ''}`}
            onClick={() => setTab('studio')}
          >
            <Sliders size={15} /> EQ & AutoEQ Studio
          </button>
          <button
            className={`nav-btn ${tab === 'fx' ? 'active' : ''}`}
            onClick={() => setTab('fx')}
          >
            <Disc3 size={15} /> ViPER / FX Rack
          </button>
          <button
            className={`nav-btn ${tab === 'spatial' ? 'active' : ''}`}
            onClick={() => setTab('spatial')}
          >
            <Orbit size={15} /> Spatial 7.1 / HRTF
          </button>
          <button
            className={`nav-btn ${tab === 'apps' ? 'active' : ''}`}
            onClick={() => setTab('apps')}
          >
            <AudioLines size={15} /> Per-App Mixer ({snapshot.active_apps.length})
          </button>
          <button
            className={`nav-btn ${tab === 'devices' ? 'active' : ''}`}
            onClick={() => setTab('devices')}
          >
            <Headphones size={15} /> Device Priority & Mirror
          </button>
          <button
            className={`nav-btn ${tab === 'mic' ? 'active' : ''}`}
            onClick={() => setTab('mic')}
          >
            <Mic size={15} /> Mic AI Studio
          </button>

          <div className="nav-section-label" style={{ marginTop: 'auto' }}>
            System
          </div>
          <button
            className={`nav-btn ${tab === 'settings' ? 'active' : ''}`}
            onClick={() => setTab('settings')}
          >
            <Settings size={15} /> Optimization & Hotkeys
          </button>
          <button
            className={`nav-btn ${tab === 'about' ? 'active' : ''}`}
            onClick={() => setTab('about')}
          >
            <Info size={15} /> About & License
          </button>
        </aside>

        <main className="main-stage">
          {errorToast && (
            <div
              className="pill-badge clip"
              style={{ padding: '8px 12px', borderRadius: 'var(--radius-sm)' }}
            >
              {errorToast}
            </div>
          )}
          {infoToast && (
            <div
              className="pill-badge safe"
              style={{ padding: '8px 12px', borderRadius: 'var(--radius-sm)' }}
            >
              {infoToast}
            </div>
          )}

          {/* Always-Live Hardware RGB Scrolling Waveform + Pre/Post Oscilloscope Strip */}
          <section
            className="rack-panel"
            style={{ padding: 10, display: tab === 'about' ? 'none' : undefined }}
          >
            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                marginBottom: 6,
              }}
            >
              <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                <span style={{ fontWeight: 600, fontSize: 12 }}>Real-Time Audio Monitor</span>
                {visHud.silenceFreeze && (
                  <span className="pill-badge accent mono">AutoEQ Silence Freeze</span>
                )}
              </div>
              <div style={{ display: 'flex', gap: 4 }}>
                {(
                  [
                    ['split', 'Split View'],
                    ['rgb_waveform', 'RGB Waveform'],
                    ['oscilloscope', 'Pre/Post Scope'],
                  ] as const
                ).map(([m, label]) => (
                  <button
                    key={m}
                    className={`btn btn-sm ${visMode === m ? 'btn-primary' : ''}`}
                    onClick={() => setVisMode(m)}
                  >
                    {label}
                  </button>
                ))}
              </div>
            </div>
            <div ref={visContainerRef} className="canvas-frame" style={{ height: 104 }}>
              <canvas ref={visCanvasRef} />
            </div>
          </section>

          {/* Unmistakable 1-Click Activation Callout whenever user edits EQ/FX/Spatial in Monitor-Only mode */}
          {config.engine_mode === 'passive_monitor' &&
            (tab === 'studio' || tab === 'fx' || tab === 'spatial') && (
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 12,
                  padding: '9px 14px',
                  borderRadius: 'var(--radius-sm)',
                  background: 'rgba(245, 158, 11, 0.12)',
                  border: '1px solid rgba(245, 158, 11, 0.42)',
                  color: '#fde68a',
                  fontSize: 12,
                }}
              >
                <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                  <Zap size={15} style={{ color: '#fbbf24', flexShrink: 0 }} />
                  <span>
                    <strong>โหมดปัจจุบัน: Monitor + OS Priority</strong> — แสดงกราฟคลื่นเสียงอย่างเดียว
                    เสียงเพลงยังออกลำโพงตรงโดยไม่ผ่าน EQ / ViPER FX / Spatial 7.1
                  </span>
                </div>
                {config.virtual_sink_id ||
                snapshot.devices.some((d) => d.is_virtual_candidate) ? (
                  <button
                    className="btn btn-sm btn-primary"
                    style={{ flexShrink: 0, fontWeight: 600 }}
                    onClick={() => {
                      const sinkId =
                        config.virtual_sink_id ??
                        snapshot.devices.find((d) => d.is_virtual_candidate)?.device_id ??
                        null;
                      if (sinkId) handleChangeMode('active_virtual_sink', sinkId);
                    }}
                  >
                    <Zap size={12} /> เปิดใช้งานปรับแต่งเสียงจริง (Activate Active DSP)
                  </button>
                ) : (
                  <button
                    className="btn btn-sm btn-primary"
                    disabled={installingDriver}
                    style={{ flexShrink: 0, fontWeight: 600 }}
                    onClick={handleInstallDriver}
                  >
                    {installingDriver ? 'Installing Driver...' : 'ติดตั้ง Virtual Driver'}
                  </button>
                )}
              </div>
            )}

          {tab === 'studio' && (
            <EqStudioPanel
              config={config}
              snapshot={snapshot}
              factoryPresets={presets}
              editTarget={editTarget}
              onSelectTarget={setEditTarget}
              onUpdateDeviceProfile={handleUpdateDeviceProfile}
              onUpdateAppRule={handleUpdateAppRule}
              onUpdateMasterAutoeq={handleUpdateMasterAutoeq}
              onCommitLearnedRef={handleCommitLearnedRef}
              systemVolume={visHud.systemVolume}
              systemMuted={visHud.systemMuted}
              onSetMasterVolume={handleSetMasterVolume}
              onSetMasterMute={handleSetMasterMute}
              frameRef={latestFrameRef}
            />
          )}

          {tab === 'fx' && (
            <FxRackPanel
              config={config}
              snapshot={snapshot}
              editTarget={editTarget}
              onSelectTarget={setEditTarget}
              onUpdateDeviceProfile={handleUpdateDeviceProfile}
              onUpdateAppRule={handleUpdateAppRule}
            />
          )}

          {tab === 'spatial' && (
            <SpatialStudioPanel
              config={config}
              snapshot={snapshot}
              selectedDeviceId={editTarget.kind === 'device' ? editTarget.id : ''}
              onSelectDevice={(id) => setEditTarget({ kind: 'device', id })}
              onUpdateDeviceProfile={handleUpdateDeviceProfile}
            />
          )}

          {tab === 'apps' && (
            <AppMixerPanel
              config={config}
              snapshot={snapshot}
              frameRef={latestFrameRef}
              onUpdateAppRule={handleUpdateAppRule}
              onEditAppEq={(exeKey) => {
                setEditTarget({ kind: 'app', exeKey });
                setTab('studio');
              }}
              onEditAppFx={(exeKey) => {
                setEditTarget({ kind: 'app', exeKey });
                setTab('fx');
              }}
              onChangeMode={handleChangeMode}
            />
          )}

          {tab === 'devices' && (
            <DevicePriorityPanel
              config={config}
              snapshot={snapshot}
              installingDriver={installingDriver}
              onSetPriority={handleSetPriority}
              onUpdateDeviceProfile={handleUpdateDeviceProfile}
              onEditDeviceEq={(id) => {
                setEditTarget({ kind: 'device', id });
                setTab('studio');
              }}
              onInstallDriver={handleInstallDriver}
            />
          )}

          {tab === 'mic' && (
            <MicStudioPanel
              config={config}
              snapshot={snapshot}
              onUpdateMic={handleUpdateMic}
            />
          )}

          {tab === 'settings' && (
            <SettingsModal
              config={config}
              snapshot={snapshot}
              factoryPresets={presets}
              onSaveSettings={handleSaveSettings}
              onSaveProAudio={handleSaveProAudio}
              onResetDose={handleResetDose}
            />
          )}

          {tab === 'about' && <AboutPanel about={aboutInfo} onOpenUrl={handleOpenUrl} />}
        </main>
      </div>

      <footer className="status-footer mono">
        <span>
          {snapshot.status_message}
          {snapshot.active_autoswitch_rule ? ` • ${snapshot.active_autoswitch_rule}` : ''}
        </span>
        <span>
          Resampler: {(config.resampler_quality ?? 'fast_cubic').replace('_', ' ').toUpperCase()} •{' '}
          {config.destroy_webview_on_close ? 'Zero-WebView Tray ON' : 'Keep-Alive Tray'}
        </span>
      </footer>
    </div>
  );
};
