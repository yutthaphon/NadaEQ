import type { DeviceStatus, EngineSnapshot, ResamplerQuality } from '../types/nada';
import type { TranslateFn, TranslationKey } from './index';

const PRESET_LABEL_KEYS: Record<string, TranslationKey> = {
  Flat: 'presets.flat',
  'Music Harman': 'presets.musicHarman',
  'Bass Punch': 'presets.bassPunch',
  'FPS Footsteps': 'presets.fpsFootsteps',
  'Vocal Clarity': 'presets.vocalClarity',
  'Cinema Warm': 'presets.cinemaWarm',
  'Late Night': 'presets.lateNight',
  'Broadcast Warm': 'presets.micBroadcast',
  'Streamer Crisp': 'presets.micStreamer',
  'Clean Meeting': 'presets.micClean',
};

/** Localize built-in factory EQ & Mic preset display names without altering canonical stored IDs. */
export function formatPresetName(name: string, t: TranslateFn): string {
  const key = PRESET_LABEL_KEYS[name];
  return key ? t(key) : name;
}

/** Localize synthetic preview bus names while leaving physical hardware device names untouched. */
export function formatDeviceName(
  deviceId: string | null | undefined,
  friendlyName: string,
  t: TranslateFn,
): string {
  if (friendlyName === 'Initializing...') {
    return t('status.initializing');
  }
  if (deviceId === 'master_preview' || friendlyName === 'Studio DSP Bus (Preview)') {
    return t('status.previewBusShort');
  }
  if (friendlyName === 'Studio DSP Bus (Virtual Preview)') {
    return t('status.previewBusFull');
  }
  if (friendlyName === 'Studio DSP Bus') {
    return t('status.previewBusPlain');
  }
  return friendlyName;
}

export function formatDeviceStatus(status: DeviceStatus, t: TranslateFn): string {
  switch (status) {
    case 'active':
      return t('common.active');
    case 'standby':
      return t('common.standby');
    case 'disconnected':
      return t('common.disconnected');
  }
}

export function formatResamplerShort(q: ResamplerQuality | undefined, t: TranslateFn): string {
  switch (q) {
    case 'audiophile_sinc256':
      return t('status.resamplerAudiophile');
    case 'high_sinc128':
      return t('status.resamplerHigh');
    case 'fast_cubic':
    default:
      return t('status.resamplerFast');
  }
}

export function formatEngineStatus(snapshot: EngineSnapshot, t: TranslateFn): string {
  const devName = formatDeviceName(
    snapshot.active_primary_device_id,
    snapshot.active_primary_device_name,
    t,
  );
  if (snapshot.test_signal_active) {
    return t('status.testSignalActive', { device: devName });
  }
  if (snapshot.engine_mode === 'active_virtual_sink') {
    return t('status.activePerAppMode', {
      count: snapshot.active_apps.length,
      device: devName,
    });
  }
  return t('status.monitorPriorityMode', { device: devName });
}

export function formatAutoSwitchLabel(raw: string | null | undefined, t: TranslateFn): string {
  if (!raw) return '';
  if (raw.startsWith('Auto-Switch: ')) {
    return t('status.autoSwitchBadge', { name: raw.slice('Auto-Switch: '.length) });
  }
  return raw;
}

function translateSingleWarning(part: string, t: TranslateFn): string {
  let m = part.match(/^Hotkey '(.+)' could not be registered: (.+)$/);
  if (m) return t('status.warnHotkeyConflict', { shortcut: m[1], detail: m[2] });

  m = part.match(/^Autostart setting could not be updated: (.+)$/);
  if (m) return t('status.warnAutostartUpdate', { detail: m[1] });

  m = part.match(/^Safety Watchdog could not arm \((.+)\); stayed in safe Monitor mode$/);
  if (m) return t('status.warnWatchdogFallback', { detail: m[1] });

  m = part.match(/^Recovered settings from backup after corrupted config\.json \((.+)\)$/);
  if (m) return t('status.warnConfigRecovered', { detail: m[1] });

  m = part.match(
    /^config\.json could not be parsed \((.+)\); backed up corrupt file and loaded safe defaults$/,
  );
  if (m) return t('status.warnConfigCorruptDefaults', { detail: m[1] });

  if (part === 'Restored missing config.json from automatic backup') {
    return t('status.warnConfigRestored');
  }

  m = part.match(/^Could not read config\.json \((.+)\); loaded backup copy$/);
  if (m) return t('status.warnConfigReadBackup', { detail: m[1] });

  m = part.match(/^Could not read config\.json \((.+)\); using safe defaults$/);
  if (m) return t('status.warnConfigReadDefaults', { detail: m[1] });

  if (part === 'GitHub API rate limit reached — please try again later.') {
    return t('status.warnGithubRateLimit');
  }

  m = part.match(/^GitHub returned HTTP (\d+)$/);
  if (m) return t('status.warnGithubHttp', { code: m[1] });

  return part;
}

/** Localize known Rust warning/error strings while preserving unknown technical diagnostics intact. */
export function formatBackendWarning(raw: string | null | undefined, t: TranslateFn): string {
  if (!raw) return '';
  return raw
    .split('; ')
    .map((segment) => translateSingleWarning(segment.trim(), t))
    .join('; ');
}
