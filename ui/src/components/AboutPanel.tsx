import React, { useEffect, useRef, useState } from 'react';
import {
  Activity,
  AlertCircle,
  Check,
  CheckCircle2,
  Code2,
  Copy,
  Download,
  ExternalLink,
  Globe,
  RefreshCw,
  Scale,
  Sparkles,
  Tag,
  User,
} from 'lucide-react';
import { useI18n, type TranslationKey } from '../i18n';
import { formatBackendWarning } from '../i18n/formatters';
import type { AppAboutInfo, UpdateCheckResult } from '../types/nada';

interface Props {
  about: AppAboutInfo | null;
  updateStatus?: UpdateCheckResult | null;
  isCheckingUpdate?: boolean;
  autoCheckUpdates?: boolean;
  onCheckForUpdates?: () => void;
  onToggleAutoCheck?: (enabled: boolean) => void;
  onOpenUrl: (url: string) => void;
}

const FALLBACK_MIT_LICENSE = `MIT License

Copyright (c) 2026 Yutthaphon Inchaiya

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.`;

const FALLBACK_ABOUT: AppAboutInfo = {
  product_name: 'NadaEQ Studio',
  version: '1.3.4',
  author: 'Yutthaphon Inchaiya',
  copyright: 'Copyright (c) 2026 Yutthaphon Inchaiya',
  license: 'MIT License',
  license_text: FALLBACK_MIT_LICENSE,
  repository_url: 'https://github.com/yutthaphon/NadaEQ',
  website_url: 'https://yutthaphon.github.io/NadaEQ/',
  releases_url: 'https://github.com/yutthaphon/NadaEQ/releases',
  author_url: 'https://github.com/yutthaphon',
  rust_edition: 'Rust 2024',
  tauri_version: '2.13.0',
  arch: 'x86_64',
  is_ms_store: false,
};

const OPEN_SOURCE_CREDITS: {
  name: string;
  license?: string;
  licenseKey?: TranslationKey;
  roleKey: TranslationKey;
}[] = [
  {
    name: 'Tauri v2',
    license: 'MIT / Apache-2.0',
    roleKey: 'about.creditTauriRole',
  },
  {
    name: 'wasapi & rubato 5.1',
    license: 'MIT',
    roleKey: 'about.creditWasapiRole',
  },
  {
    name: 'realfft',
    license: 'MIT / Apache-2.0',
    roleKey: 'about.creditRealfftRole',
  },
  {
    name: 'nnnoiseless (RNNoise)',
    license: 'BSD-3-Clause',
    roleKey: 'about.creditNnnoiselessRole',
  },
  {
    name: 'rtrb & parking_lot',
    license: 'MIT / Apache-2.0',
    roleKey: 'about.creditRtrbRole',
  },
  {
    name: 'VB-Audio Virtual Cable',
    licenseKey: 'about.creditWhqlBadge',
    roleKey: 'about.creditVbcableRole',
  },
];

