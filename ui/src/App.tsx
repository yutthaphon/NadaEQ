import React, { useCallback, useEffect, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import {
  Activity,
  AudioLines,
  Disc3,
  Download,
  Headphones,
  Info,
  Mic,
  Orbit,
  RefreshCw,
  Settings,
  Sliders,
  X,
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
import { useI18n } from './i18n';
import {
  formatAutoSwitchLabel,
  formatBackendWarning,
  formatEngineStatus,
  formatResamplerShort,
} from './i18n/formatters';
import {
  checkForUpdates,
  commitLearnedReference,
  getAppAboutInfo,
  getEngineSnapshot,
  getEngineSnapshotDelta,
  getFactoryPresets,
  getGlobalConfig,
  getInitialTab,
  getUpdateStatus,
  installVirtualDriver,
  isTauriRuntime,
  minimizeToTray,
  openExternalUrl,
  pollVisualizerBinary,
  resetHearingDose,
  setDevicePriority,
  setEngineMode,
  setGlobalBypass,
  setLanguage,
  setRtaActive,
  setSystemMasterMute,
  setSystemMasterVolume,
  setTestSignal,
  setUpdatePreferences,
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
  UpdateCheckResult,
} from './types/nada';

type NavTab = 'studio' | 'fx' | 'spatial' | 'apps' | 'devices' | 'mic' | 'settings' | 'about';
type BootState = 'loading' | 'error' | 'ready';

function isValidNavTab(v: string): v is NavTab {
  return (
    v === 'studio' ||
    v === 'fx' ||
    v === 'spatial' ||
    v === 'apps' ||
    v === 'devices' ||
    v === 'mic' ||
    v === 'settings' ||
    v === 'about'
  );
}

export const App: React.FC = () => {
  const { t, preference, syncFromConfig } = useI18n();
  const tRef = useRef(t);
  tRef.current = t;
  const [tab, setTab] = useState<NavTab>('studio');
  const [visMode, setVisMode] = useState<VisualizerMode>('split');
  const [bootState, setBootState] = useState<BootState>('loading');
  const [bootError, setBootError] = useState<string | null>(null);
  const [bootIpcMissing, setBootIpcMissing] = useState(false);
  const [bootAttempt, setBootAttempt] = useState(0);
  const [config, setConfig] = useState<GlobalConfig | null>(null);
  const [snapshot, setSnapshot] = useState<EngineSnapshot | null>(null);
  const [aboutInfo, setAboutInfo] = useState<AppAboutInfo | null>(null);
  const [updateStatus, setUpdateStatus] = useState<UpdateCheckResult | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [dismissedUpdateBanner, setDismissedUpdateBanner] = useState(false);
  const [presets, setPresets] = useState<EqProfile[]>([]);
  const [editTarget, setEditTarget] = useState<
    { kind: 'device'; id: string } | { kind: 'app'; exeKey: string }
  >({ kind: 'device', id: '' });
  const [errorToast, setErrorToast] = useState<string | null>(null);
  const [warnToast, setWarnToast] = useState<string | null>(null);
  const [infoToast, setInfoToast] = useState<string | null>(null);
  const [installingDriver, setInstallingDriver] = useState(false);
  const [telemetryStale, setTelemetryStale] = useState(false);
  const [visHud, setVisHud] = useState(() => extractHudMetrics(null));

  const visContainerRef = useRef<HTMLDivElement>(null);
  const visCanvasRef = useRef<HTMLCanvasElement>(null);
  const rendererRef = useRef<StudioVisualizerRenderer | null>(null);
  const latestFrameRef = useRef<DecodedVisFrame | null>(null);
  const snapshotSeqRef = useRef<number>(0);
  const lastConfigRevRef = useRef<number>(0);
  const lastWarningRef = useRef<string | null>(null);
  const configRef = useRef<GlobalConfig | null>(null);
  const mutationSeqRef = useRef<number>(0);
  const inFlightMutationsRef = useRef<number>(0);
  const visHudRef = useRef(visHud);
  visHudRef.current = visHud;
  const tabRef = useRef<NavTab>(tab);
  tabRef.current = tab;

  const errorTimerRef = useRef<number | null>(null);
  const warnTimerRef = useRef<number | null>(null);
  const infoTimerRef = useRef<number | null>(null);

  const showError = useCallback((err: unknown) => {
    setErrorToast(String(err));
    if (errorTimerRef.current !== null) window.clearTimeout(errorTimerRef.current);
    errorTimerRef.current = window.setTimeout(() => {
      errorTimerRef.current = null;
      setErrorToast(null);
    }, 6000);
  }, []);

  const showWarning = useCallback((msg: string) => {
    setWarnToast(msg);
    if (warnTimerRef.current !== null) window.clearTimeout(warnTimerRef.current);
    warnTimerRef.current = window.setTimeout(() => {
      warnTimerRef.current = null;
      setWarnToast(null);
    }, 8000);
  }, []);

  const showInfo = useCallback((msg: string) => {
    setInfoToast(msg);
    if (infoTimerRef.current !== null) window.clearTimeout(infoTimerRef.current);
    infoTimerRef.current = window.setTimeout(() => {
      infoTimerRef.current = null;
      setInfoToast(null);
    }, 5000);
  }, []);

  useEffect(() => {
    return () => {
      if (errorTimerRef.current !== null) window.clearTimeout(errorTimerRef.current);
      if (warnTimerRef.current !== null) window.clearTimeout(warnTimerRef.current);
      if (infoTimerRef.current !== null) window.clearTimeout(infoTimerRef.current);
    };
  }, []);

  const commitConfig = useCallback(
    (next: GlobalConfig) => {
      configRef.current = next;
      setConfig(next);
      if (next.language) {
        syncFromConfig(next.language);
      }
    },
    [syncFromConfig],
  );

  const observeSnapshotWarning = useCallback(
    (snap: EngineSnapshot) => {
      const w = snap.last_warning?.trim() || null;
      if (w && w !== lastWarningRef.current) {
        lastWarningRef.current = w;
        showWarning(w);
      } else if (!w) {
        lastWarningRef.current = null;
      }
    },
    [showWarning],
  );

  // Initial state hydration + single-flight Delta EngineSnapshot sync + Backend Tauri event listeners
  useEffect(() => {
    if (!isTauriRuntime()) {
      setBootState('error');
      setBootIpcMissing(true);
      setBootError(null);
      return;
    }

    let alive = true;
    let deltaInFlight = false;
    let configRefreshInFlight = false;
    setBootState('loading');
    setBootIpcMissing(false);
    setBootError(null);

    const loadAll = async () => {
      try {
        const [cfg, delta, fac, initTab, about, cachedUpd] = await Promise.all([
          getGlobalConfig(),
          getEngineSnapshotDelta(0),
          getFactoryPresets(),
          getInitialTab().catch(() => 'studio'),
          getAppAboutInfo().catch(() => null),
          getUpdateStatus().catch(() => null),
        ]);
        if (!alive) return;
        const snap = delta ? delta.snapshot : await getEngineSnapshot();
        if (!alive) return;
        snapshotSeqRef.current = delta?.seq ?? 0;
        lastConfigRevRef.current = snap.config_rev ?? 0;
        commitConfig(cfg);
        setSnapshot(snap);
        observeSnapshotWarning(snap);
        setAboutInfo(about);
        if (cachedUpd) setUpdateStatus(cachedUpd);
        setPresets(fac);
        setVisHud((prev) => ({
          ...prev,
          systemVolume: snap.system_volume ?? prev.systemVolume,
          systemMuted: snap.system_muted ?? prev.systemMuted,
        }));
        if (isValidNavTab(initTab)) {
          setTab(initTab);
        }
        if (snap.active_primary_device_id) {
          setEditTarget((prev) =>
            prev.kind === 'device' && !prev.id
              ? { kind: 'device', id: snap.active_primary_device_id! }
              : prev,
          );
        }
        setBootState('ready');
      } catch (err) {
        if (alive) {
          setBootError(String(err));
          setBootState('error');
        }
      }
    };
    loadAll();

    // Subscribe to backend push events (global hotkeys, tray toggles, single-instance tab focus)
    let unlistenConfig: (() => void) | null = null;
    let unlistenTab: (() => void) | null = null;
    let unlistenUpdate: (() => void) | null = null;

    listen<GlobalConfig>('nada://config-updated', (event) => {
      if (!alive) return;
      if (inFlightMutationsRef.current === 0 && event.payload) {
        commitConfig(event.payload);
      }
    })
      .then((fn) => {
        if (!alive) fn();
        else unlistenConfig = fn;
      })
      .catch(() => {});

    listen<string>('nada://switch-tab', (event) => {
      if (!alive) return;
      if (typeof event.payload === 'string' && isValidNavTab(event.payload)) {
        setTab(event.payload);
      }
    })
      .then((fn) => {
        if (!alive) fn();
        else unlistenTab = fn;
      })
      .catch(() => {});

    listen<UpdateCheckResult>('nada://update-status', (event) => {
      if (!alive) return;
      if (event.payload) {
        setUpdateStatus(event.payload);
      }
    })
      .then((fn) => {
        if (!alive) fn();
        else unlistenUpdate = fn;
      })
      .catch(() => {});

    const timer = window.setInterval(async () => {
      if (!alive || document.visibilityState === 'hidden' || deltaInFlight) return;
      deltaInFlight = true;
      const reqSeq = snapshotSeqRef.current;
      try {
        const delta = await getEngineSnapshotDelta(reqSeq);
        if (!alive || !delta) return;
        if (delta.seq >= snapshotSeqRef.current) {
          snapshotSeqRef.current = delta.seq;
          setSnapshot(delta.snapshot);
          observeSnapshotWarning(delta.snapshot);
          const rev = delta.snapshot.config_rev ?? 0;
          if (
            rev > lastConfigRevRef.current &&
            inFlightMutationsRef.current === 0 &&
            !configRefreshInFlight
          ) {
            lastConfigRevRef.current = rev;
            configRefreshInFlight = true;
            getGlobalConfig()
              .then((freshCfg) => {
                if (alive && inFlightMutationsRef.current === 0) {
                  commitConfig(freshCfg);
                }
              })
              .catch(() => {})
              .finally(() => {
                configRefreshInFlight = false;
              });
          } else if (rev > lastConfigRevRef.current) {
            lastConfigRevRef.current = rev;
          }
        }
      } catch {
        // Transient snapshot poll errors are tolerated while engine restarts
      } finally {
        deltaInFlight = false;
      }
    }, 1000);

    return () => {
      alive = false;
      window.clearInterval(timer);
      unlistenConfig?.();
      unlistenTab?.();
      unlistenUpdate?.();
    };
  }, [bootAttempt, commitConfig, observeSnapshotWarning]);

  const isReady = bootState === 'ready' && Boolean(config && snapshot);

  // Enable 256-bin FFT RTA payload ONLY on the EQ Studio tab (-72% binary IPC bytes on all other tabs!)
  useEffect(() => {
    if (!isReady || !isTauriRuntime()) return;
    setRtaActive(document.visibilityState === 'visible' && tab === 'studio').catch(() => {});
  }, [tab, isReady]);

  // Smart Visualizer Sleep + Adaptive 50/10 Hz Binary IPC + Native VSync (60-240 Hz) Canvas Loop
  useEffect(() => {
    if (!isReady) return;
    const canvas = visCanvasRef.current;
    const container = visContainerRef.current;
    if (!canvas || !container) return;

    const renderer = new StudioVisualizerRenderer(canvas);
    renderer.setMode(visMode);
    renderer.setLabels({
      rgbWaveform: tRef.current('visualizer.canvasRgbLabel'),
      bass: tRef.current('visualizer.canvasBass'),
      mid: tRef.current('visualizer.canvasMid'),
      high: tRef.current('visualizer.canvasHigh'),
      clip: tRef.current('visualizer.canvasClip'),
      scope: tRef.current('visualizer.canvasScopeLabel'),
    });
    rendererRef.current = renderer;

    const syncResize = () => {
      const r = canvas.getBoundingClientRect();
      renderer.resize(r.width, r.height);
    };
    syncResize();
    const ro = new ResizeObserver(syncResize);
    ro.observe(container);

    // Watch display DPI changes when moving window across monitors
    let dprMql: MediaQueryList | null = null;
    const bindDprListener = () => {
      dprMql?.removeEventListener('change', onDprChange);
      dprMql = window.matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`);
      dprMql.addEventListener('change', onDprChange);
    };
    const onDprChange = () => {
      syncResize();
      bindDprListener();
    };
    bindDprListener();

    // Honor prefers-reduced-motion accessibility setting
    const motionMql = window.matchMedia('(prefers-reduced-motion: reduce)');
    let reducedMotion = motionMql.matches;
    const onMotionChange = (e: MediaQueryListEvent) => {
      reducedMotion = e.matches;
    };
    motionMql.addEventListener('change', onMotionChange);

    const onVisibility = () => {
      if (isTauriRuntime()) {
        const visible = document.visibilityState === 'visible';
        setVisualizerActive(visible).catch(() => {});
        setRtaActive(visible && tabRef.current === 'studio').catch(() => {});
      }
    };
    document.addEventListener('visibilitychange', onVisibility);
    if (isTauriRuntime()) {
      setVisualizerActive(document.visibilityState === 'visible').catch(() => {});
      setRtaActive(document.visibilityState === 'visible' && tabRef.current === 'studio').catch(
        () => {},
      );
    }

    let alive = true;
    let rafId = 0;
    let inFlight = false;
    let lastPollMs = 0;
    let lastDrawMs = 0;
    let lastHudMs = 0;
    let lastSignalMs = performance.now();
    let consecutiveFailures = 0;

    const tick = () => {
      if (!alive) return;
      if (document.visibilityState === 'visible') {
        const nowMs = performance.now();
        const isSilentIdle = nowMs - lastSignalMs > 1500;
        const pollInterval = isSilentIdle ? 100 : 20; // 50 Hz active, 10 Hz silent
        // Uncapped native VSync (60–240 Hz) when active, throttled to 10 FPS when silent or reduced-motion
        const drawInterval = reducedMotion || isSilentIdle ? 100 : 0;

        if (isTauriRuntime() && !inFlight && nowMs - lastPollMs >= pollInterval) {
          inFlight = true;
          lastPollMs = nowMs;
          pollVisualizerBinary()
            .then((frame) => {
              if (!alive) return;
              if (consecutiveFailures > 0) {
                consecutiveFailures = 0;
                setTelemetryStale(false);
              }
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
            .catch(() => {
              if (!alive) return;
              consecutiveFailures++;
              if (consecutiveFailures === 5) {
                setTelemetryStale(true);
              }
            })
            .finally(() => {
              inFlight = false;
            });
        }
        if (drawInterval === 0 || nowMs - lastDrawMs >= drawInterval) {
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
      dprMql?.removeEventListener('change', onDprChange);
      motionMql.removeEventListener('change', onMotionChange);
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [isReady]);

  useEffect(() => {
    rendererRef.current?.setMode(visMode);
  }, [visMode]);

  useEffect(() => {
    rendererRef.current?.setLabels({
      rgbWaveform: t('visualizer.canvasRgbLabel'),
      bass: t('visualizer.canvasBass'),
      mid: t('visualizer.canvasMid'),
      high: t('visualizer.canvasHigh'),
      clip: t('visualizer.canvasClip'),
      scope: t('visualizer.canvasScopeLabel'),
    });
  }, [t, isReady]);

  // Sequence-gated optimistic config mutation helper — prevents stale IPC replies from overwriting rapid drags
  const runConfigMutation = useCallback(
    async (
      optimisticPatch: ((cur: GlobalConfig) => GlobalConfig) | null,
      ipcCall: (next: GlobalConfig) => Promise<GlobalConfig>,
      refreshSnapshot = false,
    ) => {
      const base = configRef.current;
      if (!base) return;
      const seq = ++mutationSeqRef.current;
      inFlightMutationsRef.current++;
      const nextOptimistic = optimisticPatch ? optimisticPatch(base) : base;
      if (optimisticPatch) {
        commitConfig(nextOptimistic);
      }
      try {
        const updated = await ipcCall(nextOptimistic);
        if (mutationSeqRef.current === seq) {
          commitConfig(updated);
        }
        if (refreshSnapshot) {
          const snap = await getEngineSnapshot();
          if (mutationSeqRef.current === seq) {
            setSnapshot(snap);
            observeSnapshotWarning(snap);
          }
        }
      } catch (e) {
        showError(e);
        if (mutationSeqRef.current === seq) {
          getGlobalConfig()
            .then((fresh) => {
              if (mutationSeqRef.current === seq) commitConfig(fresh);
            })
            .catch(() => {});
        }
      } finally {
        inFlightMutationsRef.current = Math.max(0, inFlightMutationsRef.current - 1);
      }
    },
    [commitConfig, observeSnapshotWarning, showError],
  );

  const handleInstallDriver = async () => {
    if (installingDriver) return;
    setInstallingDriver(true);
    try {
      const snap = await installVirtualDriver();
      const cfg = await getGlobalConfig();
      setSnapshot(snap);
      observeSnapshotWarning(snap);
      commitConfig(cfg);
      showInfo(
        t('banners.driverInstalledToast', {
          name: cfg.virtual_sink_name ?? 'VB-Audio Virtual Cable',
        }),
      );
    } catch (e) {
      showError(e);
    } finally {
      setInstallingDriver(false);
    }
  };

  const handleChangeLanguage = (lang: string) => {
    syncFromConfig(lang);
    runConfigMutation(
      (cur) => ({ ...cur, language: lang }),
      () => setLanguage(lang),
    );
  };

  const handleToggleBypass = () => {
    runConfigMutation(
      (cur) => ({ ...cur, global_bypass: !cur.global_bypass }),
      (next) => setGlobalBypass(next.global_bypass),
    );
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

  const handleChangeMode = (mode: EngineMode, sinkId: string | null) => {
    runConfigMutation(
      (cur) => ({ ...cur, engine_mode: mode, virtual_sink_id: sinkId }),
      () => setEngineMode(mode, sinkId),
      true,
    );
  };

  const handleSetPriority = (ids: string[]) => {
    runConfigMutation(
      (cur) => ({ ...cur, device_priority: ids }),
      () => setDevicePriority(ids),
      true,
    );
  };

  const handleUpdateDeviceProfile = (profile: DeviceProfile) => {
    runConfigMutation(
      (cur) => ({
        ...cur,
        devices: { ...cur.devices, [profile.device_id]: profile },
      }),
      () => updateDeviceProfile(profile),
    );
  };

  const handleUpdateAppRule = (rule: AppRule) => {
    const key = rule.exe_name.toLowerCase();
    runConfigMutation(
      (cur) => ({
        ...cur,
        app_rules: { ...cur.app_rules, [key]: rule },
      }),
      () => updateAppRule(rule),
      true,
    );
  };

  const handleUpdateMasterAutoeq = (autoeq: AutoEqRealtimeConfig) => {
    runConfigMutation(
      (cur) => ({ ...cur, master_autoeq: autoeq }),
      () => updateMasterAutoeq(autoeq),
    );
  };

  const handleCommitLearnedRef = () => {
    runConfigMutation(null, () => commitLearnedReference());
  };

  const handleUpdateMic = (mic: MicChainConfig) => {
    runConfigMutation(
      (cur) => ({ ...cur, mic }),
      () => updateMicConfig(mic),
    );
  };

  const handleSaveSettings = (params: {
    destroyWebviewOnClose: boolean;
    startWithWindows: boolean;
    startMinimized: boolean;
    hearingSafety: HearingSafetyConfig;
    hotkeys: HotkeyConfig;
  }) => {
    runConfigMutation(
      (cur) => ({
        ...cur,
        destroy_webview_on_close: params.destroyWebviewOnClose,
        start_with_windows: params.startWithWindows,
        start_minimized: params.startMinimized,
        hearing_safety: params.hearingSafety,
        hotkeys: params.hotkeys,
      }),
      () => updateGlobalSettings(params),
      true,
    );
  };

  const handleSaveProAudio = (params: {
    resamplerQuality: ResamplerQuality;
    foregroundAutoswitchEnabled: boolean;
    foregroundRules: AutoSwitchRule[];
  }) => {
    runConfigMutation(
      (cur) => ({
        ...cur,
        resampler_quality: params.resamplerQuality,
        foreground_autoswitch_enabled: params.foregroundAutoswitchEnabled,
        foreground_rules: params.foregroundRules,
      }),
      () => updateProAudioSettings(params),
      true,
    );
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
    const prevVol = visHudRef.current.systemVolume;
    const prevMuted = visHudRef.current.systemMuted;
    setVisHud((h) => ({
      ...h,
      systemVolume: clamped,
      systemMuted: clamped > 0.001 && h.systemMuted ? false : h.systemMuted,
    }));
    try {
      const snap = await setSystemMasterVolume(clamped);
      setSnapshot(snap);
      observeSnapshotWarning(snap);
    } catch (e) {
      setVisHud((h) => ({ ...h, systemVolume: prevVol, systemMuted: prevMuted }));
      showError(e);
    }
  };

  const handleSetMasterMute = async (muted: boolean) => {
    const prevMuted = visHudRef.current.systemMuted;
    setVisHud((h) => ({ ...h, systemMuted: muted }));
    try {
      const snap = await setSystemMasterMute(muted);
      setSnapshot(snap);
      observeSnapshotWarning(snap);
    } catch (e) {
      setVisHud((h) => ({ ...h, systemMuted: prevMuted }));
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

  const handleCheckForUpdates = async () => {
    setCheckingUpdate(true);
    try {
      const res = await checkForUpdates();
      setUpdateStatus(res);
      setDismissedUpdateBanner(false);
      if (res.error) {
        showWarning(t('banners.updateCheckFailed', { error: formatBackendWarning(res.error, t) }));
      } else if (res.update_available && res.latest_version) {
        showInfo(t('banners.updateAvailableToast', { version: res.latest_version }));
      } else {
        showInfo(t('banners.updateLatestToast', { version: res.current_version }));
      }
    } catch (e) {
      showError(e);
    } finally {
      setCheckingUpdate(false);
    }
  };

  const handleToggleAutoCheckUpdates = async (enabled: boolean) => {
    try {
      const updated = await setUpdatePreferences(
        enabled,
        configRef.current?.skipped_update_version ?? null,
      );
      commitConfig(updated);
    } catch (e) {
      showError(e);
    }
  };

  const handleSkipUpdateVersion = async (ver: string) => {
    setDismissedUpdateBanner(true);
    try {
      const updated = await setUpdatePreferences(
        configRef.current?.auto_check_updates ?? true,
        ver,
      );
      commitConfig(updated);
    } catch (e) {
      showError(e);
    }
  };

  if (bootState === 'error') {
    return (
      <div
        style={{
          height: '100vh',
          display: 'grid',
          placeItems: 'center',
          padding: 24,
          color: 'var(--text-secondary)',
        }}
      >
        <div
          className="rack-panel"
          style={{ maxWidth: 480, textAlign: 'center', display: 'flex', flexDirection: 'column', gap: 12 }}
          role="alert"
        >
          <Activity size={28} style={{ color: 'var(--sig-clip)', margin: '0 auto' }} />
          <div style={{ fontWeight: 600, fontSize: 15, color: 'var(--text-primary)' }}>
            {t('boot.cannotConnect')}
          </div>
          <div className="mono" style={{ fontSize: 12, color: 'var(--sig-clip)', wordBreak: 'break-word' }}>
            {bootIpcMissing ? t('boot.ipcUnavailable') : bootError ?? t('common.unknownError')}
          </div>
          <div style={{ display: 'flex', justifyContent: 'center', gap: 8 }}>
            <button
              className="btn btn-primary"
              onClick={() => setBootAttempt((n) => n + 1)}
            >
              <RefreshCw size={13} /> {t('boot.retryConnection')}
            </button>
          </div>
        </div>
      </div>
    );
  }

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
        <div style={{ textAlign: 'center' }} role="status" aria-live="polite">
          <Activity size={28} style={{ color: 'var(--sig-accent)', marginBottom: 8 }} />
          <div className="mono">{t('boot.initializingEngine')}</div>
        </div>
      </div>
    );
  }

  const hasUpdate = !aboutInfo?.is_ms_store && Boolean(updateStatus?.update_available && updateStatus.latest_version);
  const showUpdateBanner =
    hasUpdate &&
    !dismissedUpdateBanner &&
    tab !== 'about' &&
    updateStatus?.latest_version !== (config.skipped_update_version ?? null);

  return (
    <div className="app-shell">
      <TopTransportBar
        config={config}
        snapshot={snapshot}
        visHud={visHud}
        installingDriver={installingDriver}
        telemetryStale={telemetryStale}
        appVersion={aboutInfo?.version}
        updateVersion={hasUpdate ? updateStatus?.latest_version : null}
        languagePref={config.language ?? preference}
        onChangeLanguage={handleChangeLanguage}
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
        <aside className="side-nav" aria-label={t('nav.ariaLabel')}>
          <div className="nav-section-label">{t('nav.sectionWorkspace')}</div>
          <button
            className={`nav-btn ${tab === 'studio' ? 'active' : ''}`}
            aria-current={tab === 'studio' ? 'page' : undefined}
            onClick={() => setTab('studio')}
          >
            <Sliders size={15} /> {t('nav.studio')}
          </button>
          <button
            className={`nav-btn ${tab === 'fx' ? 'active' : ''}`}
            aria-current={tab === 'fx' ? 'page' : undefined}
            onClick={() => setTab('fx')}
          >
            <Disc3 size={15} /> {t('nav.fx')}
          </button>
          <button
            className={`nav-btn ${tab === 'spatial' ? 'active' : ''}`}
            aria-current={tab === 'spatial' ? 'page' : undefined}
            onClick={() => setTab('spatial')}
          >
            <Orbit size={15} /> {t('nav.spatial')}
          </button>
          <button
            className={`nav-btn ${tab === 'apps' ? 'active' : ''}`}
            aria-current={tab === 'apps' ? 'page' : undefined}
            onClick={() => setTab('apps')}
          >
            <AudioLines size={15} /> {t('nav.apps', { count: snapshot.active_apps.length })}
          </button>
          <button
            className={`nav-btn ${tab === 'devices' ? 'active' : ''}`}
            aria-current={tab === 'devices' ? 'page' : undefined}
            onClick={() => setTab('devices')}
          >
            <Headphones size={15} /> {t('nav.devices')}
          </button>
          <button
            className={`nav-btn ${tab === 'mic' ? 'active' : ''}`}
            aria-current={tab === 'mic' ? 'page' : undefined}
            onClick={() => setTab('mic')}
          >
            <Mic size={15} /> {t('nav.mic')}
          </button>

          <div className="nav-section-label" style={{ marginTop: 'auto' }}>
            {t('nav.sectionSystem')}
          </div>
          <button
            className={`nav-btn ${tab === 'settings' ? 'active' : ''}`}
            aria-current={tab === 'settings' ? 'page' : undefined}
            onClick={() => setTab('settings')}
          >
            <Settings size={15} /> {t('nav.settings')}
          </button>
          <button
            className={`nav-btn ${tab === 'about' ? 'active' : ''}`}
            aria-current={tab === 'about' ? 'page' : undefined}
            onClick={() => setTab('about')}
          >
            <Info size={15} /> {t('nav.about')}
            {hasUpdate && (
              <span
                className="pill-badge safe mono"
                style={{ marginLeft: 'auto', fontSize: 9.5, padding: '1px 5px' }}
              >
                {t('nav.newBadge')}
              </span>
            )}
          </button>
        </aside>

        <main className="main-stage">
          {showUpdateBanner && updateStatus?.latest_version && (
            <div className="update-callout-banner" role="status" aria-live="polite">
              <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                <Download size={15} style={{ color: '#34d399', flexShrink: 0 }} />
                <span>
                  <strong>{t('banners.updateTitle', { latest: updateStatus.latest_version })}</strong>{' '}
                  {t('banners.updateSubtitle', { current: updateStatus.current_version })}
                </span>
              </div>
              <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexShrink: 0 }}>
                <button
                  type="button"
                  className="btn btn-sm btn-primary"
                  onClick={() => setTab('about')}
                >
                  {t('banners.updateViewBtn')}
                </button>
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => handleSkipUpdateVersion(updateStatus.latest_version!)}
                >
                  {t('banners.updateSkipBtn')}
                </button>
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => setDismissedUpdateBanner(true)}
                  aria-label={t('banners.updateDismissAria')}
                >
                  <X size={12} />
                </button>
              </div>
            </div>
          )}
          {errorToast && (
            <div
              role="alert"
              aria-live="assertive"
              className="pill-badge clip"
              style={{ padding: '8px 12px', borderRadius: 'var(--radius-sm)' }}
            >
              {formatBackendWarning(errorToast, t)}
            </div>
          )}
          {warnToast && (
            <div
              role="alert"
              aria-live="polite"
              className="pill-badge warn"
              style={{ padding: '8px 12px', borderRadius: 'var(--radius-sm)' }}
            >
              {formatBackendWarning(warnToast, t)}
            </div>
          )}
          {infoToast && (
            <div
              role="status"
              aria-live="polite"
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
                <span style={{ fontWeight: 600, fontSize: 12 }}>{t('visualizer.title')}</span>
                {visHud.silenceFreeze && (
                  <span className="pill-badge accent mono">{t('visualizer.silenceFreeze')}</span>
                )}
                {telemetryStale && (
                  <span className="pill-badge warn mono">{t('visualizer.telemetryStale')}</span>
                )}
              </div>
              <div style={{ display: 'flex', gap: 4 }}>
                {(
                  [
                    ['split', t('visualizer.modeSplit')],
                    ['rgb_waveform', t('visualizer.modeRgb')],
                    ['oscilloscope', t('visualizer.modeScope')],
                  ] as const
                ).map(([m, label]) => (
                  <button
                    key={m}
                    className={`btn btn-sm ${visMode === m ? 'btn-primary' : ''}`}
                    aria-pressed={visMode === m}
                    onClick={() => setVisMode(m)}
                  >
                    {label}
                  </button>
                ))}
              </div>
            </div>
            <div ref={visContainerRef} className="canvas-frame" style={{ height: 104 }}>
              <canvas ref={visCanvasRef} aria-label={t('visualizer.canvasAria')} />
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
                    <strong>{t('banners.passiveTitle')}</strong> — {t('banners.passiveDesc')}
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
                    <Zap size={12} /> {t('banners.passiveActivateBtn')}
                  </button>
                ) : (
                  <button
                    className="btn btn-sm btn-primary"
                    disabled={installingDriver}
                    style={{ flexShrink: 0, fontWeight: 600 }}
                    onClick={handleInstallDriver}
                  >
                    {installingDriver ? t('banners.installingDriver') : t('banners.passiveInstallBtn')}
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
              isMsStore={Boolean(aboutInfo?.is_ms_store)}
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
              languagePref={config.language ?? preference}
              onChangeLanguage={handleChangeLanguage}
              onSaveSettings={handleSaveSettings}
              onSaveProAudio={handleSaveProAudio}
              onToggleAutoCheckUpdates={aboutInfo?.is_ms_store ? undefined : handleToggleAutoCheckUpdates}
              onResetDose={handleResetDose}
            />
          )}

          {tab === 'about' && (
            <AboutPanel
              about={aboutInfo}
              updateStatus={updateStatus}
              isCheckingUpdate={checkingUpdate}
              autoCheckUpdates={config.auto_check_updates ?? true}
              onCheckForUpdates={handleCheckForUpdates}
              onToggleAutoCheck={handleToggleAutoCheckUpdates}
              onOpenUrl={handleOpenUrl}
            />
          )}
        </main>
      </div>

      <footer className="status-footer mono">
        <span>
          {formatEngineStatus(snapshot, t)}
          {snapshot.active_autoswitch_rule
            ? ` • ${formatAutoSwitchLabel(snapshot.active_autoswitch_rule, t)}`
            : ''}
        </span>
        <span>
          {t('status.resamplerLabel', { name: formatResamplerShort(config.resampler_quality, t) })} •{' '}
          {config.destroy_webview_on_close
            ? t('status.trayZeroWebview')
            : t('status.trayKeepAlive')}
        </span>
      </footer>
    </div>
  );
};