export const AboutPanel: React.FC<Props> = ({
  about,
  updateStatus = null,
  isCheckingUpdate = false,
  autoCheckUpdates = true,
  onCheckForUpdates,
  onToggleAutoCheck,
  onOpenUrl,
}) => {
  const { t, locale } = useI18n();
  const info = about ?? FALLBACK_ABOUT;
  const [copiedKey, setCopiedKey] = useState<'version' | 'license' | null>(null);
  const copyTimerRef = useRef<number | null>(null);

  const formatSizeMb = (bytes: number | null | undefined) => {
    if (!bytes || bytes <= 0) return '';
    return ` (${(bytes / (1024 * 1024)).toFixed(2)} MB)`;
  };

  const formatCheckedAt = (unixSecs: number | undefined) => {
    if (!unixSecs) return null;
    try {
      const intlLocale = locale === 'th' ? 'th-TH' : 'en-US';
      return new Date(unixSecs * 1000).toLocaleString(intlLocale);
    } catch {
      return null;
    }
  };

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
    };
  }, []);

  const copyText = (key: 'version' | 'license', text: string) => {
    navigator.clipboard
      ?.writeText(text)
      .then(() => {
        setCopiedKey(key);
        if (copyTimerRef.current !== null) {
          window.clearTimeout(copyTimerRef.current);
        }
        copyTimerRef.current = window.setTimeout(() => {
          copyTimerRef.current = null;
          setCopiedKey((cur) => (cur === key ? null : cur));
        }, 1800);
      })
      .catch(() => {});
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      {/* Studio Hardware Nameplate */}
      <section className="rack-panel">
        <div className="about-nameplate">
          <div className="about-brand-hero">
            <div className="about-emblem">
              <Activity size={26} />
            </div>
            <div style={{ minWidth: 0 }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                <h2 style={{ fontSize: 18, fontWeight: 700 }}>{info.product_name}</h2>
                <span className="pill-badge warn mono">v{info.version}</span>
                <span className="pill-badge safe mono">{info.license}</span>
                <span className="pill-badge accent mono">{info.arch.toUpperCase()}</span>
              </div>
              <div className="panel-subtitle" style={{ marginTop: 4 }}>
                {t('about.tagline')}
              </div>
            </div>
          </div>

          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            <button
              className="btn btn-sm btn-primary"
              onClick={() => onOpenUrl(info.repository_url)}
              title={t('about.githubTooltip')}
            >
              <Code2 size={12} /> {t('about.githubBtn')} <ExternalLink size={11} />
            </button>
            <button
              className="btn btn-sm"
              onClick={() => onOpenUrl(info.website_url)}
              title={t('about.websiteTooltip')}
            >
              <Globe size={12} /> {t('about.websiteBtn')} <ExternalLink size={11} />
            </button>
            <button
              className="btn btn-sm"
              onClick={() => onOpenUrl(info.releases_url)}
              title={t('about.releasesTooltip')}
            >
              <Tag size={12} /> {t('about.releasesBtn')} <ExternalLink size={11} />
            </button>
          </div>
        </div>
      </section>

      {/* Software Update Checker Panel */}
      {!info.is_ms_store && (
      <section className="rack-panel">
        <div className="panel-header" style={{ flexWrap: 'wrap', gap: 8 }}>
          <div className="panel-title-group">
            <Sparkles size={15} style={{ color: 'var(--sig-safe)' }} />
            <h3 className="panel-title">{t('about.updatesTitle')}</h3>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
            <label
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 6,
                fontSize: 11.5,
                color: 'var(--text-secondary)',
                cursor: 'pointer',
              }}
            >
              <input
                type="checkbox"
                checked={autoCheckUpdates}
                onChange={(e) => onToggleAutoCheck?.(e.target.checked)}
              />
              <span>{t('about.autoCheckLabel')}</span>
            </label>
            <button
              type="button"
              className="btn btn-sm btn-primary"
              disabled={isCheckingUpdate}
              onClick={() => onCheckForUpdates?.()}
            >
              <RefreshCw size={12} className={isCheckingUpdate ? 'spin-icon' : undefined} />
              {isCheckingUpdate ? t('about.checkingBtn') : t('about.checkNowBtn')}
            </button>
          </div>
        </div>

        <div className="about-spec-list">
          <div className="about-spec-row">
            <span className="about-spec-label">{t('about.statusLabel')}</span>
            <span className="about-spec-value">
              {isCheckingUpdate ? (
                <span className="pill-badge accent mono">{t('about.checkingStatus')}</span>
              ) : updateStatus?.error ? (
                <span className="pill-badge warn" style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
                  <AlertCircle size={11} /> {formatBackendWarning(updateStatus.error, t)}
                </span>
              ) : updateStatus?.update_available && updateStatus.latest_version ? (
                <span className="pill-badge safe mono" style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
                  <Download size={11} /> {t('about.updateAvailableStatus', { version: updateStatus.latest_version })}
                </span>
              ) : updateStatus ? (
                <span className="pill-badge safe" style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
                  <CheckCircle2 size={11} /> {t('about.upToDateStatus', { version: info.version })}
                </span>
              ) : (
                <span className="pill-badge mono">{t('about.idleStatus', { version: info.version })}</span>
              )}
            </span>
          </div>

          {updateStatus && (
            <div className="about-spec-row">
              <span className="about-spec-label">{t('about.versionPairLabel')}</span>
              <span className="about-spec-value mono">
                <span>v{updateStatus.current_version}</span>
                <span style={{ color: 'var(--text-muted)' }}>→</span>
                <span>{updateStatus.latest_version ? `v${updateStatus.latest_version}` : '—'}</span>
                {formatCheckedAt(updateStatus.checked_at_unix) && (
                  <span style={{ fontSize: 10.5, fontWeight: 400, color: 'var(--text-muted)' }}>
                    ({t('about.checkedAt', { time: formatCheckedAt(updateStatus.checked_at_unix) ?? '' })})
                  </span>
                )}
              </span>
            </div>
          )}
        </div>

        {updateStatus?.update_available && (
          <div style={{ marginTop: 10, display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8 }}>
              <div>
                <div style={{ fontWeight: 600, fontSize: 12.5 }}>
                  {updateStatus.release_name ?? `NadaEQ v${updateStatus.latest_version}`}
                </div>
                {updateStatus.published_at && (
                  <div className="panel-subtitle mono">
                    {t('about.publishedAt', { date: updateStatus.published_at.slice(0, 10) })}
                  </div>
                )}
              </div>
              <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                {updateStatus.download_url && (
                  <button
                    type="button"
                    className="btn btn-sm btn-primary"
                    onClick={() => onOpenUrl(updateStatus.download_url!)}
                  >
                    <Download size={12} />{' '}
                    {t('about.downloadSetupBtn', { size: formatSizeMb(updateStatus.asset_size_bytes) })}
                  </button>
                )}
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => onOpenUrl(updateStatus.release_url)}
                >
                  <ExternalLink size={12} /> {t('about.openReleaseBtn')}
                </button>
              </div>
            </div>
            {updateStatus.release_notes && (
              <pre
                className="about-license-box mono"
                style={{ maxHeight: 190, overflowY: 'auto' }}
              >
                {updateStatus.release_notes.trim()}
              </pre>
            )}
          </div>
        )}
      </section>
      )}

      {/* 2-Column Specification & Open-Source Credits */}
      <div className="about-grid">
        {/* Application, Version & Author Spec Card */}
        <section className="rack-panel">
          <div className="panel-header">
            <div className="panel-title-group">
              <User size={15} style={{ color: 'var(--sig-accent)' }} />
              <h3 className="panel-title">{t('about.appInfoTitle')}</h3>
            </div>
          </div>

          <div className="about-spec-list">
            <div className="about-spec-row">
              <span className="about-spec-label">{t('about.versionLabel')}</span>
              <span className="about-spec-value mono">
                v{info.version}
                <button
                  className="btn btn-sm"
                  onClick={() =>
                    copyText(
                      'version',
                      `${info.product_name} v${info.version} (${info.rust_edition}, Tauri v${info.tauri_version}, Windows ${info.arch})`,
                    )
                  }
                  title={t('about.copyVersionTooltip')}
                >
                  {copiedKey === 'version' ? <Check size={11} /> : <Copy size={11} />}
                  {copiedKey === 'version' ? t('common.copied') : t('common.copy')}
                </button>
              </span>
            </div>

            <div className="about-spec-row">
              <span className="about-spec-label">{t('about.authorLabel')}</span>
              <span className="about-spec-value">
                <span>{info.author}</span>
                <button
                  className="btn btn-sm"
                  onClick={() => onOpenUrl(info.author_url)}
                  title={t('about.authorGithubTooltip')}
                >
                  <span className="mono">@yutthaphon</span>
                  <ExternalLink size={11} />
                </button>
              </span>
            </div>

            <div className="about-spec-row">
              <span className="about-spec-label">{t('about.licenseLabel')}</span>
              <span className="about-spec-value">
                <span className="pill-badge safe mono">{info.license}</span>
              </span>
            </div>

            <div className="about-spec-row">
              <span className="about-spec-label">{t('about.copyrightLabel')}</span>
              <span className="about-spec-value mono" style={{ fontWeight: 500 }}>
                {info.copyright}
              </span>
            </div>

            <div className="about-spec-row">
              <span className="about-spec-label">{t('about.runtimeLabel')}</span>
              <span className="about-spec-value mono" style={{ fontWeight: 500, color: 'var(--text-secondary)' }}>
                {info.rust_edition} • Tauri v{info.tauri_version} • React 19 • WASAPI
              </span>
            </div>
          </div>

          <div className="panel-subtitle" style={{ marginTop: 10, lineHeight: 1.55 }}>
            {t('about.mitSummaryLead')}
            <strong>{info.license}</strong>
            {t('about.mitSummaryTail')}
          </div>
        </section>

        {/* Open-Source Components & Credits Card */}
        <section className="rack-panel">
          <div className="panel-header">
            <div className="panel-title-group">
              <Code2 size={15} style={{ color: 'var(--sig-safe)' }} />
              <h3 className="panel-title">{t('about.creditsTitle')}</h3>
            </div>
          </div>

          <div className="about-spec-list">
            {OPEN_SOURCE_CREDITS.map((item) => (
              <div className="about-credit-item" key={item.name}>
                <div style={{ minWidth: 0 }}>
                  <div style={{ fontWeight: 600, fontSize: 12 }}>{item.name}</div>
                  <div className="panel-subtitle">{t(item.roleKey)}</div>
                </div>
                <span className="pill-badge mono" style={{ flexShrink: 0 }}>
                  {item.licenseKey ? t(item.licenseKey) : item.license}
                </span>
              </div>
            ))}
          </div>
        </section>
      </div>

      {/* Full Verbatim MIT License Panel */}
      <section className="rack-panel">
        <div className="panel-header" style={{ flexWrap: 'wrap' }}>
          <div className="panel-title-group">
            <Scale size={15} style={{ color: 'var(--sig-warn)' }} />
            <h3 className="panel-title">{t('about.fullLicenseTitle', { license: info.license })}</h3>
          </div>
          <button
            className="btn btn-sm"
            onClick={() => copyText('license', info.license_text)}
            title={t('about.copyLicenseTooltip')}
          >
            {copiedKey === 'license' ? <Check size={12} /> : <Copy size={12} />}
            {copiedKey === 'license' ? t('about.copiedLicenseBtn') : t('about.copyLicenseBtn')}
          </button>
        </div>
        <pre className="about-license-box mono">{info.license_text.trim()}</pre>
      </section>
    </div>
  );
};
