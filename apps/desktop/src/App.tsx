import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { SpeedGraph } from './components/SpeedGraph';
import { TorrentDetailsModal } from './components/TorrentDetailsModal';
import { AddDownloadModal, type AddDownloadSheetData } from './components/AddDownloadModal';
import { DownloadPropertiesModal } from './components/DownloadPropertiesModal';
import { PendingTransferModal } from './components/PendingTransferModal';
import type {
  AppSettings,
  DownloadCategory,
  DownloadProgress,
  DownloadRequest,
  TorrentDetails,
  TorrentFileInfo,
  TorrentProgress,
} from '../../../packages/shared-types';

type WorkspaceView = 'transfers' | 'media' | 'browser' | 'settings' | 'pair';
type StatusFilter = 'all' | 'downloading' | 'completed' | 'paused' | 'queued' | 'failed';
type EngineFilter = 'all' | 'http' | 'torrent';
type InspectorTab = 'speed' | 'general' | 'controls';

interface StorageStats {
  defaultPath: string;
  freeBytes: number;
  totalBytes: number;
  admBytes: number;
  tempBytes: number;
  tempFilesCount: number;
}

interface TransferFileInfo {
  relativePath: string;
  sizeBytes: number;
  isEmptyDir?: boolean;
}

interface TransferOffer {
  sessionId: string;
  senderName: string;
  files: TransferFileInfo[];
  emptyDirs: string[];
  totalBytes: number;
  mode: string;
  receiverName?: string;
  receiverDefaultDestination?: string;
}

interface TransferPingResult {
  online: boolean;
  authorized: boolean;
  deviceName: string | null;
  error: string | null;
  port: number;
}

interface TransferUiProgress {
  direction: string;
  sessionId: string;
  peerName: string;
  mode: string;
  status: string;
  error: string | null;
  destination: string | null;
  filesTotal: number;
  foldersTotal: number;
  totalBytes: number;
  bytesDone: number;
  fileIndex: number;
  fileCount: number;
  fileName: string;
  fileBytesDone: number;
  fileSize: number;
  speedBps: number;
}

interface NativePickManifest {
  mode: string;
  rootName: string;
  files: { relativePath: string; sizeBytes: number; localPath: string }[];
  emptyDirs: string[];
  totalBytes: number;
}

interface PendingSendPreview {
  source: 'native' | 'web';
  mode: string;
  rootName: string;
  totalBytes: number;
  files: { relativePath: string; sizeBytes: number; file?: File; localPath?: string }[];
  emptyDirs: string[];
}

interface TransferOfferReply {
  sessionId: string | null;
  accepted: boolean;
  destinationPath: string | null;
  receiverName: string | null;
  error: string | null;
}

interface MediaQuality {
  id: string;
  label: string;
  width?: number;
  height?: number;
  bandwidth?: number;
  url: string;
  durationSecs?: number;
  estimatedSizeBytes?: number;
  segmentsCount?: number;
  codecs?: string;
  audioGroup?: string;
}

interface MediaAudioTrack {
  id: string;
  name: string;
  language: string;
  url?: string;
}

interface DrmReport {
  status: string;
  scheme?: string;
  hasPssh: boolean;
  detectedSystems: string[];
  notes: string;
}

interface MediaAnalysis {
  kind: string;
  masterUrl: string;
  qualities: MediaQuality[];
  audioTracks: MediaAudioTrack[];
  subtitleTracks: MediaAudioTrack[];
  segmentsCount: number;
  protection: DrmReport;
  durationSecs?: number;
  estimatedSizeBytes?: number;
}

interface ScannedLink {
  url: string;
  kind: string;
}

interface BrowseLinkItem {
  title: string;
  url: string;
}

interface BrowsePageResult {
  finalUrl: string;
  title: string;
  links: BrowseLinkItem[];
  captured: ScannedLink[];
}

interface BrowserTab {
  id: string;
  title: string;
  url: string;
}

interface CapturedMediaItem {
  url: string;
  kind: string;
  filename: string;
  contentType?: string | null;
  sizeBytes?: number | null;
  quality?: string | null;
  host: string;
  headers: Record<string, string>;
}

interface AdblockState {
  shieldsEnabled: boolean;
  customDomains: string[];
  allowlistedSites: string[];
  blockedCount: number;
}

interface TransferPartInfo {
  part: number;
  offset: number;
  length: number;
}

interface TransferUploadBegin {
  source: "js" | "local";
  parts: TransferPartInfo[];
}

function formatTabTitle(rawUrl: string): string {
  const trimmed = rawUrl.trim();
  if (!trimmed) return 'Start';
  try {
    const u = new URL(trimmed);
    const host = u.hostname.replace(/^www\./, '');
    const path = u.pathname && u.pathname !== '/' ? u.pathname : '';
    return path ? `${host}${path}` : host || trimmed;
  } catch {
    return trimmed;
  }
}

type IconName =
  | 'transfers'
  | 'media'
  | 'browser'
  | 'settings'
  | 'sun'
  | 'moon'
  | 'auto'
  | 'link'
  | 'plus'
  | 'search'
  | 'x'
  | 'pause'
  | 'play'
  | 'retry'
  | 'trash'
  | 'check'
  | 'folder'
  | 'shield'
  | 'copy'
  | 'send'
  | 'list'
  | 'info'
  | 'clock'
  | 'wifi'
  | 'lock'
  | 'refresh'
  | 'file'
  | 'magnet'
  | 'film'
  | 'music'
  | 'archive'
  | 'chevronDown'
  | 'chevronRight'
  | 'arrowLeft'
  | 'arrowRight'
  | 'star'
  | 'download'
  | 'external'
  | 'home'
  | 'monitor'
  | 'route'
  | 'database'
  | 'activity'
  | 'smartphone'
  | 'sliders'
  | 'alert';

const ICON_PATHS: Record<IconName, ReactNode> = {
  transfers: (
    <>
      <path d="M12 3v12" />
      <path d="m7 10 5 5 5-5" />
      <path d="M5 21h14" />
    </>
  ),
  media: (
    <>
      <rect x="3" y="4" width="18" height="16" rx="3" />
      <path d="m10 9 5 3-5 3V9Z" />
    </>
  ),
  browser: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M3 12h18" />
      <path d="M12 3c2.8 2.6 4.2 5.6 4.2 9s-1.4 6.4-4.2 9c-2.8-2.6-4.2-5.6-4.2-9S9.2 5.6 12 3Z" />
    </>
  ),
  settings: (
    <>
      <circle cx="12" cy="12" r="3" />
      <path d="M19.4 15a1.7 1.7 0 0 0 .34 1.87l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.7 1.7 0 0 0-1.87-.34 1.7 1.7 0 0 0-1 1.55V21a2 2 0 1 1-4 0v-.09a1.7 1.7 0 0 0-1.11-1.55 1.7 1.7 0 0 0-1.87.34l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06A1.7 1.7 0 0 0 4.6 15a1.7 1.7 0 0 0-1.55-1H3a2 2 0 1 1 0-4h.09A1.7 1.7 0 0 0 4.6 8.9a1.7 1.7 0 0 0-.34-1.87l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06A1.7 1.7 0 0 0 8.96 4.6H9a1.7 1.7 0 0 0 1-1.55V3a2 2 0 1 1 4 0v.09a1.7 1.7 0 0 0 1 1.55 1.7 1.7 0 0 0 1.87-.34l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06A1.7 1.7 0 0 0 19.4 9v.04a1.7 1.7 0 0 0 1.55 1H21a2 2 0 1 1 0 4h-.09a1.7 1.7 0 0 0-1.51 1Z" />
    </>
  ),
  sun: (
    <>
      <circle cx="12" cy="12" r="4" />
      <path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" />
    </>
  ),
  moon: <path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8Z" />,
  auto: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 3a9 9 0 0 1 0 18Z" fill="currentColor" stroke="none" />
    </>
  ),
  link: (
    <>
      <path d="M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.7 1.7" />
      <path d="M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7" />
    </>
  ),
  plus: <path d="M12 5v14M5 12h14" />,
  search: (
    <>
      <circle cx="11" cy="11" r="7" />
      <path d="m20 20-3.5-3.5" />
    </>
  ),
  x: <path d="M18 6 6 18M6 6l12 12" />,
  pause: (
    <>
      <rect x="6" y="4" width="4" height="16" rx="1" fill="currentColor" stroke="none" />
      <rect x="14" y="4" width="4" height="16" rx="1" fill="currentColor" stroke="none" />
    </>
  ),
  play: <path d="M7 4.5v15l12-7.5-12-7.5Z" fill="currentColor" stroke="none" />,
  retry: (
    <>
      <path d="M3 12a9 9 0 0 1 15.5-6.3L21 8" />
      <path d="M21 3v5h-5" />
      <path d="M21 12a9 9 0 0 1-15.5 6.3L3 16" />
      <path d="M3 21v-5h5" />
    </>
  ),
  trash: (
    <>
      <path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13" />
    </>
  ),
  check: <path d="m5 12 4.5 4.5L19 7" />,
  folder: <path d="M3 6a2 2 0 0 1 2-2h4l2 2.5h8a2 2 0 0 1 2 2V18a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6Z" />,
  shield: <path d="M12 3 4.5 6v5.5c0 4.4 3 8.1 7.5 9.5 4.5-1.4 7.5-5.1 7.5-9.5V6L12 3Z" />,
  copy: (
    <>
      <rect x="9" y="9" width="11" height="11" rx="2" />
      <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
    </>
  ),
  send: (
    <>
      <path d="M21 3 10 14" />
      <path d="M21 3 15 21l-5-7-7-5 18-6Z" />
    </>
  ),
  list: <path d="M8 6h13M8 12h13M8 18h13M3.5 6h.01M3.5 12h.01M3.5 18h.01" />,
  info: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 11v6M12 7.5h.01" />
    </>
  ),
  clock: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 7v5l3 2" />
    </>
  ),
  wifi: (
    <>
      <path d="M2.5 9a15 15 0 0 1 19 0" />
      <path d="M5.5 12.5a10 10 0 0 1 13 0" />
      <path d="M8.5 16a5 5 0 0 1 7 0" />
      <path d="M12 19.5h.01" />
    </>
  ),
  lock: (
    <>
      <rect x="4" y="10" width="16" height="11" rx="2.5" />
      <path d="M8 10V7a4 4 0 0 1 8 0v3" />
    </>
  ),
  refresh: (
    <>
      <path d="M20 11a8 8 0 0 0-14.5-4.4L4 8" />
      <path d="M4 4v4h4" />
      <path d="M4 13a8 8 0 0 0 14.5 4.4L20 16" />
      <path d="M20 20v-4h-4" />
    </>
  ),
  file: (
    <>
      <path d="M6 3h8l4 4v14H6V3Z" />
      <path d="M14 3v4h4" />
    </>
  ),
  magnet: (
    <>
      <path d="M5 4v8a7 7 0 0 0 14 0V4h-4v8a3 3 0 0 1-6 0V4H5Z" />
      <path d="M5 8h4M15 8h4" />
    </>
  ),
  film: (
    <>
      <rect x="3" y="4" width="18" height="16" rx="2.5" />
      <path d="M7 4v16M17 4v16M3 9h4M3 15h4M17 9h4M17 15h4" />
    </>
  ),
  music: (
    <>
      <path d="M9 18V5l11-2v13" />
      <circle cx="6.5" cy="18" r="2.5" />
      <circle cx="17.5" cy="16" r="2.5" />
    </>
  ),
  archive: (
    <>
      <rect x="3" y="4" width="18" height="5" rx="1.5" />
      <path d="M5 9v10a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1V9M10 13h4" />
    </>
  ),
  chevronDown: <path d="m6 9 6 6 6-6" />,
  chevronRight: <path d="m9 6 6 6-6 6" />,
  arrowLeft: (
    <>
      <path d="M19 12H5" />
      <path d="m11 6-6 6 6 6" />
    </>
  ),
  arrowRight: (
    <>
      <path d="M5 12h14" />
      <path d="m13 6 6 6-6 6" />
    </>
  ),
  star: <path d="m12 3 2.7 5.6 6.1.8-4.5 4.3 1.1 6.1L12 17l-5.4 2.8 1.1-6.1-4.5-4.3 6.1-.8L12 3Z" />,
  download: (
    <>
      <path d="M12 4v11" />
      <path d="m7 11 5 5 5-5" />
      <path d="M4 20h16" />
    </>
  ),
  external: (
    <>
      <path d="M14 4h6v6" />
      <path d="M20 4 10 14" />
      <path d="M18 14v4a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4" />
    </>
  ),
  home: (
    <>
      <path d="m3 11 9-8 9 8" />
      <path d="M5 10v10h14V10" />
    </>
  ),
  monitor: (
    <>
      <rect x="3" y="4" width="18" height="12" rx="2" />
      <path d="M9 20h6M12 16v4" />
    </>
  ),
  route: (
    <>
      <circle cx="6" cy="19" r="2.5" />
      <circle cx="18" cy="5" r="2.5" />
      <path d="M8.5 19H15a3.5 3.5 0 0 0 0-7H9a3.5 3.5 0 0 1 0-7h6.5" />
    </>
  ),
  database: (
    <>
      <ellipse cx="12" cy="5.5" rx="8" ry="3" />
      <path d="M4 5.5v6c0 1.7 3.6 3 8 3s8-1.3 8-3v-6" />
      <path d="M4 11.5v6c0 1.7 3.6 3 8 3s8-1.3 8-3v-6" />
    </>
  ),
  activity: <path d="M3 12h4l3-8 4 16 3-8h4" />,
  smartphone: (
    <>
      <rect x="7" y="2.5" width="10" height="19" rx="2.5" />
      <path d="M11 18.5h2" />
    </>
  ),
  sliders: <path d="M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12M20 18h0M14 4v4M8 10v4M16 16v4" />,
  alert: (
    <>
      <path d="M12 3.5 2.5 20h19L12 3.5Z" />
      <path d="M12 10v4M12 17h.01" />
    </>
  ),
};

function Icon({ name, className = 'h-4 w-4' }: { name: IconName; className?: string }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinecap="round"
      strokeLinejoin="round"
      className={className}
      aria-hidden="true"
    >
      {ICON_PATHS[name]}
    </svg>
  );
}

function SettingsCard({
  icon,
  title,
  subtitle,
  action,
  children,
}: {
  icon: IconName;
  title: string;
  subtitle?: string;
  action?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="rounded-2xl border border-[#1E292B] bg-[#12181A] p-4">
      <div className="mb-3.5 flex items-start justify-between gap-2">
        <div className="flex min-w-0 items-center gap-2.5">
          <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-emerald-500/25 bg-emerald-500/10 text-emerald-400">
            <Icon name={icon} className="h-4 w-4" />
          </div>
          <div className="min-w-0">
            <h3 className="text-[13px] font-semibold text-neutral-100">{title}</h3>
            {subtitle && <p className="text-[11px] leading-snug text-neutral-500">{subtitle}</p>}
          </div>
        </div>
        {action && <div className="shrink-0">{action}</div>}
      </div>
      <div className="space-y-3">{children}</div>
    </section>
  );
}

function ToggleRow({
  title,
  subtitle,
  checked,
  onChange,
}: {
  title: string;
  subtitle?: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label className="flex cursor-pointer items-center justify-between gap-3 rounded-xl border border-[#1E292B] bg-[#0B0F10]/60 px-3 py-2.5">
      <div className="min-w-0">
        <div className="text-xs font-medium text-neutral-200">{title}</div>
        {subtitle && <div className="mt-0.5 text-[11px] leading-snug text-neutral-500">{subtitle}</div>}
      </div>
      <input
        type="checkbox"
        checked={checked}
        onChange={(e) => onChange(e.target.checked)}
        className="h-[18px] w-[18px] shrink-0 accent-emerald-500"
      />
    </label>
  );
}

async function copyToClipboard(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // fall through to legacy path
  }
  try {
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.setAttribute('readonly', '');
    ta.style.position = 'fixed';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand('copy');
    document.body.removeChild(ta);
    return ok;
  } catch {
    return false;
  }
}

type UnifiedTransfer =
  | {
      key: string;
      kind: 'http';
      name: string;
      status: string;
      downloadedBytes: number;
      totalBytes?: number;
      speedBytesPerSecond: number;
      percentage: number;
      etaSeconds?: number;
      category: string;
      meta: string;
      error?: string;
      raw: DownloadProgress;
    }
  | {
      key: string;
      kind: 'torrent';
      name: string;
      status: string;
      downloadedBytes: number;
      totalBytes?: number;
      speedBytesPerSecond: number;
      percentage: number;
      etaSeconds?: number;
      category: string;
      meta: string;
      error?: string;
      raw: TorrentProgress;
    };

function formatBytes(bytes?: number): string {
  if (!bytes || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  const idx = Math.min(units.length - 1, Math.floor(Math.log(bytes) / Math.log(1024)));
  return `${(bytes / Math.pow(1024, idx)).toFixed(idx === 0 ? 0 : 1)} ${units[idx]}`;
}

function formatSpeedBps(bps?: number): string {
  if (!bps || bps <= 0) return '0 MB/s';
  const mb = bps / (1024 * 1024);
  if (mb >= 1) return `${mb.toFixed(mb >= 100 ? 0 : 1)} MB/s`;
  return `${(bps / 1024).toFixed(0)} KB/s`;
}

function transferModeLabel(mode: string, files: number, folders: number): string {
  if (mode === 'single') return 'Single File';
  if (mode === 'folder') {
    return `Folder (${files} file${files === 1 ? '' : 's'}, ${folders} folder${folders === 1 ? '' : 's'})`;
  }
  return `Multiple Files (${files})`;
}

function transferModeShort(mode: string): string {
  if (mode === 'single') return 'Single File';
  if (mode === 'folder') return 'Folder';
  return 'Multiple Files';
}

function transferStatusLabel(status: string): string {
  switch (status) {
    case 'waiting':
      return 'Waiting for acceptance';
    case 'transferring':
      return 'Transferring';
    case 'importing':
      return 'Saving to folder';
    case 'completed':
      return 'Completed';
    case 'declined':
      return 'Declined';
    case 'failed':
      return 'Failed';
    default:
      return status;
  }
}

function computeFoldersFromOffer(files: { relativePath: string }[], emptyDirs: string[]): number {
  const dirs = new Set<string>();
  const addAncestors = (p: string) => {
    let cur = p;
    for (;;) {
      const idx = cur.lastIndexOf('/');
      if (idx <= 0) break;
      cur = cur.slice(0, idx);
      dirs.add(cur);
    }
  };
  for (const f of files) addAncestors(f.relativePath);
  for (const d of emptyDirs) {
    dirs.add(d);
    addAncestors(d);
  }
  return dirs.size;
}

function formatEta(sec?: number): string {
  if (sec === undefined || sec === null || !Number.isFinite(sec) || sec < 0) return 'âˆž';
  if (sec < 60) return `${sec}s`;
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  if (m < 60) return `${m}m ${s}s`;
  const h = Math.floor(m / 60);
  return `${h}h ${m % 60}m`;
}

function normalizeStatus(status: string): StatusFilter | 'other' {
  const s = status.toLowerCase();
  if (s === 'downloading' || s === 'connecting' || s === 'analyzing' || s === 'verifying' || s === 'finalizing' || s === 'live') {
    return 'downloading';
  }
  if (s === 'completed' || s === 'seeding' || s === 'finished') return 'completed';
  if (s === 'paused' || s === 'pausing') return 'paused';
  if (s === 'queued' || s === 'initializing' || s === 'checking' || s === 'restoring') return 'queued';
  if (s === 'failed' || s === 'error' || s === 'cancelled') return 'failed';
  return 'other';
}

function cleanMetaText(value?: string | null): string {
  const s = (value ?? '').trim();
  return s && s.toLowerCase() !== 'null' && s.toLowerCase() !== 'undefined' ? s : '';
}

// Never surface app-private Android package paths in user-facing summaries.
function friendlyDestination(path?: string | null): string {
  const p = (path ?? '').trim();
  if (!p) return 'Not set';
  // Show public ADM folder instead of app-private Android/data/... path
  if (/com\.adm\.desktop|\/Android\/data\//i.test(p)) {
    return '/storage/emulated/0/Download/ADM';
  }
  return p;
}

function statusBadgeClass(status: string): string {
  const norm = normalizeStatus(status);
  switch (norm) {
    case 'downloading':
      return 'bg-emerald-500/15 text-emerald-400 border-emerald-500/30';
    case 'completed':
      return 'bg-blue-500/15 text-emerald-400 border-emerald-500/30';
    case 'paused':
      return 'bg-amber-500/15 text-amber-400 border-amber-500/30';
    case 'queued':
      return 'bg-neutral-500/15 text-neutral-300 border-neutral-500/30';
    case 'failed':
      return 'bg-rose-500/15 text-rose-400 border-rose-500/30';
    default:
      return 'bg-neutral-700/40 text-neutral-300 border-neutral-700';
  }
}

export default function App() {
  const [view, setView] = useState<WorkspaceView>('transfers');
  const [downloads, setDownloads] = useState<DownloadProgress[]>([]);
  const [torrents, setTorrents] = useState<TorrentProgress[]>([]);
  const [pendingTorrents, setPendingTorrents] = useState<TorrentProgress[]>([]);
  const [torrentFilesModal, setTorrentFilesModal] = useState<{
    id: number;
    name: string;
    files: TorrentFileInfo[];
  } | null>(null);
  const [torrentDetailsId, setTorrentDetailsId] = useState<number | null>(null);
  const [torrentDetails, setTorrentDetails] = useState<TorrentDetails | null>(null);
  const [torrentDetailsLoading, setTorrentDetailsLoading] = useState(false);
  const [restoringTorrents, setRestoringTorrents] = useState(true);

  useEffect(() => {
    const timer = window.setTimeout(() => setRestoringTorrents(false), 5000);
    return () => window.clearTimeout(timer);
  }, []);

  useEffect(() => {
    if (torrents.length > 0 && restoringTorrents) {
      setRestoringTorrents(false);
    }
  }, [torrents.length, restoringTorrents]);

  const fetchTorrentDetails = useCallback(async (id: number) => {
    try {
      const details = await invoke<TorrentDetails>('get_torrent_details', { id });
      setTorrentDetails(details);
    } catch {
      // Torrent may have been removed or is still initializing
    }
  }, []);

  const openTorrentDetails = useCallback(
    async (id: number) => {
      if (id >= 4294957296) {
        showToast('Torrent metadata is still initializing...');
        return;
      }
      setTorrentDetails(null);
      setTorrentDetailsId(id);
      setTorrentDetailsLoading(true);
      try {
        const details = await invoke<TorrentDetails>('get_torrent_details', { id });
        setTorrentDetails(details);
      } catch (e) {
        setTorrentDetailsId(null);
        setTorrentDetails(null);
        setErrorMsg(String(e));
      } finally {
        setTorrentDetailsLoading(false);
      }
    },
    []
  );

  useEffect(() => {
    if (torrentDetailsId === null) return;
    const interval = window.setInterval(() => {
      void fetchTorrentDetails(torrentDetailsId);
    }, 2000);
    return () => window.clearInterval(interval);
  }, [torrentDetailsId, fetchTorrentDetails]);

  // qBittorrent-style filters & selection
  const [statusFilter, setStatusFilter] = useState<StatusFilter>('all');
  const [engineFilter, setEngineFilter] = useState<EngineFilter>('all');
  const [categoryFilter, setCategoryFilter] = useState<'all' | DownloadCategory>('all');
  const [searchQuery, setSearchQuery] = useState('');
  const [selectedKey, setSelectedKey] = useState<string | null>(null);
  const [inspectorTab, setInspectorTab] = useState<InspectorTab>('speed');
  const [inspectorOpen, setInspectorOpen] = useState(true);

  const [settings, setSettings] = useState<AppSettings>({
    defaultDestination: '',
    maxConcurrentDownloads: 3,
    defaultConnections: 16,
    globalSpeedLimitBps: 0,
    proxyUrl: '',
    backgroundDownloadsEnabled: true,
    liveProgressNotifications: true,
    completionNotifications: true,
  });

  const settingsRef = useRef(settings);
  settingsRef.current = settings;
  const applyPickedFolderRef = useRef<(path: string) => void>(() => {});
  const applyPickedTransferFolderRef = useRef<(path: string) => void>(() => {});
  const folderPickPurposeRef = useRef<'download' | 'transfer'>('download');
  const sendFileInputRef = useRef<HTMLInputElement | null>(null);
  const sendFolderInputRef = useRef<HTMLInputElement | null>(null);
  const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
  const [sendingLocalFiles, setSendingLocalFiles] = useState(false);
  // Device Transfer (Phone <-> PC) state
  const [transferDestination, setTransferDestination] = useState('');
  const [pcTargetName, setPcTargetName] = useState(() => {
    try { return localStorage.getItem('adm_pc_handoff_name') || ''; } catch { return ''; }
  });
  const [transferPing, setTransferPing] = useState<TransferPingResult | null>(null);
  const [transferPingBusy, setTransferPingBusy] = useState(false);
  const [sendPreview, setSendPreview] = useState<PendingSendPreview | null>(null);
  const [sendProgress, setSendProgress] = useState<TransferUiProgress | null>(null);
  const [receiveOffers, setReceiveOffers] = useState<TransferOffer[]>([]);
  const [receiveProgress, setReceiveProgress] = useState<TransferUiProgress | null>(null);
  const [receiveDestinationDraft, setReceiveDestinationDraft] = useState('');
  const [transferPicking, setTransferPicking] = useState(false);
  const [receiveAccepting, setReceiveAccepting] = useState(false);
  const [pendingTransfer, setPendingTransfer] = useState<{
    sessionId: string | null;
    senderName: string;
    fileCount: number;
    totalSize: string;
  } | null>(null);
  const transferCancelRef = useRef<{ sessionId: string | null; cancelled: boolean }>({
    sessionId: null,
    cancelled: false,
  });
  const sendPreviewRef = useRef<PendingSendPreview | null>(null);
  sendPreviewRef.current = sendPreview;

  const [destError, setDestError] = useState<string | null>(null);
  const [urlInput, setUrlInput] = useState('');
  const [customDest, setCustomDest] = useState('');
  const [addingTransfer, setAddingTransfer] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [errorExpanded, setErrorExpanded] = useState(false);
  const [savedNotice, setSavedNotice] = useState(false);
  const [sendingKey, setSendingKey] = useState<string | null>(null);
  const [resettingSettings, setResettingSettings] = useState(false);

  // Media Grabber
  const [mediaUrl, setMediaUrl] = useState('');
  const [mediaAnalysis, setMediaAnalysis] = useState<MediaAnalysis | null>(null);
  const [selectedQualityIdx, setSelectedQualityIdx] = useState(0);
  const [selectedAudioIdx, setSelectedAudioIdx] = useState(-1);
  const [mediaFilename, setMediaFilename] = useState('video.mp4');
  const [mediaStatusMsg, setMediaStatusMsg] = useState<string | null>(null);
  const [mediaBusy, setMediaBusy] = useState(false);

  // Integrated Browser
  const [tabs, setTabs] = useState<BrowserTab[]>(() => {
    try {
      const raw = localStorage.getItem('adm_browser_tabs');
      if (raw) {
        const parsed = JSON.parse(raw);
        if (Array.isArray(parsed)) {
          const restored = parsed
            .filter((t) => t && typeof t.id === 'string')
            .map((t) => ({
              id: String(t.id),
              title: typeof t.title === 'string' ? t.title : 'Start',
              url: typeof t.url === 'string' ? t.url : '',
            }));
          if (restored.length > 0) return restored;
        }
      }
    } catch {
      // ignore malformed stored tabs
    }
    return [{ id: 'tab-1', title: 'Start', url: '' }];
  });
  const [activeTabId, setActiveTabId] = useState(() => {
    try {
      const saved = localStorage.getItem('adm_browser_active_tab');
      if (saved) {
        const raw = localStorage.getItem('adm_browser_tabs');
        const parsed = raw ? JSON.parse(raw) : null;
        if (Array.isArray(parsed) && parsed.some((t) => t && t.id === saved)) return saved;
      }
    } catch {
      // ignore
    }
    return 'tab-1';
  });
  const activeTabIdRef = useRef(activeTabId);
  activeTabIdRef.current = activeTabId;
  const [browserUrl, setBrowserUrl] = useState('');
  const [bookmarks, setBookmarks] = useState<string[]>(['https://example.com']);
  const [history, setHistory] = useState<string[]>([]);
  const [privateMode, setPrivateMode] = useState(false);
  const [adblockState, setAdblockState] = useState<AdblockState>({
    shieldsEnabled: true,
    customDomains: [],
    allowlistedSites: [],
    blockedCount: 0,
  });
  const shieldsEnabled = adblockState.shieldsEnabled;
  const shieldsBlocked = adblockState.blockedCount;
  const [historySearch, setHistorySearch] = useState('');
  const [scannedLinks, setScannedLinks] = useState<CapturedMediaItem[]>([]);
  const [scanning, setScanning] = useState(false);
  const [browseResult, setBrowseResult] = useState<BrowsePageResult | null>(null);
  const [showCapturedDrawer, setShowCapturedDrawer] = useState(false);
  const [showBrowserMenu, setShowBrowserMenu] = useState(false);
  const [browserMenuPanel, setBrowserMenuPanel] = useState<'menu' | 'bookmarks' | 'history'>('menu');
  const [browserPaneActive, setBrowserPaneActive] = useState(false);
  const browserPaneRef = useRef<HTMLDivElement | null>(null);
  const openAddSheetFromCaptureRef = useRef<(item: CapturedMediaItem) => Promise<void>>(async () => {});
  const touchStartRef = useRef<{ x: number; y: number } | null>(null);
  const [showCategoryDrawer, setShowCategoryDrawer] = useState(false);
  const [addSheetData, setAddSheetData] = useState<AddDownloadSheetData | null>(null);
  const [propertiesItem, setPropertiesItem] = useState<DownloadProgress | null>(null);
  const [storageStats, setStorageStats] = useState<StorageStats | null>(null);
  const [speedHistory, setSpeedHistory] = useState<number[]>(() => Array(60).fill(0));
  const [toastMsg, setToastMsg] = useState<string | null>(null);
  const isAndroid =
    typeof navigator !== 'undefined' &&
    (/android/i.test(navigator.userAgent) || settings.defaultDestination.startsWith('/storage/'));
  const showToast = useCallback((msg: string) => {
    setToastMsg(msg);
    setTimeout(() => setToastMsg((prev) => (prev === msg ? null : prev)), 2500);
  }, []);
  const [showFiltersModal, setShowFiltersModal] = useState(false);
  const [manualHostInput, setManualHostInput] = useState('');
  const [captureFilter, setCaptureFilter] = useState<'all' | 'video' | 'audio' | 'documents' | 'subtitles' | 'torrents'>('all');
  const [captureEnabledTypes, setCaptureEnabledTypes] = useState<{
    video: boolean;
    audio: boolean;
    documents: boolean;
    subtitles: boolean;
    torrents: boolean;
  }>(() => {
    try {
      const raw = localStorage.getItem('adm_capture_types');
      if (raw) return { video: true, audio: true, documents: true, subtitles: true, torrents: true, ...JSON.parse(raw) };
    } catch {}
    return { video: true, audio: true, documents: true, subtitles: true, torrents: true };
  });
  const [selectedCapturedUrls, setSelectedCapturedUrls] = useState<string[]>([]);
  const [qualityPickerItem, setQualityPickerItem] = useState<CapturedMediaItem | null>(null);
  const [qualityPickerAnalysis, setQualityPickerAnalysis] = useState<MediaAnalysis | null>(null);
  const [qualityPickerLoading, setQualityPickerLoading] = useState(false);
  const [qpSelectedQualityIdx, setQpSelectedQualityIdx] = useState(0);
  const [qpSelectedAudioIdx, setQpSelectedAudioIdx] = useState(-1);
  const [qpSelectedSubtitleIdxs, setQpSelectedSubtitleIdxs] = useState<number[]>([]);
  const [desktopSite, setDesktopSite] = useState(false);
  const [showBrowserTabsModal, setShowBrowserTabsModal] = useState(false);
  const [showFindInPage, setShowFindInPage] = useState(false);
  const [findQuery, setFindQuery] = useState('');
  const [handoffStatus, setHandoffStatus] = useState<{
    enabled: boolean;
    port: number;
    token: string;
    localIps: string[];
    deviceName?: string;
    transferDestination?: string;
  } | null>(null);
  const [pcTargetHost, setPcTargetHost] = useState(() => {
    try { return localStorage.getItem('adm_pc_handoff_target') || ''; } catch { return ''; }
  });
  const [pcTargetToken, setPcTargetToken] = useState(() => {
    try { return localStorage.getItem('adm_pc_handoff_token') || ''; } catch { return ''; }
  });
  const pcTargetHostRef = useRef(pcTargetHost);
  pcTargetHostRef.current = pcTargetHost;
  const pcTargetTokenRef = useRef(pcTargetToken);
  pcTargetTokenRef.current = pcTargetToken;
  const [dataUsage, setDataUsage] = useState<{
    wifiBytesToday: number;
    cellularBytesToday: number;
    wifiBytesMonth: number;
    cellularBytesMonth: number;
  } | null>(null);

  const [themeMode, setThemeMode] = useState<'system' | 'dark' | 'light'>(() => {
    try {
      const saved = localStorage.getItem('adm_theme');
      return saved === 'light' || saved === 'dark' || saved === 'system' ? saved : 'system';
    } catch {
      return 'system';
    }
  });
  const [systemPrefersLight, setSystemPrefersLight] = useState(() =>
    typeof window !== 'undefined' && window.matchMedia?.('(prefers-color-scheme: light)').matches
  );

  useEffect(() => {
    if (typeof window === 'undefined' || !window.matchMedia) return;
    const mq = window.matchMedia('(prefers-color-scheme: light)');
    const onChange = (e: MediaQueryListEvent) => setSystemPrefersLight(e.matches);
    mq.addEventListener('change', onChange);
    return () => mq.removeEventListener('change', onChange);
  }, []);

  useEffect(() => {
    if (view !== 'settings' || !isTauri) return;
    void refreshStorageStats();
    invoke<typeof dataUsage>('get_data_usage').then(setDataUsage).catch(() => {});
    invoke<typeof handoffStatus>('get_handoff_status').then(setHandoffStatus).catch(() => {});
  }, [view]);

  // Refresh LAN IPs when Receive toggles ON or Settings/Transfer opens
  useEffect(() => {
    if (!isTauri) return;
    const refreshLocalIps = async () => {
      try {
        const status = await invoke<typeof handoffStatus>('get_handoff_status');
        setHandoffStatus(status);
      } catch (err) {
        setErrorMsg(String(err));
      }
    };
    // Run on view change to settings or transfers
    if (view === 'settings' || view === 'transfers') {
      refreshLocalIps();
    }
  }, [view, isTauri]);

  const resolvedTheme = themeMode === 'system' ? (systemPrefersLight ? 'light' : 'dark') : themeMode;

  useEffect(() => {
    document.documentElement.dataset.theme = resolvedTheme;
    try {
      localStorage.setItem('adm_theme', themeMode);
    } catch {
      // ignore storage quota errors
    }
  }, [resolvedTheme, themeMode]);

  const lastTorrentSigRef = useRef('');

  // Keep the dedicated transfer destination in sync with saved settings / receiver status.
  useEffect(() => {
    const td = (settings.transferDestination || '').trim();
    if (td) setTransferDestination(td);
  }, [settings.transferDestination]);
  useEffect(() => {
    const td = (handoffStatus?.transferDestination || '').trim();
    if (td) setTransferDestination((prev) => prev || td);
  }, [handoffStatus?.transferDestination]);

  const runTransferPing = useCallback(
    async (hostArg?: string, tokenArg?: string) => {
      if (!isTauri) return;
      const host = (hostArg ?? pcTargetHostRef.current).trim();
      const token = (tokenArg ?? pcTargetTokenRef.current).trim();
      if (!host || !token) {
        setTransferPing(null);
        return;
      }
      setTransferPingBusy(true);
      try {
        const res = await invoke<TransferPingResult>('transfer_ping', { host, token, port: null });
        setTransferPing(res);
        if (res.online && res.authorized && res.deviceName) {
          const foundName = res.deviceName;
          setPcTargetName((prev) => {
            if (prev.trim()) return prev;
            try {
              localStorage.setItem('adm_pc_handoff_name', foundName);
            } catch {
              // ignore
            }
            return foundName;
          });
        }
      } catch (err) {
        setTransferPing({
          online: false,
          authorized: false,
          deviceName: null,
          error: err instanceof Error ? err.message : String(err),
          port: 47832,
        });
      } finally {
        setTransferPingBusy(false);
      }
    },
    [isTauri]
  );

  // Live Online / Reachable indicator for the paired target device.
  useEffect(() => {
    if (!isTauri || view !== 'settings') return;
    if (!pcTargetHost.trim() || !pcTargetToken.trim()) {
      setTransferPing(null);
      return;
    }
    void runTransferPing();
    const iv = window.setInterval(() => {
      void runTransferPing();
    }, 5000);
    return () => window.clearInterval(iv);
  }, [isTauri, view, pcTargetHost, pcTargetToken, runTransferPing]);

  useEffect(() => {
    try {
      localStorage.setItem('adm_browser_tabs', JSON.stringify(tabs));
      localStorage.setItem('adm_browser_active_tab', activeTabId);
    } catch {
      // ignore storage quota errors
    }
  }, [tabs, activeTabId]);

  const sliderSaveTimerRef = useRef<number | null>(null);

  useEffect(() => {
    if (!isTauri) return;
    const syncBounds = () => {
      const visible =
        view === 'browser' &&
        browserPaneActive &&
        !showCapturedDrawer &&
        !showBrowserMenu &&
        !showFiltersModal &&
        !showBrowserTabsModal &&
        window.innerWidth >= 768;
      const rect = browserPaneRef.current?.getBoundingClientRect();
      invoke('set_browser_bounds', {
        x: rect ? rect.left : 16,
        y: rect ? rect.top : 160,
        width: rect ? rect.width : 800,
        height: rect ? rect.height : 500,
        visible,
      }).catch(() => {});
    };
    syncBounds();
    const ro = browserPaneRef.current ? new ResizeObserver(syncBounds) : null;
    if (ro && browserPaneRef.current) ro.observe(browserPaneRef.current);
    window.addEventListener('resize', syncBounds);
    return () => {
      ro?.disconnect();
      window.removeEventListener('resize', syncBounds);
    };
  }, [isTauri, view, browserPaneActive, showCapturedDrawer, showBrowserMenu, showFiltersModal, showBrowserTabsModal, tabs.length]);

  const refreshDownloads = useCallback(async () => {
    if (!isTauri) return;
    const list = await invoke<DownloadProgress[]>('list_downloads');
    setDownloads(list);
  }, [isTauri]);

  const refreshTorrents = useCallback(async () => {
    if (!isTauri) return;
    const list = await invoke<TorrentProgress[]>('list_torrents');
    const sig = list
      .map(
        (t) =>
          `${t.id}:${t.status}:${t.downloadedBytes}:${t.totalBytes}:${t.percentage}:${t.speedBytesPerSecond}:${t.uploadSpeedBytesPerSecond ?? 0}:${t.peersConnected ?? 0}:${t.peersLive ?? 0}:${t.peersSeen ?? 0}:${t.seeders ?? 0}:${t.elapsedSeconds ?? 0}:${t.metadataBytesReceived ?? 0}:${t.metadataBytesTotal ?? 0}:${t.name}:${t.error ?? ''}`
      )
      .join('|');
    if (sig !== lastTorrentSigRef.current) {
      lastTorrentSigRef.current = sig;
      const pending = list.filter((t) => t.id >= 4294957296 || t.status === 'initializing');
      const active = list.filter((t) => t.id < 4294957296 && t.status !== 'initializing');
      setTorrents(active);
      setPendingTorrents(pending);
    }
  }, [isTauri]);

  const queueUrlRef = useRef<(rawUrl: string) => Promise<void>>(async () => {});

  useEffect(() => {
    if (!isTauri) return;
    refreshDownloads().catch((e) => setErrorMsg(String(e)));
    refreshTorrents().catch(() => {});
    invoke<AppSettings>('get_settings')
      .then(setSettings)
      .catch((e) => setErrorMsg(String(e)));
    invoke<AdblockState>('get_adblock_state')
      .then(setAdblockState)
      .catch(() => {});
    invoke<CapturedMediaItem[]>('list_captured_media')
      .then((items) => {
        if (items.length > 0) setScannedLinks(items);
      })
      .catch(() => {});
    invoke<[string, string][]>('list_bookmarks')
      .then((rows) => {
        if (rows.length > 0) setBookmarks(rows.map(([u]) => u));
      })
      .catch(() => {});
    invoke<[string, string][]>('list_history')
      .then((rows) => {
        if (rows.length > 0) {
          setHistory(
            rows
              .map(([u]) => u)
              .filter((u) => /^https?:\/\//i.test(u))
          );
        }
      })
      .catch(() => {});

    const unlistenProgress = listen<DownloadProgress>('download-progress', (event) => {
      const updated = event.payload;
      setDownloads((prev) => {
        const idx = prev.findIndex((d) => d.id === updated.id);
        if (idx >= 0) {
          const copy = [...prev];
          copy[idx] = updated;
          return copy;
        }
        return [updated, ...prev];
      });
    });

    // Normalize URL for comparison: lowercase, strip query string and fragment
    function normalizeCapturedUrl(url: string): string {
      return url.toLowerCase().split('?')[0].split('#')[0];
    }

    const unlistenCapture = listen<CapturedMediaItem>('browser-media-captured', (event) => {
      const captured = event.payload;
      setScannedLinks((prev) =>
        prev.some((x) => normalizeCapturedUrl(x.url) === normalizeCapturedUrl(captured.url))
          ? prev
          : [captured, ...prev]
      );
    });

    const unlistenBrowserDl = listen<CapturedMediaItem>('browser-download-requested', (event) => {
      const raw = event.payload;
      if (!raw || typeof raw.url !== 'string' || !raw.url.trim()) return;
      const isTorrentItem =
        raw.kind === 'torrent' ||
        /^magnet:/i.test(raw.url) ||
        /\.torrent(\?|#|$)/i.test(raw.url);
      let host = raw.host || '';
      if (!host) {
        try {
          host = new URL(raw.url).hostname;
        } catch {
          host = '';
        }
      }
      const item: CapturedMediaItem = {
        ...raw,
        kind: isTorrentItem ? 'torrent' : raw.kind,
        host,
        filename: cleanMetaText(raw.filename) || guessFilenameFromUrl(raw.url) || 'download',
        headers: raw.headers || {},
      };
      setShowCapturedDrawer(false);
      setAddSheetData(null);
      setQualityPickerItem(null);
      setQualityPickerAnalysis(null);
      setView('transfers');
      void openAddSheetFromCaptureRef
        .current(item)
        .catch((err) => setErrorMsg(err instanceof Error ? err.message : String(err)));
    });

    const unlistenMagnet = listen<string>('browser-magnet-captured', (event) => {
      // Magnet / .torrent clicks never auto-download: open the AddDownloadModal
      // pre-filled so the user can pick name, location and Add or Start.
      const raw = (event.payload || '').trim();
      if (!raw) return;
      const low = raw.toLowerCase();
      const isTorrent = low.startsWith('magnet:') || low.split(/[?#]/)[0].endsWith('.torrent');
      let host = '';
      try {
        host = low.startsWith('magnet:') ? 'magnet' : new URL(raw).hostname;
      } catch {
        host = '';
      }
      const tail = raw.split(/[?#]/)[0].split('/').pop() || '';
      let filename = 'Torrent Download';
      if (!low.startsWith('magnet:') && tail) {
        try {
          filename = decodeURIComponent(tail) || filename;
        } catch {
          filename = tail;
        }
      }
      void openAddSheetFromCaptureRef.current({
        url: raw,
        kind: isTorrent ? 'torrent' : 'unknown',
        filename,
        host,
        headers: {},
      }).catch((err) => setErrorMsg(String(err)));
      setView('transfers');
      setEngineFilter('torrent');
    });

    const unlistenShield = listen<number>('browser-shield-blocked', (event) => {
      const total = typeof event.payload === 'number' ? event.payload : 0;
      setAdblockState((prev) => ({
        ...prev,
        blockedCount: total > 0 ? total : prev.blockedCount + 1,
      }));
    });

    const unlistenTorrentErr = listen<string>('torrent-error', (event) => {
      setErrorMsg(event.payload);
      refreshTorrents().catch(() => {});
    });

    const unlistenHandoff = listen<{ url: string; filename?: string | null }>(
      'handoff-received',
      () => {
        showToast('Received a transfer from paired device');
        refreshDownloads().catch(() => {});
        refreshTorrents().catch(() => {});
      }
    );

    const unlistenTransferOffer = listen<TransferOffer>('transfer-offer-received', (event) => {
      const offer = event.payload;
      if (!offer || !offer.sessionId) return;
      setReceiveOffers((prev) => [offer, ...prev.filter((o) => o.sessionId !== offer.sessionId)]);
      setReceiveDestinationDraft((prev) => prev || offer.receiverDefaultDestination || '');
      showToast(`Incoming transfer from ${offer.senderName || 'another device'}`);
      setPendingTransfer({
        sessionId: offer.sessionId,
        senderName: offer.senderName || 'Unknown',
        fileCount: offer.files.length,
        totalSize: offer.totalBytes > 0 ? formatBytes(offer.totalBytes) : 'Unknown',
      });
    });

    const unlistenReceiveProgress = listen<TransferUiProgress>('transfer-receive-progress', (event) => {
      const p = event.payload;
      if (!p || !p.sessionId) return;
      setReceiveProgress((prev) => {
        if (
          prev &&
          prev.sessionId !== p.sessionId &&
          (prev.status === 'transferring' || prev.status === 'importing')
        ) {
          return prev;
        }
        if (
          prev &&
          prev.sessionId === p.sessionId &&
          p.status === 'failed' &&
          p.bytesDone < prev.bytesDone
        ) {
          return {
            ...p,
            bytesDone: prev.bytesDone,
            fileIndex: prev.fileIndex,
            fileName: prev.fileName,
            fileBytesDone: prev.fileBytesDone,
            fileSize: prev.fileSize,
          };
        }
        return p;
      });
      if (p.status === 'completed') {
        showToast('Transfer completed');
        setReceiveOffers((prev) => prev.filter((o) => o.sessionId !== p.sessionId));
      } else if (p.status === 'failed' || p.status === 'declined') {
        setReceiveOffers((prev) => prev.filter((o) => o.sessionId !== p.sessionId));
      }
    });

    const unlistenSendProgress = listen<TransferUiProgress>('transfer-send-progress', (event) => {
      const p = event.payload;
      if (!p || !p.sessionId) return;
      setSendProgress((prev) => {
        if (
          prev &&
          prev.sessionId === p.sessionId &&
          p.status === 'failed' &&
          p.bytesDone < prev.bytesDone
        ) {
          return {
            ...p,
            bytesDone: prev.bytesDone,
            fileIndex: prev.fileIndex,
            fileName: prev.fileName,
            fileBytesDone: prev.fileBytesDone,
            fileSize: prev.fileSize,
            peerName: prev.peerName || p.peerName,
          };
        }
        return p;
      });
      if (p.status === 'completed' || p.status === 'declined' || p.status === 'failed') {
        setSendingLocalFiles(false);
      }
    });

    const unlistenSafImport = listen<{ sessionId: string; treeUri: string; stageRoot: string }>(
      'transfer-saf-import-request',
      (event) => {
        const payload = event.payload;
        if (!payload || !payload.sessionId) return;
        const bridge = (
          window as unknown as {
            AdmBridge?: { importTransferTree?: (t: string, s: string) => string };
          }
        ).AdmBridge;
        let ok = false;
        let count = 0;
        let err: string | null = null;
        try {
          const res = bridge?.importTransferTree
            ? bridge.importTransferTree(payload.treeUri, payload.stageRoot)
            : 'error: native bridge unavailable';
          if (typeof res === 'string' && res.startsWith('ok')) {
            ok = true;
            count = parseInt(res.split(':')[1] || '0', 10) || 0;
          } else {
            err = typeof res === 'string' ? res.replace(/^error:\s*/i, '') : 'Could not save files to the selected folder';
          }
        } catch (e) {
          err = e instanceof Error ? e.message : String(e);
        }
        invoke('transfer_saf_import_done', {
          sessionId: payload.sessionId,
          ok,
          count,
          error: err,
        }).catch(() => {});
      }
    );

    const torrentPoll = setInterval(() => {
      refreshTorrents().catch(() => {});
    }, 2000);

    return () => {
      clearInterval(torrentPoll);
      unlistenProgress.then((u) => u());
      unlistenCapture.then((u) => u());
      unlistenBrowserDl.then((u) => u());
      unlistenMagnet.then((u) => u());
      unlistenShield.then((u) => u());
      unlistenTorrentErr.then((u) => u());
      unlistenHandoff.then((u) => u());
      unlistenTransferOffer.then((u) => u());
      unlistenReceiveProgress.then((u) => u());
      unlistenSendProgress.then((u) => u());
      unlistenSafImport.then((u) => u());
    };
  }, [isTauri, refreshDownloads, refreshTorrents, showToast]);

  useEffect(() => {
    if (!isTauri) return;
    const unlistenNav = listen<string>('browser-navigated', (event) => {
      const url = event.payload;
      if (!url) return;
      setBrowserUrl(url);
      setScannedLinks([]);
      setSelectedCapturedUrls([]);
      invoke('clear_captured_media').catch(() => {});
      const currentTabId = activeTabIdRef.current;
      setTabs((prev) =>
        prev.map((t) =>
          t.id === currentTabId ? { ...t, url, title: formatTabTitle(url) } : t
        )
      );
      if (!privateMode && /^https?:\/\//i.test(url)) {
        setHistory((prev) => [url, ...prev.filter((h) => h !== url)].slice(0, 30));
        invoke('add_history', { url, title: formatTabTitle(url) }).catch(() => {});
      }
    });
    return () => {
      unlistenNav.then((u) => u());
    };
  }, [isTauri, privateMode]);

  // Normalize an HTTP/stream URL for dedup: lowercase, strip query/fragment,
  // remove /m3/, /hls/, master.txt prefixes, and extract the essential path.
  function normalizeHttpUrl(url: string): string {
    let u = url.toLowerCase().split('?')[0].split('#')[0];
    // Strip /m3/, /hls/, master.txt prefixes and .m3u8/.mpd extensions
    u = u.replace(/^\/m3\//, '/').replace(/^\/hls\//, '/').replace(/master\.txt/, '');
    u = u.replace(/\.m3u8$/i, '').replace(/\.mpd$/i, '');
    // Remove trailing slashes and collapse multiple
    u = u.replace(/\/+$/, '').replace(/\/+/g, '/');
    return u;
  }

  const unifiedTransfers = useMemo<UnifiedTransfer[]>(() => {
    const seen = new Set<string>();
    const httpItems: UnifiedTransfer[] = downloads.map((d) => {
      const normUrl = normalizeHttpUrl(d.url);
      // Dedup by normalized URL: skip if we've already seen this normalized URL
      if (seen.has(normUrl)) return null;
      seen.add(normUrl);
      return {
        key: `http:${d.id}`,
        kind: 'http',
        name: d.filename,
        status: d.status,
        downloadedBytes: d.downloadedBytes,
        totalBytes: d.totalBytes,
        speedBytesPerSecond: d.speedBytesPerSecond || 0,
        percentage: d.percentage ?? 0,
        etaSeconds: d.etaSeconds,
        category: d.category,
        meta: `${d.connections} conn`,
        error: d.error,
        raw: d,
      };
    })
    .filter(Boolean) as UnifiedTransfer[];

    const torrentItems: UnifiedTransfer[] = [...pendingTorrents, ...torrents].map((t) => {
      const remaining =
        t.totalBytes > t.downloadedBytes ? t.totalBytes - t.downloadedBytes : 0;
      const eta =
        t.speedBytesPerSecond > 0 && remaining > 0
          ? Math.floor(remaining / t.speedBytesPerSecond)
          : undefined;
      return {
        key: t.status === 'initializing' ? `torrent-pending:${t.id}` : `torrent:${t.id}`,
        kind: 'torrent',
        name: t.name,
        status: t.status,
        downloadedBytes: t.downloadedBytes,
        totalBytes: t.totalBytes || undefined,
        speedBytesPerSecond: t.speedBytesPerSecond || 0,
        percentage: t.percentage ?? 0,
        etaSeconds: eta,
        category: 'other',
        meta: (() => {
          // Show only real librqbit stats. Elapsed time and metadata X/Y are only
          // meaningful while a torrent is still INITIALIZING/CHECKING; hide them on
          // completed, seeding and paused torrents.
          const parts: string[] = [];
          const live = t.peersLive ?? t.peersConnected ?? 0;
          const seen = t.peersSeen ?? 0;
          const seeders = t.seeders ?? 0;
          const elapsed = t.elapsedSeconds ?? 0;
          const statusKey = (t.status || '').toLowerCase();
          const isInit = statusKey === 'initializing' || statusKey === 'checking' || statusKey === 'restoring';
          const norm = normalizeStatus(t.status);
          const isDoneOrPaused = norm === 'completed' || norm === 'paused';
          if (isInit) {
            parts.push(statusKey === 'checking' || statusKey === 'restoring' ? 'Checking files' : 'Initializing');
          } else if (norm === 'completed') {
            parts.push(statusKey === 'seeding' ? 'Seeding' : '0 peers');
          } else {
            parts.push(`${live} live`);
            if (seen > 0) parts.push(`${seen} seen`);
            if (seeders > 0) parts.push(`${seeders} seeders`);
          }
          if (!isInit && !isDoneOrPaused) {
            if (elapsed > 0) parts.push(`${elapsed}s`);
            const metaTotal = t.metadataBytesTotal ?? 0;
            if (metaTotal > 0) {
              parts.push(`metadata ${formatBytes(t.metadataBytesReceived ?? 0)}/${formatBytes(metaTotal)}`);
            }
          }
          if ((t.uploadSpeedBytesPerSecond ?? 0) > 0 && norm !== 'paused') {
            parts.push(`â†‘ ${formatBytes(t.uploadSpeedBytesPerSecond ?? 0)}/s`);
          }
          return parts.join(' â€¢ ');
        })(),
        error: t.error,
        raw: t,
      };
    });

    return [...torrentItems, ...httpItems];
  }, [downloads, torrents, pendingTorrents]);

  const counts = useMemo(() => {
    const map = {
      all: unifiedTransfers.length,
      downloading: 0,
      completed: 0,
      paused: 0,
      queued: 0,
      failed: 0,
      http: downloads.length,
      torrent: torrents.length + pendingTorrents.length,
    };
    for (const item of unifiedTransfers) {
      const s = normalizeStatus(item.status);
      if (s !== 'other') map[s]++;
    }
    return map;
  }, [unifiedTransfers, downloads.length, torrents.length, pendingTorrents.length]);

  const filteredTransfers = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return unifiedTransfers.filter((item) => {
      if (engineFilter !== 'all' && item.kind !== engineFilter) return false;
      if (statusFilter !== 'all' && normalizeStatus(item.status) !== statusFilter) return false;
      if (categoryFilter !== 'all' && item.category !== categoryFilter) return false;
      if (q && !item.name.toLowerCase().includes(q)) return false;
      return true;
    });
  }, [unifiedTransfers, engineFilter, statusFilter, categoryFilter, searchQuery]);

  const selectedTransfer = useMemo(
    () => unifiedTransfers.find((t) => t.key === selectedKey) ?? null,
    [unifiedTransfers, selectedKey]
  );

  const totalSpeed = useMemo(
    () =>
      unifiedTransfers.reduce((acc, t) => {
        const s = normalizeStatus(t.status);
        return s === 'downloading' ? acc + t.speedBytesPerSecond : acc;
      }, 0),
    [unifiedTransfers]
  );

  const totalSpeedRef = useRef(0);
  totalSpeedRef.current = totalSpeed;
  useEffect(() => {
    const id = setInterval(() => {
      setSpeedHistory((prev) => [...prev.slice(1), totalSpeedRef.current]);
    }, 1000);
    return () => clearInterval(id);
  }, []);

  function guessFilenameFromUrl(rawUrl: string): string {
    try {
      const u = new URL(rawUrl.trim());
      if (u.protocol === 'magnet:') {
        return u.searchParams.get('dn') || 'Torrent Download';
      }
      const seg = decodeURIComponent(u.pathname.split('/').filter(Boolean).pop() || '');
      return seg || '';
    } catch {
      return '';
    }
  }

  async function queueUrl(
    targetUrl: string,
    opts?: { filename?: string; destination?: string; connections?: number }
  ) {
    setErrorMsg(null);
    const trimmed = targetUrl.trim();
    const unquoted = trimmed.replace(/^["']|["']$/g, '').trim();
    const lower = unquoted.toLowerCase();
    const dest = opts?.destination?.trim() || customDest.trim() || undefined;

    if (lower.startsWith('magnet:?') || lower.endsWith('.torrent') || lower.includes('.torrent?')) {
      setAddingTransfer(true);
      try {
        if (isTauri) {
          await invoke<TorrentProgress>('add_torrent', {
            source: unquoted,
            destination: dest ?? null,
          });
          await refreshTorrents();
        }
        setView('transfers');
      } finally {
        setAddingTransfer(false);
      }
      return;
    }

    const request: DownloadRequest = {
      url: unquoted,
      filename: opts?.filename?.trim() || undefined,
      destination: dest,
      connections: opts?.connections ?? settings.defaultConnections,
      priority: 'normal',
    };
    setAddingTransfer(true);
    try {
      if (isTauri) {
        const created = await invoke<DownloadProgress>('create_download', { request });
        setDownloads((prev) => [created, ...prev.filter((d) => d.id !== created.id)]);
        setSelectedKey(`http:${created.id}`);
      }
      setView('transfers');
    } finally {
      setAddingTransfer(false);
    }
  }

  async function handleAddDownload(e: React.FormEvent) {
    e.preventDefault();
    const raw = urlInput.trim();
    if (!raw || addingTransfer) return;
    void refreshStorageStats();
    setAddSheetData({
      url: raw,
      filename: guessFilenameFromUrl(raw),
      destination: customDest.trim() || settings.defaultDestination,
      canResume: true,
    });
  }

  queueUrlRef.current = queueUrl;

  async function handlePauseTransfer(item: UnifiedTransfer) {
    if (!isTauri) return;
    try {
      if (item.kind === 'http') {
        await invoke('pause_download', { id: item.raw.id });
      } else {
        await invoke('pause_torrent', { id: item.raw.id });
        await refreshTorrents();
      }
    } catch (err) {
      setErrorMsg(String(err));
    }
  }

  async function handleResumeTransfer(item: UnifiedTransfer) {
    if (!isTauri) return;
    try {
      if (item.kind === 'http') {
        await invoke('resume_download', { id: item.raw.id });
      } else {
        await invoke('resume_torrent', { id: item.raw.id });
        await refreshTorrents();
      }
    } catch (err) {
      setErrorMsg(String(err));
    }
  }

  async function handleRemoveTransfer(item: UnifiedTransfer, deleteFiles = false) {
    if (!isTauri) return;
    if (deleteFiles && !window.confirm(`Delete "${item.name}" and all downloaded files from disk?`)) {
      return;
    }
    try {
      if (item.kind === 'http') {
        const norm = normalizeStatus(item.status);
        if (norm === 'downloading' || norm === 'queued') {
          await invoke('cancel_download', { id: item.raw.id });
        } else {
          await invoke('delete_download', { id: item.raw.id });
        }
        await refreshDownloads();
      } else {
        await invoke('delete_torrent', { id: item.raw.id, deleteFiles });
        await refreshTorrents();
      }
      if (selectedKey === item.key) setSelectedKey(null);
    } catch (err) {
      setErrorMsg(String(err));
    }
  }

  async function handlePauseAll() {
    if (!isTauri) return;
    try {
      await invoke('pause_all_transfers');
      await refreshDownloads();
      await refreshTorrents();
    } catch (err) {
      setErrorMsg(String(err));
    }
  }

  async function handleResumeAll() {
    if (!isTauri) return;
    try {
      await invoke('resume_all_transfers');
      await refreshDownloads();
      await refreshTorrents();
    } catch (err) {
      setErrorMsg(String(err));
    }
  }

  async function handleClearCompleted() {
    if (!isTauri) return;
    if (!window.confirm('Clear all completed downloads from the list?')) {
      return;
    }
    try {
      await invoke('clear_completed_downloads');
      await refreshDownloads();
      showToast('Cleared completed downloads');
    } catch (err) {
      setErrorMsg(String(err));
    }
  }

  async function refreshStorageStats(): Promise<boolean> {
    if (!isTauri) return false;
    try {
      const stats = await invoke<StorageStats>('get_storage_stats');
      setStorageStats(stats);
      return true;
    } catch (err) {
      setErrorMsg(String(err));
      return false;
    }
  }

  async function handleRetryFailed() {
    if (!isTauri) return;
    try {
      const count = await invoke<number>('retry_failed_downloads');
      await refreshDownloads();
      showToast(count > 0 ? `Retrying ${count} failed download(s)` : 'No failed downloads');
    } catch (err) {
      setErrorMsg(String(err));
    }
  }

  async function handleOpenCompletedFile(item: DownloadProgress) {
    try {
      const win = window as unknown as {
        AdmBridge?: { openFile?: (path: string) => boolean };
      };
      if (win.AdmBridge?.openFile) {
        win.AdmBridge.openFile(item.destination);
        return;
      }
      if (isTauri) {
        await invoke('open_completed_file', { path: item.destination });
      }
    } catch (err) {
      setErrorMsg(String(err));
    }
  }

  async function handleSendToPc(item: UnifiedTransfer) {
    if (item.kind !== 'http') {
      showToast('Only HTTP / media transfers can be sent to a paired PC');
      return;
    }
    const host = pcTargetHost.trim();
    const token = pcTargetToken.trim();
    if (!host || !token) {
      showToast('Set Paired PC IP and token in Settings â†’ Device Transfer first');
      return;
    }
    if (!isTauri || sendingKey) return;
    setSendingKey(item.key);
    try {
      await invoke('send_to_pc_handoff', {
        targetHost: host,
        token,
        payload: {
          url: item.raw.url,
          filename: item.raw.filename || null,
          headers: null,
          isTorrent: false,
        },
      });
      showToast(`Sent "${item.name}" to paired PC`);
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setSendingKey(null);
    }
  }

  function readFileAsBase64(file: Blob): Promise<string> {
    return new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onerror = () => reject(new Error('Could not read file data'));
      reader.onload = () => {
        const result = String(reader.result || '');
        const idx = result.indexOf(',');
        resolve(idx >= 0 ? result.slice(idx + 1) : result);
      };
      reader.readAsDataURL(file);
    });
  }

  function makeTransferSessionId(): string {
    try {
      if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
        return crypto.randomUUID().replace(/-/g, '');
      }
    } catch {
      // ignore
    }
    return `s${Date.now().toString(36)}${Math.random().toString(36).slice(2, 12)}`;
  }

  function manifestToPreview(manifest: NativePickManifest): PendingSendPreview {
    const files = (manifest.files || []).map((f) => ({
      relativePath: f.relativePath,
      sizeBytes: f.sizeBytes,
      localPath: f.localPath,
    }));
    const totalBytes = manifest.totalBytes || files.reduce((sum, f) => sum + f.sizeBytes, 0);
    const mode = manifest.mode === 'single' || manifest.mode === 'folder' ? manifest.mode : files.length === 1 ? 'single' : 'multiple';
    return {
      source: 'native',
      mode,
      rootName: manifest.rootName || '',
      totalBytes,
      files,
      emptyDirs: manifest.emptyDirs || [],
    };
  }

  async function handlePickTransferFiles() {
    if (!isTauri || sendingLocalFiles) return;
    const isWindows = typeof navigator !== 'undefined' && /windows/i.test(navigator.userAgent);
    if (!isWindows) {
      sendFileInputRef.current?.click();
      return;
    }
    setTransferPicking(true);
    try {
      const manifest = await invoke<NativePickManifest>('pick_transfer_send_files');
      setSendPreview(manifestToPreview(manifest));
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      if (!/no files selected/i.test(msg)) showToast(msg);
    } finally {
      setTransferPicking(false);
    }
  }

  async function handlePickTransferFolder() {
    if (!isTauri || sendingLocalFiles) return;
    const isWindows = typeof navigator !== 'undefined' && /windows/i.test(navigator.userAgent);
    if (!isWindows) {
      sendFolderInputRef.current?.click();
      return;
    }
    setTransferPicking(true);
    try {
      const manifest = await invoke<NativePickManifest>('pick_transfer_send_folder');
      setSendPreview(manifestToPreview(manifest));
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      if (!/no folder selected/i.test(msg)) showToast(msg);
    } finally {
      setTransferPicking(false);
    }
  }

  function handleWebFilesPicked(fileList: FileList | null, folder: boolean) {
    const picked = fileList ? Array.from(fileList) : [];
    if (picked.length === 0) return;
    const used = new Map<string, number>();
    let rootName = '';
    const files = picked.map((f) => {
      const relRaw = folder
        ? (f as File & { webkitRelativePath?: string }).webkitRelativePath || f.name
        : f.name;
      let rel = relRaw.replace(/\\/g, '/');
      if (folder && !rootName) {
        rootName = rel.split('/')[0] || '';
      }
      if (!folder) {
        const key = rel.toLowerCase();
        const count = (used.get(key) || 0) + 1;
        used.set(key, count);
        if (count > 1) {
          const dot = rel.lastIndexOf('.');
          rel = dot > 0 ? `${rel.slice(0, dot)} (${count})${rel.slice(dot)}` : `${rel} (${count})`;
        }
      }
      return { relativePath: rel, sizeBytes: f.size, file: f };
    });
    const totalBytes = files.reduce((sum, f) => sum + f.sizeBytes, 0);
    const mode = folder ? 'folder' : files.length === 1 ? 'single' : 'multiple';
    setSendPreview({
      source: 'web',
      mode,
      rootName,
      totalBytes,
      files,
      emptyDirs: [],
    });
  }

  async function handleConfirmSend() {
    const preview = sendPreview;
    if (!preview || preview.files.length === 0) return;
    const host = pcTargetHost.trim();
    const token = pcTargetToken.trim();
    if (!host || !token) {
      showToast('Enter the receiving device IP and pairing code first');
      return;
    }
    if (!isTauri || sendingLocalFiles) return;
    if (!transferPing || !transferPing.online || !transferPing.authorized) {
      showToast('Target device is not reachable â€” check IP and pairing code');
      return;
    }
    // Before-send check: show paired target device info and transfer details
    const modeLabels: { [key: string]: string } = { single: 'Single File', multiple: 'Multiple Files', folder: 'Folder' };
    const modeLabel = modeLabels[preview.mode] || 'Multiple Files';
    const filesCount = preview.files.length;
    const totalSize = preview.totalBytes > 0 ? formatBytes(preview.totalBytes) : '0 B';
    // Build file list string for expandable preview
    const fileListItems = preview.files
      .slice(0, 8)
      .map((f, i) => `${i + 1}. ${f.relativePath.split('/').pop() || f.relativePath}`)
      .join('\n');
    const hasMoreFiles = preview.files.length > 8 ? `\n... + ${preview.files.length - 8} more` : '';
    const transferType = preview.source === 'native' ? 'Native Pick' : 'Web Files';
    const ok = window.confirm(
      `Device Transfer â€” Send ${filesCount} file${filesCount !== 1 ? 's' : ''} (${modeLabel})\n\n` +
        `Target: ${(handoffStatus?.deviceName || '').trim() || (isAndroid ? 'Android Device' : 'ADM Device')}\n` +
        `IP: ${transferPing.online ? 'Connected' : 'Offline'} (port 47832)\n` +
        `Total size: ${totalSize}\n` +
        `Transfer type: ${transferType}\n\n` +
        `Files:\n${fileListItems}${hasMoreFiles}\n\n` +
        `Health check: probing port 47832 on ${host} â€¦\n\n` +
        `This will stream raw binary over Wi-Fi. Continue?`
    );
    if (!ok) {
      setSendingLocalFiles(false);
      return;
    }
    const foldersTotal = computeFoldersFromOffer(
      preview.files.map((f) => ({ relativePath: f.relativePath })),
      preview.emptyDirs
    );
    setSendingLocalFiles(true);
    if (preview.source === 'native') {
      const manifest: NativePickManifest = {
        mode: preview.mode,
        rootName: preview.rootName,
        files: preview.files.map((f) => ({
          relativePath: f.relativePath,
          sizeBytes: f.sizeBytes,
          localPath: f.localPath || '',
        })),
        emptyDirs: preview.emptyDirs,
        totalBytes: preview.totalBytes,
      };
      setSendProgress({
        direction: 'send',
        sessionId: 'starting',
        peerName: pcTargetName.trim() || host,
        mode: preview.mode,
        status: 'waiting',
        error: null,
        destination: null,
        filesTotal: preview.files.length,
        foldersTotal,
        totalBytes: preview.totalBytes,
        bytesDone: 0,
        fileIndex: 0,
        fileCount: preview.files.length,
        fileName: '',
        fileBytesDone: 0,
        fileSize: 0,
        speedBps: 0,
      });
      setSendPreview(null);
      try {
        const sessionId = await invoke<string>('transfer_start_send', {
          host,
          token,
          port: null,
          manifest,
        });
        transferCancelRef.current = { sessionId, cancelled: false };
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        setSendingLocalFiles(false);
        setSendProgress((prev) => (prev ? { ...prev, status: 'failed', error: msg } : prev));
        showToast('Could not start transfer');
      }
      return;
    }
    // JS-driven chunk pump (Android WebView + non-Windows desktop fallback).
    const sessionId = makeTransferSessionId();
    transferCancelRef.current = { sessionId, cancelled: false };
    const offer: TransferOffer = {
      sessionId,
      senderName: (handoffStatus?.deviceName || '').trim() || (isAndroid ? 'Android Device' : 'ADM Device'),
      files: preview.files.map((f) => ({ relativePath: f.relativePath, sizeBytes: f.sizeBytes })),
      emptyDirs: preview.emptyDirs,
      totalBytes: preview.totalBytes,
      mode: preview.mode,
    };
    const peerHint = pcTargetName.trim() || host;
    const baseProgress: TransferUiProgress = {
      direction: 'send',
      sessionId,
      peerName: peerHint,
      mode: preview.mode,
      status: 'waiting',
      error: null,
      destination: null,
      filesTotal: preview.files.length,
      foldersTotal,
      totalBytes: preview.totalBytes,
      bytesDone: 0,
      fileIndex: 0,
      fileCount: preview.files.length,
      fileName: '',
      fileBytesDone: 0,
      fileSize: 0,
      speedBps: 0,
    };
    setSendProgress(baseProgress);
    let baseDone = 0;
    let lastT = typeof performance !== 'undefined' ? performance.now() : Date.now();
    let lastBytes = 0;
    let speed = 0;
    try {
      const reply = await invoke<TransferOfferReply>('transfer_offer_request', {
        host,
        token,
        port: null,
        offer,
        foldersTotal,
      });
      if (!reply.accepted) {
        const err = reply.error || 'Transfer was declined';
        const declined = /declin/i.test(err);
        setSendProgress((prev) => ({
          ...(prev || baseProgress),
          status: declined ? 'declined' : 'failed',
          error: err,
          peerName: reply.receiverName || prev?.peerName || peerHint,
        }));
        setSendingLocalFiles(false);
        return;
      }
      if (transferCancelRef.current.cancelled) {
        throw new Error('Cancelled by you');
      }
      const peerName = reply.receiverName || peerHint;
      const destination = reply.destinationPath || null;
      const chunkSize = 512 * 1024;
      for (let i = 0; i < preview.files.length; i++) {
        if (transferCancelRef.current.cancelled) throw new Error('Cancelled by you');
        const entry = preview.files[i];
        const file = entry.file;
        if (!file) throw new Error('Selected file is no longer available');
        const begin = await invoke<TransferUploadBegin>('transfer_upload_begin', {
          sessionId,
          fileIndex: i,
          relativePath: entry.relativePath,
          fileSize: entry.sizeBytes,
        });
        let fileDone = 0;
        const displayName = entry.relativePath.split('/').pop() || entry.relativePath;
        const pushProgress = () => {
          const now = typeof performance !== 'undefined' ? performance.now() : Date.now();
          const done = baseDone + fileDone;
          const dt = (now - lastT) / 1000;
          if (dt >= 0.25) {
            const inst = done >= lastBytes ? (done - lastBytes) / dt : 0;
            speed = speed === 0 ? inst : (speed * 2 + inst) / 3;
            lastT = now;
            lastBytes = done;
          }
          setSendProgress({
            direction: 'send',
            sessionId,
            peerName,
            mode: preview.mode,
            status: 'transferring',
            error: null,
            destination,
            filesTotal: preview.files.length,
            foldersTotal,
            totalBytes: preview.totalBytes,
            bytesDone: done,
            fileIndex: i + 1,
            fileCount: preview.files.length,
            fileName: displayName,
            fileBytesDone: fileDone,
            fileSize: entry.sizeBytes,
            speedBps: Math.round(speed),
          });
        };
        const uploadPart = async (part: { part: number; offset: number; length: number }) => {
          let off = part.offset;
          const end = part.offset + part.length;
          while (off < end) {
            if (transferCancelRef.current.cancelled) throw new Error('Cancelled by you');
            const sliceEnd = Math.min(end, off + chunkSize);
            const blob = file.slice(off, sliceEnd);
            const b64 = await readFileAsBase64(blob);
            if (transferCancelRef.current.cancelled) throw new Error('Cancelled by you');
            await invoke('transfer_upload_chunk', {
              sessionId,
              part: part.part,
              dataB64: b64,
            });
            const n = sliceEnd - off;
            off = sliceEnd;
            fileDone += n;
            pushProgress();
          }
        };
        if (entry.sizeBytes === 0) {
          pushProgress();
        }
        await Promise.all(begin.parts.map((p: TransferPartInfo) => uploadPart(p)));
        await invoke('transfer_upload_file_done', {
          sessionId,
          fileIndex: i,
          relativePath: entry.relativePath,
          bytesDone: baseDone + entry.sizeBytes,
        });
        baseDone += entry.sizeBytes;
      }
      const fin = await invoke<{ destinationPath: string | null; savedFiles: number }>(
        'transfer_finish',
        { sessionId }
      );
      setSendProgress({
        direction: 'send',
        sessionId,
        peerName,
        mode: preview.mode,
        status: 'completed',
        error: null,
        destination: fin.destinationPath || destination,
        filesTotal: preview.files.length,
        foldersTotal,
        totalBytes: preview.totalBytes,
        bytesDone: preview.totalBytes,
        fileIndex: preview.files.length,
        fileCount: preview.files.length,
        fileName: '',
        fileBytesDone: 0,
        fileSize: 0,
        speedBps: 0,
      });
      setSendPreview(null);
      showToast(`Sent ${fin.savedFiles || preview.files.length} file${preview.files.length === 1 ? '' : 's'} to ${peerName}`);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      try {
        await invoke('transfer_abort', { sessionId });
      } catch {
        // ignore abort errors
      }
      setSendProgress((prev) => ({
        ...(prev || baseProgress),
        status: 'failed',
        error: msg,
        speedBps: 0,
      }));
      showToast('Transfer failed');
    } finally {
      setSendingLocalFiles(false);
    }
  }

  async function handleCancelSend() {
    const sid = sendProgress?.sessionId;
    transferCancelRef.current.cancelled = true;
    setSendingLocalFiles(false);
    if (sid && sid !== 'starting' && isTauri) {
      try {
        await invoke('transfer_abort', { sessionId: sid });
      } catch {
        // ignore
      }
    }
    setSendProgress((prev) =>
      prev && (prev.status === 'waiting' || prev.status === 'transferring')
        ? { ...prev, status: 'failed', error: 'Cancelled by you', speedBps: 0 }
        : prev
    );
  }

  async function handleRespondOffer(offer: TransferOffer, accept: boolean) {
    if (!isTauri) return;
    if (accept) {
      const dest = (receiveDestinationDraft || transferDestination || '').trim();
      if (!dest) {
        showToast('Choose a folder to save the incoming files');
        return;
      }
      setReceiveAccepting(true);
      try {
        await invoke('respond_transfer_offer', {
          sessionId: offer.sessionId,
          accept: true,
          destination: dest,
        });
        setReceiveOffers((prev) => prev.filter((o) => o.sessionId !== offer.sessionId));
      } catch (err) {
        showToast(err instanceof Error ? err.message : String(err));
      } finally {
        setReceiveAccepting(false);
      }
      return;
    }
    try {
      await invoke('respond_transfer_offer', {
        sessionId: offer.sessionId,
        accept: false,
        destination: null,
      });
    } catch {
      // ignore
    }
    setReceiveOffers((prev) => prev.filter((o) => o.sessionId !== offer.sessionId));
  }

  async function refreshDataUsage(notify = false) {
    if (!isTauri) return;
    try {
      const usage = await invoke<typeof dataUsage>('get_data_usage');
      setDataUsage(usage);
      if (notify) showToast('Data usage refreshed');
    } catch (err) {
      setErrorMsg(String(err));
    }
  }

  async function handleResetDataUsage() {
    if (!isTauri) return;
    if (!window.confirm('Reset all recorded Wi-Fi and cellular data usage counters?')) return;
    try {
      const usage = await invoke<typeof dataUsage>('reset_data_usage');
      setDataUsage(usage);
      showToast('Data usage counters reset');
    } catch (err) {
      setErrorMsg(String(err));
    }
  }

  async function handleResetDefaults() {
    if (resettingSettings) return;
    setResettingSettings(true);
    const defaults: AppSettings = {
      ...settings,
      maxConcurrentDownloads: 3,
      defaultConnections: 16,
      globalSpeedLimitBps: 0,
      proxyUrl: '',
      backgroundDownloadsEnabled: true,
      liveProgressNotifications: true,
      completionNotifications: true,
      wifiOnly: false,
      speedPreset: 'balanced',
    };
    setSettings(defaults);
    setDestError(null);
    try {
      if (isTauri) await invoke('save_settings', { settings: defaults });
      showToast('Defaults restored and saved');
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setResettingSettings(false);
    }
  }

  async function handleCleanTempFiles() {
    if (!isTauri) return;
    try {
      const res = await invoke<{ removedCount: number; freedBytes: number }>('clean_temp_files');
      await refreshStorageStats();
      showToast(
        res.removedCount > 0
          ? `Cleaned ${res.removedCount} temp file(s) (${formatBytes(res.freedBytes)})`
          : 'No temp files to clean'
      );
    } catch (err) {
      setErrorMsg(String(err));
    }
  }

  function inferLangLabel(rawUrl: string, fname: string): string | undefined {
    const s = `${rawUrl} ${fname}`.toLowerCase();
    const map: [RegExp, string][] = [
      [/\b(en|eng|english)\b|[._-](en|eng)[._-]/, 'English'],
      [/\b(te|tel|telugu)\b|[._-](te|tel)[._-]/, 'Telugu'],
      [/\b(hi|hin|hindi)\b|[._-](hi|hin)[._-]/, 'Hindi'],
      [/\b(ta|tam|tamil)\b|[._-](ta|tam)[._-]/, 'Tamil'],
      [/\b(es|spa|spanish)\b|[._-](es|spa)[._-]/, 'Spanish'],
      [/\b(fr|fre|french)\b|[._-](fr|fre)[._-]/, 'French'],
      [/\b(de|ger|german)\b|[._-](de|ger)[._-]/, 'German'],
      [/\b(ja|jpn|japanese)\b|[._-](ja|jpn)[._-]/, 'Japanese'],
      [/\b(ko|kor|korean)\b|[._-](ko|kor)[._-]/, 'Korean'],
    ];
    for (const [re, label] of map) {
      if (re.test(s)) return label;
    }
    return undefined;
  }

  async function openAddSheetFromCapture(item: CapturedMediaItem) {
    if (item.kind === 'torrent') {
      // Never auto-download a torrent: open the pre-filled AddDownloadModal and
      // let the user confirm name, location and Add / Start.
      void refreshStorageStats();
      const rawUrl = (item.url || '').trim();
      if (!rawUrl) return;
      const isMagnet = /^magnet:/i.test(rawUrl);
      let fallbackName = 'Torrent Download';
      if (!isMagnet) {
        const tail = rawUrl.split(/[?#]/)[0].split('/').pop() || '';
        try {
          fallbackName = decodeURIComponent(tail).replace(/\.torrent$/i, '') || fallbackName;
        } catch {
          fallbackName = tail.replace(/\.torrent$/i, '') || fallbackName;
        }
      }
      setAddSheetData({
        url: rawUrl,
        filename: cleanMetaText(item.filename) || (isMagnet ? 'Torrent Download' : fallbackName),
        destination: settings.defaultDestination,
        sourcePage: browserUrl || undefined,
        headers: item.headers || {},
        mediaType: 'TORRENT',
        canResume: true,
        subtitles: [],
      });
      setShowCapturedDrawer(false);
      setView('transfers');
      setEngineFilter('torrent');
      return;
    }
    void refreshStorageStats();
    const subs = scannedLinks
      .filter((x) => x.kind === 'subtitle' && x.url !== item.url)
      .map((s) => ({
        url: s.url,
        filename: s.filename || 'subtitle.srt',
        label: s.filename || s.url.split('/').pop() || 'Subtitle',
        langBadge: inferLangLabel(s.url, s.filename || ''),
        headers: s.headers,
      }));
    const mediaType =
      item.kind === 'hls'
        ? 'HLS'
        : item.kind === 'dash'
          ? 'DASH'
          : item.kind === 'directvideo'
            ? 'VIDEO'
            : item.kind === 'directaudio'
              ? 'AUDIO'
              : item.kind === 'document'
                ? 'DOC'
                : item.kind === 'subtitle'
                  ? 'SUB'
                  : 'FILE';
    let resolution = item.quality || null;
    let durationSecs: number | null = null;
    let estimatedSizeBytes: number | null = item.sizeBytes ?? null;
    let partsTotal: number | null = null;
    let chosenUrl = item.url;
    let analysis: MediaAnalysis | null = null;
    if (isTauri && (item.kind === 'hls' || item.kind === 'dash')) {
      try {
        analysis = await invoke<MediaAnalysis>('analyze_media', {
          url: item.url,
          headers: item.headers || {},
        });
        durationSecs = analysis.durationSecs ?? null;
        partsTotal = analysis.segmentsCount > 0 ? analysis.segmentsCount : null;
        estimatedSizeBytes = analysis.estimatedSizeBytes ?? estimatedSizeBytes;
        const bestQ = analysis.qualities?.[0];
        if (bestQ) {
          chosenUrl = bestQ.url || chosenUrl;
          if (!resolution && bestQ.height) resolution = `${bestQ.height}p`;
          if (bestQ.estimatedSizeBytes) estimatedSizeBytes = bestQ.estimatedSizeBytes;
        }
      } catch {
        // fallback to basic capture metadata
      }
    }
    // If multiple qualities available, show quality picker instead of directly opening add sheet
    if (analysis && analysis.qualities.length > 1) {
      setQualityPickerItem(item);
      setQualityPickerAnalysis(analysis);
      setQpSelectedQualityIdx(0);
      setQpSelectedAudioIdx(analysis.audioTracks.length > 0 ? 0 : -1);
      setQpSelectedSubtitleIdxs([]);
      return;
    }
    // Returns true if s looks like a bare hostname (e.g. "google.com") without a path.
    function isBareHostname(s: string): boolean {
      if (!s || s.trim().length === 0) return false;
      const t = s.trim().toLowerCase();
      if (!t.includes('.') || t.includes('/')) return false;
      // Remove optional port number and check if remaining is a valid hostname
      const afterHost = t.replace(/^([^:]+)(:\d+)?$/, '$1');
      return /^[a-z0-9][a-z0-9.-]*\.[a-z]{2,}$/.test(afterHost);
    }

    const activeTabTitle = tabs.find((t) => t.id === activeTabId)?.title;
    const admPageTitle = (window as any).__admPageTitle;
    // Filter out bare hostnames (e.g. "google.com") so they don't become the filename.
    const cleanAdmPageTitle = isBareHostname(admPageTitle) ? '' : admPageTitle;
    const resolvedPageTitle =
      cleanAdmPageTitle && cleanAdmPageTitle !== 'New Tab'
        ? cleanAdmPageTitle
        : activeTabTitle && activeTabTitle !== 'New Tab'
          ? activeTabTitle
          : browseResult?.title || undefined;
    const captureName = cleanMetaText(item.filename) || guessFilenameFromUrl(chosenUrl) || 'download';
    const cleanedCaptureName = /\.(m3u8|mpd)$/i.test(captureName)
      ? captureName.replace(/\.(m3u8|mpd)$/i, '.mp4')
      : captureName;
    const captureHeaders = item.headers || {};
    const headerSourcePage =
      captureHeaders.Referer || captureHeaders.referer || captureHeaders.Origin || captureHeaders.origin;
    setAddSheetData({
      url: chosenUrl,
      filename: cleanedCaptureName,
      destination: settings.defaultDestination,
      sourcePage: browserUrl || headerSourcePage || undefined,
      pageTitle: resolvedPageTitle,
      headers: captureHeaders,
      mediaType,
      estimatedSizeBytes,
      partsTotal,
      durationSecs,
      resolution,
      canResume: true,
      subtitles: subs,
    });
  }

  async function confirmQualityPicker() {
    if (!qualityPickerItem || !qualityPickerAnalysis) return;
    const item = qualityPickerItem;
    const analysis = qualityPickerAnalysis;
    const selectedQuality = analysis.qualities[qpSelectedQualityIdx];
    const selectedAudio = qpSelectedAudioIdx >= 0 ? analysis.audioTracks[qpSelectedAudioIdx] : undefined;
    const selectedSubtitles = qpSelectedSubtitleIdxs.map((idx) => analysis.subtitleTracks[idx]).filter(Boolean);
    void refreshStorageStats();
    const subs = [
      ...scannedLinks
        .filter((x) => x.kind === 'subtitle' && x.url !== item.url)
        .map((s) => ({
          url: s.url,
          filename: s.filename || 'subtitle.srt',
          label: s.filename || s.url.split('/').pop() || 'Subtitle',
          langBadge: inferLangLabel(s.url, s.filename || ''),
          headers: s.headers,
        })),
      ...selectedSubtitles.map((s) => ({
        url: s.url || '',
        filename: s.name || 'subtitle.vtt',
        label: s.name || 'Subtitle',
        langBadge: s.language,
        headers: {},
      })),
    ];
    const mediaType =
      item.kind === 'hls'
        ? 'HLS'
        : item.kind === 'dash'
          ? 'DASH'
          : item.kind === 'directvideo'
            ? 'VIDEO'
            : item.kind === 'directaudio'
              ? 'AUDIO'
              : item.kind === 'document'
                ? 'DOC'
                : item.kind === 'subtitle'
                  ? 'SUB'
                  : 'FILE';
    let resolution = selectedQuality.height ? `${selectedQuality.height}p` : item.quality || null;
    let durationSecs = analysis.durationSecs ?? null;
    let estimatedSizeBytes = selectedQuality.estimatedSizeBytes ?? item.sizeBytes ?? null;
    let partsTotal = analysis.segmentsCount > 0 ? analysis.segmentsCount : null;
    const chosenUrl = selectedQuality.url;
    const activeTabTitle = tabs.find((t) => t.id === activeTabId)?.title;
    const resolvedPageTitle =
      activeTabTitle && activeTabTitle !== 'New Tab'
        ? activeTabTitle
        : browseResult?.title || undefined;
    const pickedName = cleanMetaText(item.filename) || guessFilenameFromUrl(chosenUrl) || 'download';
    const cleanedPickedName = /\.(m3u8|mpd)$/i.test(pickedName)
      ? pickedName.replace(/\.(m3u8|mpd)$/i, '.mp4')
      : pickedName;
    setAddSheetData({
      url: chosenUrl,
      filename: cleanedPickedName,
      destination: settings.defaultDestination,
      sourcePage: browserUrl || undefined,
      pageTitle: resolvedPageTitle,
      headers: item.headers,
      mediaType,
      estimatedSizeBytes,
      partsTotal,
      durationSecs,
      resolution,
      canResume: true,
      subtitles: subs,
    });
    setQualityPickerItem(null);
    setQualityPickerAnalysis(null);
  }

  function cancelQualityPicker() {
    setQualityPickerItem(null);
    setQualityPickerAnalysis(null);
  }

  // Keep the ref pointing at the latest closure (used by the Android native shell bridge).
  openAddSheetFromCaptureRef.current = openAddSheetFromCapture;

  useEffect(() => {
    const nativeWindow = window as unknown as {
      __admOpenCapturedItem?: (item: CapturedMediaItem) => void;
      __admSetView?: (view: string) => void;
      __admPageTitle?: string;
    };
    nativeWindow.__admOpenCapturedItem = (item: CapturedMediaItem) => {
      if (!item || typeof item.url !== 'string') return;
      const isTorrentItem =
        item.kind === 'torrent' ||
        /^magnet:/i.test(item.url) ||
        /\.torrent(\?|#|$)/i.test(item.url);
      const normalized = isTorrentItem ? { ...item, kind: 'torrent' } : item;
      setShowCapturedDrawer(false);
      setView('transfers');
      if (isTorrentItem) {
        setEngineFilter('torrent');
      }
      void openAddSheetFromCaptureRef
        .current(normalized)
        .catch((err) => setErrorMsg(err instanceof Error ? err.message : String(err)));
    };
    nativeWindow.__admSetView = (nextView: string) => {
      if (nextView === 'transfers' || nextView === 'media' || nextView === 'browser' || nextView === 'settings') {
        setView(nextView);
      }
    };
    nativeWindow.__admPageTitle = '';
    return () => {
      delete nativeWindow.__admOpenCapturedItem;
      delete nativeWindow.__admSetView;
    };
  }, []);

  // Apply a folder chosen via the native picker (desktop dialog or Android SAF).
  // Updates the displayed path everywhere and persists default_destination.
  function applyPickedFolder(rawPath: string) {
    const clean = (rawPath || '').trim();
    if (!clean || clean === 'pending' || clean === 'null') return;
    const next = { ...settingsRef.current, defaultDestination: clean };
    settingsRef.current = next;
    setDestError(null);
    setSettings(next);
    setAddSheetData((prev) => (prev ? { ...prev, destination: clean } : prev));
    if (isTauri) {
      invoke('save_settings', { settings: next }).catch(() => {});
    }
    try {
      window.dispatchEvent(new CustomEvent('adm-folder-picked', { detail: clean }));
    } catch {
      // ignore dispatch errors
    }
    showToast('Download location updated');
  }
  applyPickedFolderRef.current = applyPickedFolder;

  // Dedicated receive destination for Device Transfer (separate from default_destination).
  function applyPickedTransferFolder(rawPath: string) {
    const clean = (rawPath || '').trim();
    if (!clean || clean === 'pending' || clean === 'null') return;
    folderPickPurposeRef.current = 'download';
    const next = { ...settingsRef.current, transferDestination: clean };
    settingsRef.current = next;
    setTransferDestination(clean);
    setReceiveDestinationDraft(clean);
    setSettings(next);
    if (isTauri) {
      invoke('save_settings', { settings: next }).catch((err) => setErrorMsg(String(err)));
    }
    showToast('Transfer folder updated');
  }
  applyPickedTransferFolderRef.current = applyPickedTransferFolder;

  useEffect(() => {
    const w = window as unknown as { __admOnFolderPicked?: (path: string) => void };
    w.__admOnFolderPicked = (path: string) => {
      if (folderPickPurposeRef.current === 'transfer') {
        applyPickedTransferFolderRef.current(path);
      } else {
        applyPickedFolderRef.current(path);
      }
    };
    return () => {
      try {
        delete w.__admOnFolderPicked;
      } catch {
        // ignore
      }
    };
  }, []);

  async function handlePickFolder() {
    if (!isTauri) {
      showToast('Folder picker is available in the app');
      return;
    }
    folderPickPurposeRef.current = 'download';
    try {
      const res = await invoke<string>('pick_folder');
      if (res === 'pending' || res === 'android_saf') {
        showToast('Choose a folder in the system picker');
        return;
      }
      if (res) applyPickedFolder(res);
    } catch (e) {
      setDestError(String(e));
      showToast('Could not pick folder');
    }
  }

  async function handlePickTransferDestination() {
    if (!isTauri) {
      showToast('Folder picker is available in the app');
      return;
    }
    folderPickPurposeRef.current = 'transfer';
    try {
      const res = await invoke<string>('pick_folder');
      if (res === 'pending' || res === 'android_saf') {
        showToast('Choose a folder in the system picker');
        return;
      }
      if (res) applyPickedTransferFolder(res);
    } catch (e) {
      folderPickPurposeRef.current = 'download';
      setErrorMsg(String(e));
      showToast('Could not pick transfer folder');
    }
  }

  async function handleSaveSettings() {
    setErrorMsg(null);
    setDestError(null);
    const cleaned: AppSettings = {
      ...settings,
      maxConcurrentDownloads: Math.max(1, Math.min(10, Number(settings.maxConcurrentDownloads) || 3)),
      defaultConnections: Math.max(1, Math.min(32, Number(settings.defaultConnections) || 16)),
      globalSpeedLimitBps: Math.max(0, Number(settings.globalSpeedLimitBps) || 0),
      proxyUrl: settings.proxyUrl?.trim() ? settings.proxyUrl.trim() : undefined,
    };
    if (cleaned.proxyUrl && !/^(https?|socks5h?):\/\//i.test(cleaned.proxyUrl)) {
      setErrorMsg('Proxy URL must start with http://, https://, socks5://, or socks5h://');
      showToast('Invalid proxy URL â€” settings not saved');
      return;
    }
    setSettings(cleaned);
    try {
      if (isTauri) {
        await invoke('save_settings', { settings: cleaned });
      }
      setSavedNotice(true);
      setTimeout(() => setSavedNotice(false), 2000);
      showToast('Settings saved');
    } catch (err) {
      const errMsg = String(err);
      setDestError(errMsg);
      setErrorMsg(errMsg);
      showToast('Could not save settings');
    }
  }

  async function handleAnalyzeMedia(e: React.FormEvent) {
    e.preventDefault();
    if (!mediaUrl.trim()) return;
    setErrorMsg(null);
    setMediaStatusMsg(null);
    setMediaAnalysis(null);
    setMediaBusy(true);
    try {
      if (isTauri) {
        const res = await invoke<MediaAnalysis>('analyze_media', { url: mediaUrl.trim() });
        setMediaAnalysis(res);
        setSelectedQualityIdx(0);
        setSelectedAudioIdx(res.audioTracks.length > 0 ? 0 : -1);
      }
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setMediaBusy(false);
    }
  }

  async function handleDownloadMedia() {
    if (!mediaAnalysis || !isTauri) return;
    const q = mediaAnalysis.qualities[selectedQualityIdx] || mediaAnalysis.qualities[0];
    if (!q?.url) {
      setErrorMsg('No downloadable stream quality found.');
      return;
    }
    setErrorMsg(null);
    setMediaBusy(true);
    setMediaStatusMsg('Starting download in Transfers...');
    try {
      const aud = selectedAudioIdx >= 0 ? mediaAnalysis.audioTracks[selectedAudioIdx] : undefined;
      await invoke<string>('download_media', {
        videoUrl: q.url,
        audioUrl: aud?.url ?? null,
        filename: mediaFilename.trim() || 'video.mp4',
        protectionStatus: mediaAnalysis.protection.status,
      });
      setMediaStatusMsg('Downloading in Transfers...');
      setView('transfers');
    } catch (err) {
      setErrorMsg(String(err));
      setMediaStatusMsg(null);
    } finally {
      setMediaBusy(false);
    }
  }

  async function navigateBrowser(rawInput: string, targetTabId?: string) {
    const query = rawInput.trim();
    if (!query) return;
    const tabId = targetTabId ?? activeTabIdRef.current;
    setBrowserUrl(query);
    if (!isTauri) return;
    setScanning(true);
    setErrorMsg(null);
    try {
      // Magnet links are torrents, not web pages: send directly to the torrent engine
      if (query.toLowerCase().startsWith('magnet:?')) {
        await invoke<TorrentProgress>('add_torrent', {
          source: query,
          destination: customDest.trim() || null,
        });
        setView('transfers');
        setEngineFilter('torrent');
        await refreshTorrents();
        return;
      }
      const rect = browserPaneRef.current?.getBoundingClientRect();
      await invoke('open_live_browser', {
        url: query,
        shieldsEnabled,
        privateMode,
        bounds:
          rect && rect.width > 20 && rect.height > 20
            ? { x: rect.left, y: rect.top, width: rect.width, height: rect.height }
            : null,
      });
      setBrowserPaneActive(true);
      setTabs((prev) =>
        prev.map((t) =>
          t.id === tabId ? { ...t, url: query, title: formatTabTitle(query) } : t
        )
      );
      if (!privateMode && /^https?:\/\//i.test(query)) {
        setHistory((prev) => [query, ...prev.filter((h) => h !== query)].slice(0, 30));
      }
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setScanning(false);
    }
  }

  async function handleBrowserNavigate(e: React.FormEvent) {
    e.preventDefault();
    await navigateBrowser(browserUrl);
  }

  function handleFindInPage() {
    const q = findQuery.trim();
    if (!q) return;
    const found = (window as unknown as { find?: (q: string) => boolean }).find?.(q);
    if (!found) {
      showToast('Embedded WebView content is isolated â€” use Open in external browser for full-page Find');
    }
  }

  const themeIcon: IconName =
    themeMode === 'system' ? 'auto' : themeMode === 'light' ? 'sun' : 'moon';

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-[#0B0F10] pt-[env(safe-area-inset-top)] text-neutral-100 select-none md:pt-0">
      <PendingTransferModal
        show={pendingTransfer !== null}
        sessionId={pendingTransfer?.sessionId ?? null}
        senderName={pendingTransfer?.senderName ?? ''}
        fileCount={pendingTransfer?.fileCount ?? 0}
        totalSize={pendingTransfer?.totalSize ?? ''}
        onAccept={async () => {
          if (!isTauri) return;
          setReceiveAccepting(true);
          try {
            await invoke('respond_transfer_offer', {
              sessionId: pendingTransfer?.sessionId,
              accept: true,
              destination: undefined,
            });
          } catch (err) {
            showToast(err instanceof Error ? err.message : String(err));
          } finally {
            setReceiveAccepting(false);
          }
        }}
        onDecline={async () => {
          if (!isTauri) return;
          setReceiveAccepting(true);
          try {
            await invoke('respond_transfer_offer', {
              sessionId: pendingTransfer?.sessionId,
              accept: false,
              destination: null,
            });
          } catch (err) {
            showToast(err instanceof Error ? err.message : String(err));
          } finally {
            setReceiveAccepting(false);
          }
        }}
      />
      {/* Top Toolbar (Desktop) / Clean Header (Mobile) */}
      <header className="flex shrink-0 items-center justify-between gap-2 border-b border-[#1E292B] bg-[#12181A] px-3 py-2 md:px-4">
        <div className="flex min-w-0 items-center gap-2.5">
          <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl border border-emerald-500/30 bg-emerald-500/10 text-emerald-400">
            <Icon name="download" className="h-5 w-5" />
          </div>
          <span className="hidden text-[15px] font-semibold tracking-tight text-neutral-100 md:inline">
            Advanced DM
          </span>

          {/* Desktop primary navigation */}
          <nav className="ml-2 hidden items-center gap-1 rounded-xl border border-[#1E292B] bg-[#0B0F10] p-1 md:flex">
            {([
              ['transfers', 'Transfers', 'transfers'],
              ['media', 'Media Grabber', 'media'],
              ['browser', 'Browser', 'browser'],
              ['settings', 'Settings', 'settings'],
            ] as [WorkspaceView, string, IconName][]).map(([key, label, icon]) => (
              <button
                key={key}
                type="button"
                onClick={() => setView(key)}
                className={`flex shrink-0 items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors ${
                  view === key
                    ? 'bg-emerald-500/15 text-emerald-300'
                    : 'text-neutral-400 hover:bg-[#1E292B] hover:text-neutral-100'
                }`}
              >
                <Icon name={icon} className="h-3.5 w-3.5" />
                {label}
              </button>
            ))}
          </nav>
        </div>

        {/* Mobile: Theme toggle + Globe Browser shortcut + live speed pill */}
        <div className="flex items-center gap-1.5 md:hidden">
          <button
            type="button"
            onClick={() =>
              setThemeMode((m) => (m === 'system' ? 'dark' : m === 'dark' ? 'light' : 'system'))
            }
            className="flex h-9 w-9 items-center justify-center rounded-full border border-[#1E292B] bg-[#1E292B]/60 text-neutral-200 active:scale-95"
            title={`Theme: ${themeMode}`}
            aria-label={`Theme: ${themeMode}`}
          >
            <Icon name={themeIcon} className="h-4 w-4" />
          </button>
          <button
            type="button"
            onClick={() => setView('browser')}
            className={`flex h-9 w-9 items-center justify-center rounded-full border transition-colors active:scale-95 ${
              view === 'browser'
                ? 'border-emerald-500/60 bg-emerald-500/20 text-emerald-300'
                : 'border-[#1E292B] bg-[#1E292B]/60 text-neutral-200'
            }`}
            title="Open Browser"
            aria-label="Open Browser"
          >
            <Icon name="browser" className="h-4 w-4" />
          </button>
          <div className="flex items-center gap-1 rounded-full border border-emerald-500/30 bg-emerald-500/10 px-2.5 py-1 text-[11px] font-semibold text-emerald-400 tabular-nums">
            <Icon name="download" className="h-3 w-3" />
            {formatBytes(totalSpeed)}/s
          </div>
        </div>

        {/* Desktop quick toolbar (Transfers only) + theme + speed */}
        <div className="hidden items-center gap-1.5 md:flex">
          {view === 'transfers' && (
            <>
              <button
                type="button"
                disabled={!selectedTransfer}
                onClick={() => selectedTransfer && handleResumeTransfer(selectedTransfer)}
                className="flex items-center gap-1 rounded-lg border border-[#1E292B] bg-[#1E292B]/50 px-2.5 py-1.5 text-xs font-medium text-emerald-400 hover:bg-[#1E292B] disabled:opacity-35"
                title="Resume selected"
              >
                <Icon name="play" className="h-3 w-3" /> Resume
              </button>
              <button
                type="button"
                disabled={!selectedTransfer}
                onClick={() => selectedTransfer && handlePauseTransfer(selectedTransfer)}
                className="flex items-center gap-1 rounded-lg border border-[#1E292B] bg-[#1E292B]/50 px-2.5 py-1.5 text-xs font-medium text-amber-400 hover:bg-[#1E292B] disabled:opacity-35"
                title="Pause selected"
              >
                <Icon name="pause" className="h-3 w-3" /> Pause
              </button>
              <button
                type="button"
                disabled={!selectedTransfer}
                onClick={() => selectedTransfer && handleRemoveTransfer(selectedTransfer)}
                className="flex items-center gap-1 rounded-lg border border-[#1E292B] bg-[#1E292B]/50 px-2.5 py-1.5 text-xs font-medium text-rose-400 hover:bg-[#1E292B] disabled:opacity-35"
                title="Remove selected (keeps files)"
              >
                <Icon name="trash" className="h-3 w-3" /> Remove
              </button>
              <span className="mx-0.5 h-5 w-px bg-[#1E292B]" />
              <button
                type="button"
                onClick={handlePauseAll}
                className="rounded-lg border border-[#1E292B] bg-[#1E292B]/50 px-2.5 py-1.5 text-xs text-neutral-300 hover:bg-[#1E292B]"
                title="Pause all transfers"
              >
                Pause All
              </button>
              <button
                type="button"
                onClick={handleResumeAll}
                className="rounded-lg border border-[#1E292B] bg-[#1E292B]/50 px-2.5 py-1.5 text-xs text-neutral-300 hover:bg-[#1E292B]"
                title="Resume all paused/failed transfers"
              >
                Resume All
              </button>
              <button
                type="button"
                onClick={handleRetryFailed}
                className="rounded-lg border border-[#1E292B] bg-[#1E292B]/50 px-2.5 py-1.5 text-xs text-amber-300 hover:bg-[#1E292B]"
                title="Retry all failed downloads"
              >
                Retry
              </button>
              <button
                type="button"
                onClick={handleClearCompleted}
                className="rounded-lg border border-[#1E292B] bg-[#1E292B]/50 px-2.5 py-1.5 text-xs text-neutral-400 hover:bg-[#1E292B]"
                title="Clear completed/cancelled HTTP downloads"
              >
                Clear
              </button>
              <span className="mx-0.5 h-5 w-px bg-[#1E292B]" />
            </>
          )}
          <button
            type="button"
            onClick={() =>
              setThemeMode((m) => (m === 'system' ? 'dark' : m === 'dark' ? 'light' : 'system'))
            }
            className="flex items-center gap-1.5 rounded-lg border border-[#1E292B] bg-[#1E292B]/50 px-2.5 py-1.5 text-xs text-neutral-300 hover:bg-[#1E292B]"
            title={`Theme: ${themeMode} (click to switch)`}
          >
            <Icon name={themeIcon} className="h-3.5 w-3.5" />
            {themeMode === 'system' ? 'System' : themeMode === 'light' ? 'Light' : 'Dark'}
          </button>
          <div className="flex items-center gap-1 rounded-full border border-emerald-500/30 bg-emerald-500/10 px-2.5 py-1 text-[11px] font-semibold text-emerald-400 tabular-nums">
            â†“ {formatBytes(totalSpeed)}/s
          </div>
        </div>
      </header>

      {/* Quick Add URL / Magnet / .torrent bar â€” Transfers screen only */}
      {view === 'transfers' && (
        <form
          onSubmit={handleAddDownload}
          className="flex shrink-0 items-center gap-2 border-b border-[#1E292B] bg-[#12181A]/60 px-3 py-2"
        >
          <div className="flex min-w-0 flex-1 items-center gap-2 rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 focus-within:border-emerald-500/60">
            <Icon name="link" className="h-4 w-4 shrink-0 text-neutral-500" />
            <input
              type="text"
              value={urlInput}
              onChange={(e) => setUrlInput(e.target.value)}
              placeholder="Paste URL, magnet:? link, or .torrent..."
              className="min-w-0 flex-1 bg-transparent py-2 text-xs text-neutral-100 outline-none placeholder:text-neutral-500 md:py-1.5"
            />
            {urlInput && (
              <button
                type="button"
                onClick={() => setUrlInput('')}
                className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-neutral-500 hover:bg-[#1E292B] hover:text-neutral-200"
                aria-label="Clear URL input"
              >
                <Icon name="x" className="h-3.5 w-3.5" />
              </button>
            )}
          </div>
          <input
            type="text"
            value={customDest}
            onChange={(e) => setCustomDest(e.target.value)}
            placeholder={`Save to: ${settings.defaultDestination || 'Default folder'}`}
            className="hidden w-56 rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-1.5 text-xs text-neutral-300 outline-none placeholder:text-neutral-500 focus:border-emerald-500/60 md:block"
          />
          <button
            type="submit"
            disabled={addingTransfer || !urlInput.trim()}
            className="flex shrink-0 items-center gap-1.5 rounded-xl bg-emerald-500 px-3.5 py-2 text-xs font-semibold text-white hover:bg-emerald-400 disabled:opacity-50 md:py-1.5"
          >
            <Icon name="plus" className="h-3.5 w-3.5" />
            {addingTransfer ? 'Adding...' : 'Add'}
          </button>
        </form>
      )}

      {errorMsg && (
        <div className="flex shrink-0 items-start gap-2 border-b border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-300">
          <Icon name="alert" className="mt-0.5 h-4 w-4 shrink-0" />
          <button
            type="button"
            onClick={() => errorMsg.length > 110 && setErrorExpanded((v) => !v)}
            className={`min-w-0 flex-1 text-left break-words whitespace-pre-wrap ${
              errorExpanded ? '' : 'line-clamp-2'
            }`}
            title={errorMsg.length > 110 ? 'Tap to expand / collapse' : undefined}
          >
            {errorMsg}
          </button>
          {errorMsg.length > 110 && (
            <button
              type="button"
              onClick={() => setErrorExpanded((v) => !v)}
              className="shrink-0 rounded-md px-1.5 py-0.5 text-[11px] font-semibold text-rose-200/90 hover:bg-rose-500/20"
            >
              {errorExpanded ? 'Less' : 'More'}
            </button>
          )}
          <button
            type="button"
            onClick={() => {
              setErrorMsg(null);
              setErrorExpanded(false);
            }}
            className="shrink-0 rounded-md px-2 py-0.5 text-[11px] font-semibold text-rose-200 hover:bg-rose-500/20"
          >
            Dismiss
          </button>
        </div>
      )}

      {/* Main Workspace */}
      {view === 'transfers' ? (
        <div className="flex min-h-0 flex-1 overflow-hidden">
          {/* Left qBittorrent-style Filter Sidebar */}
          <aside className="hidden w-52 shrink-0 flex-col gap-4 overflow-y-auto border-r border-neutral-800 bg-neutral-900/40 p-3 md:flex">
            <div>
              <div className="mb-1.5 px-2 text-[10px] font-bold tracking-wider text-neutral-500 uppercase">
                Status
              </div>
              <div className="flex flex-col gap-0.5">
                {([
                  ['all', 'All', counts.all],
                  ['downloading', 'Downloading', counts.downloading],
                  ['completed', 'Completed', counts.completed],
                  ['paused', 'Paused', counts.paused],
                  ['queued', 'Queued', counts.queued],
                  ['failed', 'Errored', counts.failed],
                ] as [StatusFilter, string, number][]).map(([key, label, count]) => (
                  <button
                    key={key}
                    onClick={() => setStatusFilter(key)}
                    className={`flex items-center justify-between rounded-md px-2 py-1 text-xs transition-colors ${
                      statusFilter === key
                        ? 'bg-emerald-600/20 font-medium text-emerald-400'
                        : 'text-neutral-400 hover:bg-neutral-800/70 hover:text-neutral-200'
                    }`}
                  >
                    <span>{label}</span>
                    <span className="text-[11px] text-neutral-500">{count}</span>
                  </button>
                ))}
              </div>
            </div>

            <div>
              <div className="mb-1.5 px-2 text-[10px] font-bold tracking-wider text-neutral-500 uppercase">
                Engine
              </div>
              <div className="flex flex-col gap-0.5">
                {([
                  ['all', 'All Engines', counts.all],
                  ['http', 'HTTP / Media', counts.http],
                  ['torrent', 'Torrents', counts.torrent],
                ] as [EngineFilter, string, number][]).map(([key, label, count]) => (
                  <button
                    key={key}
                    onClick={() => setEngineFilter(key)}
                    className={`flex items-center justify-between rounded-md px-2 py-1 text-xs transition-colors ${
                      engineFilter === key
                        ? 'bg-purple-600/20 font-medium text-purple-300'
                        : 'text-neutral-400 hover:bg-neutral-800/70 hover:text-neutral-200'
                    }`}
                  >
                    <span>{label}</span>
                    <span className="text-[11px] text-neutral-500">{count}</span>
                  </button>
                ))}
              </div>
            </div>

            <div>
              <div className="mb-1.5 px-2 text-[10px] font-bold tracking-wider text-neutral-500 uppercase">
                Categories
              </div>
              <div className="flex flex-col gap-0.5">
                {(['all', 'video', 'audio', 'archives', 'documents', 'other'] as const).map(
                  (cat) => (
                    <button
                      key={cat}
                      onClick={() => setCategoryFilter(cat)}
                      className={`rounded-md px-2 py-1 text-left text-xs capitalize transition-colors ${
                        categoryFilter === cat
                          ? 'bg-neutral-800 font-medium text-cyan-400'
                          : 'text-neutral-400 hover:bg-neutral-800/70 hover:text-neutral-200'
                      }`}
                    >
                      {cat}
                    </button>
                  )
                )}
              </div>
            </div>
          </aside>

          {/* Center Table + Bottom Inspector */}
          <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
            {/* Dense Transfer Table (Desktop) + Touch Cards (Mobile) */}
            <div className="min-h-0 flex-1 overflow-auto">
              <div className="flex flex-col gap-2.5 p-3 md:hidden">
                {/* Search + categories row */}
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => setShowCategoryDrawer(true)}
                    className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl border border-[#1E292B] bg-[#12181A] text-neutral-200 active:scale-95"
                    title="Categories & Quick Settings"
                    aria-label="Categories and quick settings"
                  >
                    <Icon name="list" className="h-4 w-4" />
                  </button>
                  <div className="flex min-w-0 flex-1 items-center gap-2 rounded-xl border border-[#1E292B] bg-[#12181A] px-3 focus-within:border-emerald-500/60">
                    <Icon name="search" className="h-4 w-4 shrink-0 text-neutral-500" />
                    <input
                      type="text"
                      value={searchQuery}
                      onChange={(e) => setSearchQuery(e.target.value)}
                      placeholder="Search..."
                      className="min-w-0 flex-1 bg-transparent py-2.5 text-xs text-neutral-100 outline-none placeholder:text-neutral-500"
                    />
                    {searchQuery && (
                      <button
                        type="button"
                        onClick={() => setSearchQuery('')}
                        className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-neutral-500 hover:bg-[#1E292B] hover:text-neutral-200"
                        aria-label="Clear search"
                      >
                        <Icon name="x" className="h-3.5 w-3.5" />
                      </button>
                    )}
                  </div>
                </div>

                {/* Bulk actions */}
                <div className="no-scrollbar -mx-1 flex items-center gap-1.5 overflow-x-auto px-1">
                  <button
                    type="button"
                    onClick={handlePauseAll}
                    className="flex min-h-[36px] shrink-0 items-center gap-1.5 rounded-lg border border-[#1E292B] bg-[#12181A] px-3 py-1.5 text-[11px] font-medium text-amber-300 active:scale-95"
                  >
                    <Icon name="pause" className="h-3 w-3" /> Pause All
                  </button>
                  <button
                    type="button"
                    onClick={handleResumeAll}
                    className="flex min-h-[36px] shrink-0 items-center gap-1.5 rounded-lg border border-[#1E292B] bg-[#12181A] px-3 py-1.5 text-[11px] font-medium text-emerald-300 active:scale-95"
                  >
                    <Icon name="play" className="h-3 w-3" /> Resume All
                  </button>
                  <button
                    type="button"
                    onClick={handleRetryFailed}
                    className="flex min-h-[36px] shrink-0 items-center gap-1.5 rounded-lg border border-[#1E292B] bg-[#12181A] px-3 py-1.5 text-[11px] font-medium text-amber-300 active:scale-95"
                  >
                    <Icon name="retry" className="h-3 w-3" /> Retry
                  </button>
                  <button
                    type="button"
                    onClick={handleClearCompleted}
                    className="flex min-h-[36px] shrink-0 items-center gap-1.5 rounded-lg border border-[#1E292B] bg-[#12181A] px-3 py-1.5 text-[11px] font-medium text-neutral-400 active:scale-95"
                  >
                    <Icon name="trash" className="h-3 w-3" /> Clear
                  </button>
                </div>

                {/* Single horizontal filter strip: All / HTTP / Torrents / Active / Done / Failed */}
                <div
                  className="no-scrollbar -mx-1 flex scroll-smooth items-center gap-1.5 overflow-x-auto px-3 pb-1"
                  style={{
                    WebkitOverflowScrolling: 'touch',
                    maskImage: 'linear-gradient(to right, #000 0, #000 calc(100% - 24px), transparent 100%)',
                    WebkitMaskImage: 'linear-gradient(to right, #000 0, #000 calc(100% - 24px), transparent 100%)',
                  }}
                >
                  {([
                    ['all', 'All', 'all', 'all'],
                    ['http', 'HTTP', 'http', 'all'],
                    ['torrent', 'Torrents', 'torrent', 'all'],
                    ['active', 'Active', 'all', 'downloading'],
                    ['done', 'Done', 'all', 'completed'],
                    ['failed', 'Failed', 'all', 'failed'],
                  ] as [string, string, EngineFilter, StatusFilter][]).map(([key, label, eng, st]) => {
                    const active = engineFilter === eng && statusFilter === st && categoryFilter === 'all';
                    return (
                      <button
                        key={key}
                        type="button"
                        onClick={() => {
                          setEngineFilter(eng);
                          setStatusFilter(st);
                          setCategoryFilter('all');
                        }}
                        className={`min-h-[32px] shrink-0 rounded-full px-3.5 py-1 text-[11px] font-medium transition-colors ${
                          active
                            ? 'bg-emerald-500 text-white shadow-sm shadow-emerald-500/25'
                            : 'border border-[#1E292B] bg-[#12181A] text-neutral-400'
                        }`}
                      >
                        {label}
                      </button>
                    );
                  })}
                </div>

                {filteredTransfers.length > 0 && (
                  <div className="rounded-2xl border border-[#1E292B] bg-[#12181A] p-2.5">
                    <SpeedGraph
                      currentSpeedBps={totalSpeed}
                      samples={speedHistory}
                      formatBytes={formatBytes}
                    />
                  </div>
                )}
                {filteredTransfers.length === 0 ? (
                  <div className="flex flex-col items-center gap-2 rounded-2xl border border-dashed border-[#1E292B] bg-[#12181A]/50 px-4 py-12 text-center text-xs text-neutral-500">
                    <div className="flex h-11 w-11 items-center justify-center rounded-2xl bg-[#1E292B] text-emerald-400">
                      <Icon name="download" className="h-5 w-5" />
                    </div>
                    <div className="font-medium text-neutral-300">
                      {unifiedTransfers.length === 0 ? 'No transfers yet' : 'No transfers match this filter'}
                    </div>
                    <div className="max-w-[240px] leading-relaxed">
                      Paste a URL, magnet link, or .torrent file in the bar above to start downloading.
                    </div>
                    {restoringTorrents && torrents.length === 0 && (
                      <div className="mt-1 flex items-center gap-1.5 text-[11px] text-purple-300/80">
                        <span className="adm-pulse-dot h-1.5 w-1.5 rounded-full bg-purple-400" />
                        Restoring saved torrents...
                      </div>
                    )}
                  </div>
                ) : (
                  filteredTransfers.map((item) => {
                    const isSelected = selectedKey === item.key;
                    const norm = normalizeStatus(item.status);
                    const pct = Math.max(0, Math.min(100, item.percentage));
                    const typeBadge =
                      item.kind === 'torrent'
                        ? 'TORRENT'
                        : item.raw.mediaType || 'FILE';
                    const isPlayable =
                      item.kind === 'http' &&
                      (item.category === 'video' ||
                        item.category === 'audio' ||
                        typeBadge === 'HLS' ||
                        typeBadge === 'DASH' ||
                        typeBadge === 'VIDEO' ||
                        typeBadge === 'AUDIO');
                    const isReconnecting = !!(item.error && /^reconnecting/i.test(item.error));
                    const isCheckingInit =
                      item.kind === 'torrent' &&
                      (item.raw.status === 'checking' || item.raw.status === 'restoring');
                    const isInit =
                      item.kind === 'torrent' &&
                      (item.raw.status === 'initializing' ||
                        item.raw.status === 'checking' ||
                        item.raw.status === 'restoring' ||
                        item.raw.id >= 4294957296);
                    const typeIcon: IconName =
                      item.kind === 'torrent'
                        ? 'magnet'
                        : /video|hls|dash/i.test(typeBadge)
                          ? 'film'
                          : /audio/i.test(typeBadge)
                            ? 'music'
                            : 'file';
                    const typeIconClass =
                      item.kind === 'torrent'
                        ? 'bg-purple-500/15 text-purple-300'
                        : /video|hls|dash/i.test(typeBadge)
                          ? 'bg-emerald-500/15 text-emerald-300'
                          : /audio/i.test(typeBadge)
                            ? 'bg-sky-500/15 text-sky-300'
                            : 'bg-[#1E292B] text-neutral-300';
                    const metaTotal = item.kind === 'torrent' ? (item.raw.metadataBytesTotal ?? 0) : 0;
                    const metaRx = item.kind === 'torrent' ? (item.raw.metadataBytesReceived ?? 0) : 0;
                    const elapsed = item.kind === 'torrent' ? (item.raw.elapsedSeconds ?? 0) : 0;
                    const isDownloading =
                      norm === 'downloading' || (item.kind === 'http' && norm === 'queued');
                    return (
                      <div
                        key={item.key}
                        onTouchStart={(e) => {
                          const t = e.touches[0];
                          touchStartRef.current = t ? { x: t.clientX, y: t.clientY } : null;
                        }}
                        onTouchEnd={(e) => {
                          const start = touchStartRef.current;
                          touchStartRef.current = null;
                          if (!start) return;
                          const t = e.changedTouches[0];
                          if (!t) return;
                          const dx = t.clientX - start.x;
                          const dy = t.clientY - start.y;
                          if (Math.abs(dx) <= 72 || Math.abs(dx) <= Math.abs(dy) * 1.8) return;
                          if (dx > 72) {
                            if (norm === 'completed' && item.kind === 'http') {
                              void handleOpenCompletedFile(item.raw);
                            } else if (isInit) {
                              showToast('Torrent metadata is still initializing...');
                            } else if (norm === 'downloading' || norm === 'queued') {
                              void handlePauseTransfer(item);
                            } else {
                              void handleResumeTransfer(item);
                            }
                          } else if (dx < -72) {
                            if (window.confirm(`Remove ${item.name}?`)) {
                              void handleRemoveTransfer(item, false).then(() => {
                                showToast(`Removed ${item.name}`);
                              });
                            }
                          }
                        }}
                        onClick={() => {
                          setSelectedKey(item.key);
                          if (item.kind === 'torrent') {
                            if (isInit) {
                              showToast('Torrent metadata is still initializing...');
                            } else {
                              void openTorrentDetails(item.raw.id);
                            }
                          } else {
                            setPropertiesItem(item.raw);
                          }
                        }}
                        className={`cursor-pointer rounded-2xl border p-3 transition ${
                          isSelected
                            ? 'border-emerald-500/50 bg-emerald-500/[0.07]'
                            : resolvedTheme === 'light'
                              ? 'border-slate-200 bg-white text-slate-900 shadow-sm'
                              : 'border-[#1E292B] bg-[#12181A] active:bg-[#1E292B]/60'
                        }`}
                      >
                        <div className="flex items-start gap-2.5">
                          <div className={`flex h-9 w-9 shrink-0 items-center justify-center rounded-xl ${typeIconClass}`}>
                            <Icon name={typeIcon} className="h-4 w-4" />
                          </div>
                          <div className="min-w-0 flex-1">
                            <div className="flex items-start justify-between gap-2">
                              <div
                                className={`line-clamp-2 text-[13px] font-semibold leading-snug ${
                                  resolvedTheme === 'light' ? 'text-slate-900' : 'text-neutral-100'
                                }`}
                              >
                                {item.name}
                              </div>
                              <div className="shrink-0 text-right text-[11px] font-semibold text-emerald-400 tabular-nums">
                                {isInit
                                  ? metaTotal > 0
                                    ? `${pct.toFixed(0)}%`
                                    : isCheckingInit
                                      ? 'Checking'
                                      : 'Initializing'
                                  : norm === 'completed' || item.speedBytesPerSecond <= 0
                                    ? '0 B/s'
                                    : `${formatBytes(item.speedBytesPerSecond)}/s`}
                                <div className="mt-0.5 text-[10px] font-normal text-slate-500 tabular-nums">
                                  {isInit
                                    ? metaTotal > 0
                                      ? `${formatBytes(metaRx)} / ${formatBytes(metaTotal)}`
                                      : isCheckingInit
                                        ? 'Checking files'
                                        : `Waiting for peers${elapsed > 0 ? ` â€¢ ${elapsed}s` : 'â€¦'}`
                                    : norm === 'completed'
                                      ? item.status === 'seeding'
                                        ? 'Seeding'
                                        : 'Completed'
                                      : norm === 'paused'
                                        ? 'Paused'
                                        : norm === 'failed'
                                          ? 'Failed'
                                          : item.etaSeconds !== undefined
                                            ? `ETA ${formatEta(item.etaSeconds)}`
                                            : norm === 'downloading'
                                              ? 'ETA â€”'
                                              : ''}
                                </div>
                              </div>
                            </div>
                            <div className="mt-1.5 flex flex-wrap items-center gap-1.5 text-[10px] text-slate-400 tabular-nums">
                              <span
                                className={`rounded-md px-1.5 py-0.5 text-[9px] font-semibold uppercase tracking-wide ${
                                  item.kind === 'torrent'
                                    ? 'bg-purple-500/15 text-purple-300'
                                    : 'bg-emerald-500/15 text-emerald-300'
                                }`}
                              >
                                {typeBadge}
                              </span>
                              <span
                                className={`rounded-md border px-1.5 py-0.5 text-[9px] font-semibold uppercase tracking-wide ${statusBadgeClass(
                                  item.status
                                )}`}
                              >
                                {isInit ? (isCheckingInit ? 'checking files' : 'initializing') : item.status}
                              </span>
                              <span>
                                {formatBytes(item.downloadedBytes)} /{' '}
                                {item.totalBytes ? formatBytes(item.totalBytes) : 'Unknown'}
                              </span>
                              {item.kind === 'http' && item.raw.partsTotal ? (
                                <span className="text-slate-300">
                                  Part {item.raw.partsDone ?? 0} of {item.raw.partsTotal}
                                </span>
                              ) : null}
                            </div>
                          </div>
                        </div>

                        {item.kind === 'torrent' && item.meta && (
                          <div className="mt-1.5 break-words text-[10px] leading-relaxed text-purple-300/80 tabular-nums">
                            {item.meta}
                          </div>
                        )}

                        {/* Slim progress bar â€” indeterminate while a torrent is initializing */}
                        <div className="mt-2.5 flex items-center gap-2">
                          {isInit ? (
                            <>
                              <div className="relative h-1.5 flex-1 overflow-hidden rounded-full bg-slate-800">
                                <div className="adm-indeterminate absolute inset-y-0 left-0 w-1/3 rounded-full bg-emerald-400" />
                              </div>
                              <span className="flex items-center gap-1 text-[10px] font-medium text-emerald-300 tabular-nums">
                                <span className="adm-pulse-dot h-1.5 w-1.5 rounded-full bg-emerald-400" />
                                {metaTotal > 0 ? `${pct.toFixed(0)}%` : isCheckingInit ? 'Checkingâ€¦' : `${elapsed}s`}
                              </span>
                            </>
                          ) : (
                            <>
                              <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-slate-800">
                                <div
                                  className={`h-full rounded-full transition-[width] duration-300 ${
                                    norm === 'failed'
                                      ? 'bg-rose-500'
                                      : norm === 'paused'
                                        ? 'bg-amber-400'
                                        : item.kind === 'torrent'
                                          ? 'bg-purple-500'
                                          : 'bg-emerald-500'
                                  }`}
                                  style={{ width: `${pct}%` }}
                                />
                              </div>
                              <span className="w-8 text-right text-[10px] font-medium text-slate-400 tabular-nums">
                                {pct.toFixed(0)}%
                              </span>
                            </>
                          )}
                        </div>

                        {item.error && (
                          <div
                            className={`mt-2 rounded-lg px-2 py-1.5 text-[10px] leading-relaxed break-words whitespace-pre-wrap ${
                              isReconnecting
                                ? 'bg-amber-500/15 text-amber-300'
                                : 'bg-rose-500/10 text-rose-300'
                            }`}
                          >
                            {item.error}
                          </div>
                        )}

                        <div
                          className="mt-2.5 border-t border-slate-800/60 pt-2.5"
                          onClick={(e) => e.stopPropagation()}
                        >
                          {item.kind === 'torrent' && (
                            <>
                              {!isInit && (isDownloading || norm === 'paused' || norm === 'failed') && (
                                <div className="mb-1.5 flex gap-1.5">
                                  {isDownloading && (
                                    <button
                                      type="button"
                                      onClick={() => handlePauseTransfer(item)}
                                      className="flex min-h-[36px] flex-1 items-center justify-center gap-1 rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-1 text-[11px] font-medium text-amber-300 active:scale-95"
                                    >
                                      <Icon name="pause" className="h-3 w-3" /> Pause
                                    </button>
                                  )}
                                  {(norm === 'paused' || norm === 'failed') && (
                                    <button
                                      type="button"
                                      onClick={() => handleResumeTransfer(item)}
                                      className="flex min-h-[36px] flex-1 items-center justify-center gap-1 rounded-lg bg-emerald-500 px-3 py-1 text-[11px] font-semibold text-white active:scale-95"
                                    >
                                      <Icon name="play" className="h-3 w-3" /> Resume
                                    </button>
                                  )}
                                </div>
                              )}
                              <div className="grid grid-cols-2 gap-1.5">
                                <button
                                  type="button"
                                  disabled={isInit}
                                  onClick={() => {
                                    if (isInit) return;
                                    void openTorrentDetails(item.raw.id);
                                  }}
                                  className="flex min-h-[36px] items-center justify-center gap-1 rounded-lg border border-purple-500/30 bg-purple-500/10 px-2.5 py-1 text-[11px] text-purple-300 disabled:opacity-40"
                                >
                                  <Icon name="info" className="h-3 w-3" /> Details
                                </button>
                                <button
                                  type="button"
                                  disabled={isInit}
                                  onClick={async () => {
                                    try {
                                      const files = await invoke<TorrentFileInfo[]>('list_torrent_files', {
                                        id: item.raw.id,
                                      });
                                      setTorrentFilesModal({
                                        id: item.raw.id,
                                        name: item.name,
                                        files,
                                      });
                                    } catch (e) {
                                      setErrorMsg(String(e));
                                    }
                                  }}
                                  className="flex min-h-[36px] items-center justify-center gap-1 rounded-lg border border-[#1E292B] px-2.5 py-1 text-[11px] text-neutral-300 disabled:opacity-40"
                                >
                                  <Icon name="file" className="h-3 w-3" /> Files
                                </button>
                                <button
                                  type="button"
                                  onClick={() => handleRemoveTransfer(item, false)}
                                  className="flex min-h-[36px] items-center justify-center gap-1 rounded-lg border border-[#1E292B] px-2.5 py-1 text-[11px] text-rose-400 active:bg-rose-500/10"
                                >
                                  <Icon name="trash" className="h-3 w-3" /> Remove
                                </button>
                                <button
                                  type="button"
                                  onClick={() => handleRemoveTransfer(item, true)}
                                  className="flex min-h-[36px] items-center justify-center gap-1 rounded-lg border border-rose-500/30 bg-rose-500/10 px-2.5 py-1 text-[11px] text-rose-300 active:bg-rose-500/20"
                                >
                                  <Icon name="trash" className="h-3 w-3" /> Remove + Files
                                </button>
                              </div>
                            </>
                          )}
                          {item.kind === 'http' && (
                            <div className="flex flex-wrap items-center gap-1.5">
                              {norm === 'completed' && (
                                <button
                                  type="button"
                                  onClick={() => handleOpenCompletedFile(item.raw)}
                                  className="flex min-h-[36px] items-center gap-1 rounded-lg bg-emerald-500 px-3 py-1 text-[11px] font-semibold text-white active:scale-95"
                                >
                                  <Icon name={isPlayable ? 'play' : 'external'} className="h-3 w-3" />
                                  {isPlayable ? 'Play' : 'Open'}
                                </button>
                              )}
                              {!isInit && isDownloading && (
                                <button
                                  type="button"
                                  onClick={() => handlePauseTransfer(item)}
                                  className="flex min-h-[36px] items-center gap-1 rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-1 text-[11px] font-medium text-amber-300 active:scale-95"
                                >
                                  <Icon name="pause" className="h-3 w-3" /> Pause
                                </button>
                              )}
                              {!isInit && (norm === 'paused' || norm === 'failed') && (
                                <button
                                  type="button"
                                  onClick={() => handleResumeTransfer(item)}
                                  className="flex min-h-[36px] items-center gap-1 rounded-lg bg-emerald-500 px-3 py-1 text-[11px] font-semibold text-white active:scale-95"
                                >
                                  <Icon name="play" className="h-3 w-3" /> Resume
                                </button>
                              )}
                              {norm === 'completed' && (
                                <button
                                  type="button"
                                  disabled={sendingKey === item.key}
                                  onClick={() => handleSendToPc(item)}
                                  className="flex min-h-[36px] items-center gap-1 rounded-lg border border-sky-500/30 bg-sky-500/10 px-2.5 py-1 text-[11px] text-sky-300 disabled:opacity-40 active:bg-[#1E292B]"
                                  title="Send to paired PC"
                                >
                                  <Icon name="send" className="h-3 w-3" /> {sendingKey === item.key ? 'Sendingâ€¦' : 'Send'}
                                </button>
                              )}
                              <button
                                type="button"
                                onClick={() => setPropertiesItem(item.raw)}
                                className="flex min-h-[36px] items-center gap-1 rounded-lg border border-[#1E292B] px-2.5 py-1 text-[11px] text-neutral-300 active:bg-[#1E292B]"
                              >
                                <Icon name="info" className="h-3 w-3" /> Properties
                              </button>
                              <button
                                type="button"
                                onClick={() => handleRemoveTransfer(item, false)}
                                className="flex min-h-[36px] items-center gap-1 rounded-lg border border-[#1E292B] px-2.5 py-1 text-[11px] text-rose-400 active:bg-rose-500/10"
                              >
                                <Icon name="trash" className="h-3 w-3" /> Remove
                              </button>
                            </div>
                          )}
                        </div>
                      </div>
                    );
                  })
                )}
              </div>

              {/* Desktop transfers toolbar: single filter chip strip + full-width search */}
              <div className="hidden shrink-0 items-center gap-2 border-b border-[#1E292B] bg-[#0B0F10] px-3 py-2 md:flex">
                <div
                  className="no-scrollbar flex min-w-0 scroll-smooth items-center gap-1.5 overflow-x-auto pr-8"
                  style={{
                    WebkitOverflowScrolling: 'touch',
                    maskImage: 'linear-gradient(to right, #000 0, #000 calc(100% - 24px), transparent 100%)',
                    WebkitMaskImage: 'linear-gradient(to right, #000 0, #000 calc(100% - 24px), transparent 100%)',
                  }}
                >
                  {([
                    ['all', 'All', 'all', 'all'],
                    ['http', 'HTTP', 'http', 'all'],
                    ['torrent', 'Torrents', 'torrent', 'all'],
                    ['active', 'Active', 'all', 'downloading'],
                    ['done', 'Done', 'all', 'completed'],
                    ['failed', 'Failed', 'all', 'failed'],
                  ] as [string, string, EngineFilter, StatusFilter][]).map(([key, label, eng, st]) => {
                    const active = engineFilter === eng && statusFilter === st && categoryFilter === 'all';
                    return (
                      <button
                        key={key}
                        type="button"
                        onClick={() => {
                          setEngineFilter(eng);
                          setStatusFilter(st);
                          setCategoryFilter('all');
                        }}
                        className={`min-h-[30px] shrink-0 rounded-full px-3 py-1 text-[11px] font-medium transition-colors ${
                          active
                            ? 'bg-emerald-500 text-white'
                            : 'border border-[#1E292B] bg-[#12181A] text-neutral-400 hover:text-neutral-200'
                        }`}
                      >
                        {label}
                      </button>
                    );
                  })}
                </div>
                <div className="ml-auto flex w-60 shrink-0 items-center gap-2 rounded-xl border border-[#1E292B] bg-[#12181A] px-3 focus-within:border-emerald-500/60">
                  <Icon name="search" className="h-3.5 w-3.5 shrink-0 text-neutral-500" />
                  <input
                    type="text"
                    value={searchQuery}
                    onChange={(e) => setSearchQuery(e.target.value)}
                    placeholder="Search..."
                    className="min-w-0 flex-1 bg-transparent py-1.5 text-xs text-neutral-100 outline-none placeholder:text-neutral-500"
                  />
                  {searchQuery && (
                    <button
                      type="button"
                      onClick={() => setSearchQuery('')}
                      className="flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-neutral-500 hover:bg-[#1E292B] hover:text-neutral-200"
                      aria-label="Clear search"
                    >
                      <Icon name="x" className="h-3 w-3" />
                    </button>
                  )}
                </div>
              </div>

              <table className="hidden w-full border-collapse text-left text-xs md:table">
                <thead className="sticky top-0 z-10 border-b border-[#1E292B] bg-[#12181A] text-[11px] font-semibold text-neutral-400">
                  <tr>
                    <th className="px-3 py-2">Name</th>
                    <th className="w-20 px-2 py-2">Engine</th>
                    <th className="w-24 px-2 py-2">Size</th>
                    <th className="w-36 px-2 py-2">Progress</th>
                    <th className="w-28 px-2 py-2">Status</th>
                    <th className="w-24 px-2 py-2">Down Speed</th>
                    <th className="w-20 px-2 py-2">ETA</th>
                    <th className="w-28 px-2 py-2 text-right">Actions</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-neutral-800/60">
                  {filteredTransfers.length === 0 ? (
                    <tr>
                      <td colSpan={8} className="py-16 text-center text-sm text-neutral-500">
                        <div>No transfers match this filter. Paste a URL, magnet link, or .torrent file above.</div>
                        {restoringTorrents && torrents.length === 0 && (
                          <div className="mt-2 text-xs text-purple-300/80">
                            Restoring saved torrents...
                          </div>
                        )}
                      </td>
                    </tr>
                  ) : (
                    filteredTransfers.map((item) => {
                      const isSelected = selectedKey === item.key;
                      const norm = normalizeStatus(item.status);
                      const pct = Math.max(0, Math.min(100, item.percentage));
                      const typeBadge =
                        item.kind === 'torrent'
                          ? 'TORRENT'
                          : item.raw.mediaType || 'FILE';
                      const isPlayable =
                        item.kind === 'http' &&
                        (item.category === 'video' ||
                          item.category === 'audio' ||
                          typeBadge === 'HLS' ||
                          typeBadge === 'DASH' ||
                          typeBadge === 'VIDEO' ||
                          typeBadge === 'AUDIO');
                      const isInit =
                        item.kind === 'torrent' &&
                        (item.raw.status === 'initializing' ||
                          item.raw.status === 'checking' ||
                          item.raw.status === 'restoring' ||
                          item.raw.id >= 4294957296);
                      return (
                        <tr
                          key={item.key}
                          onClick={() => {
                            setSelectedKey(item.key);
                            if (item.kind === 'torrent') {
                              if (isInit) {
                                showToast('Torrent metadata is still initializing...');
                              } else {
                                void openTorrentDetails(item.raw.id);
                              }
                            } else {
                              setPropertiesItem(item.raw);
                            }
                          }}
                          className={`cursor-pointer transition-colors ${
                            isSelected
                              ? 'bg-emerald-600/15 text-slate-100'
                              : 'hover:bg-slate-900/80 text-slate-300'
                          }`}
                        >
                          <td className="max-w-[260px] truncate px-3 py-2 font-medium text-slate-100">
                            {item.name}
                          </td>
                          <td className="px-2 py-2">
                            <span
                              className={`rounded px-1.5 py-0.5 text-[10px] font-semibold uppercase ${
                                item.kind === 'torrent'
                                  ? 'bg-purple-500/15 text-purple-300'
                                  : 'bg-emerald-500/15 text-emerald-300'
                              }`}
                            >
                              {typeBadge}
                            </span>
                          </td>
                          <td className="px-2 py-2 text-slate-400 tabular-nums">
                            {item.totalBytes ? formatBytes(item.totalBytes) : formatBytes(item.downloadedBytes)}
                          </td>
                          <td className="px-2 py-2">
                            <div className="flex items-center gap-2">
                              <div className="relative h-1.5 flex-1 overflow-hidden rounded-full bg-slate-800">
                                {isInit ? (
                                  <div className="adm-indeterminate absolute inset-y-0 left-0 w-1/3 rounded-full bg-emerald-400" />
                                ) : (
                                  <div
                                    className={`h-full rounded-full transition-[width] duration-300 ${
                                      norm === 'failed'
                                        ? 'bg-rose-500'
                                        : norm === 'paused'
                                          ? 'bg-amber-400'
                                          : item.kind === 'torrent'
                                            ? 'bg-purple-500'
                                            : 'bg-emerald-500'
                                    }`}
                                    style={{ width: `${pct}%` }}
                                  />
                                )}
                              </div>
                              <span className="w-9 text-right text-[11px] text-slate-400 tabular-nums">
                                {isInit && (item.raw.metadataBytesTotal ?? 0) === 0
                                  ? 'â€¦'
                                  : `${pct.toFixed(0)}%`}
                              </span>
                            </div>
                          </td>
                          <td className="px-2 py-2">
                            <span
                              className={`inline-block rounded border px-1.5 py-0.5 text-[10px] font-semibold uppercase ${statusBadgeClass(
                                item.status
                              )}`}
                            >
                              {isInit
                                ? item.raw.status === 'checking' || item.raw.status === 'restoring'
                                  ? 'checking files'
                                  : 'initializing'
                                : item.status}
                            </span>
                          </td>
                          <td className="px-2 py-2 font-medium text-emerald-400 tabular-nums">
                            {isInit
                              ? 'â€”'
                              : norm === 'completed' || item.speedBytesPerSecond <= 0
                                ? '0 B/s'
                                : `${formatBytes(item.speedBytesPerSecond)}/s`}
                          </td>
                          <td className="px-2 py-2 text-slate-400 tabular-nums">
                            {isInit
                              ? (item.raw.metadataBytesTotal ?? 0) > 0
                                ? `${formatBytes(item.raw.metadataBytesReceived ?? 0)} / ${formatBytes(item.raw.metadataBytesTotal ?? 0)} Â· ${pct.toFixed(0)}%`
                                : 'Initializing'
                              : norm === 'completed'
                                ? 'Completed'
                                : norm === 'paused'
                                  ? 'Paused'
                                  : item.etaSeconds !== undefined
                                    ? formatEta(item.etaSeconds)
                                    : 'â€”'}
                          </td>
                          <td
                            className="px-2 py-2 text-right"
                            onClick={(e) => e.stopPropagation()}
                          >
                            <div className="inline-flex flex-wrap justify-end gap-1">
                              {item.kind === 'http' && norm === 'completed' && (
                                <button
                                  onClick={() => handleOpenCompletedFile(item.raw)}
                                  className="rounded-md bg-emerald-500 px-2 py-0.5 text-[11px] font-semibold text-white hover:bg-emerald-400"
                                >
                                  {isPlayable ? 'Play' : 'Open'}
                                </button>
                              )}
                              {item.kind === 'http' && (
                                <button
                                  onClick={() => setPropertiesItem(item.raw)}
                                  className="rounded-md border border-[#1E292B] px-1.5 py-0.5 text-[11px] text-neutral-200 hover:bg-[#1E292B]"
                                >
                                  Info
                                </button>
                              )}
                              {!isInit && (norm === 'downloading' || (item.kind === 'http' && norm === 'queued')) && (
                                <button
                                  onClick={() => handlePauseTransfer(item)}
                                  className="rounded-md border border-amber-500/30 px-1.5 py-0.5 text-[11px] text-amber-300 hover:bg-amber-500/10"
                                >
                                  Pause
                                </button>
                              )}
                              {!isInit && (norm === 'paused' || norm === 'failed') && (
                                <button
                                  onClick={() => handleResumeTransfer(item)}
                                  className="rounded-md bg-emerald-600 px-1.5 py-0.5 text-[11px] text-white hover:bg-emerald-500"
                                >
                                  Resume
                                </button>
                              )}
                              {item.kind === 'http' && (
                                <button
                                  disabled={sendingKey === item.key}
                                  onClick={() => handleSendToPc(item)}
                                  className="rounded-md border border-sky-500/30 px-1.5 py-0.5 text-[11px] text-sky-300 hover:bg-sky-500/10 disabled:opacity-40"
                                  title="Send to paired PC"
                                >
                                  {sendingKey === item.key ? 'Sendingâ€¦' : 'Send'}
                                </button>
                              )}
                              <button
                                onClick={() => handleRemoveTransfer(item)}
                                className="rounded-md border border-[#1E292B] px-1.5 py-0.5 text-[11px] text-rose-400 hover:bg-rose-500/10"
                              >
                                Del
                              </button>
                              {item.kind === 'torrent' && (
                                <>
                                  <button
                                    disabled={isInit}
                                    onClick={() => {
                                      if (isInit) return;
                                      void openTorrentDetails(item.raw.id);
                                    }}
                                    className="rounded-md border border-purple-500/30 px-1.5 py-0.5 text-[11px] text-purple-300 hover:bg-purple-500/10 disabled:opacity-40"
                                  >
                                    Details
                                  </button>
                                  <button
                                    disabled={isInit}
                                    onClick={async () => {
                                      try {
                                        const files = await invoke<TorrentFileInfo[]>('list_torrent_files', {
                                          id: item.raw.id,
                                        });
                                        setTorrentFilesModal({
                                          id: item.raw.id,
                                          name: item.name,
                                          files,
                                        });
                                      } catch (e) {
                                        setErrorMsg(String(e));
                                      }
                                    }}
                                    className="rounded-md border border-[#1E292B] px-1.5 py-0.5 text-[11px] text-neutral-200 hover:bg-[#1E292B] disabled:opacity-40"
                                  >
                                    Files
                                  </button>
                                  <button
                                    onClick={() => handleRemoveTransfer(item, true)}
                                    className="rounded-md border border-rose-500/30 bg-rose-500/10 px-1.5 py-0.5 text-[11px] text-rose-300 hover:bg-rose-500/20"
                                  >
                                    Del+Files
                                  </button>
                                </>
                              )}
                            </div>
                          </td>
                        </tr>
                      );
                    })
                  )}
                </tbody>
              </table>
            </div>

            {/* Bottom Tabbed Inspector (Desktop) */}
            <div className="hidden shrink-0 border-t border-neutral-800 bg-neutral-900/70 md:block">
              <div className="flex items-center justify-between border-b border-neutral-800 px-3 py-1">
                <div className="flex gap-1">
                  {([
                    ['speed', 'Speed Graph'],
                    ['general', 'General'],
                    ['controls', 'Path & Controls'],
                  ] as [InspectorTab, string][]).map(([tab, label]) => (
                    <button
                      key={tab}
                      onClick={() => {
                        setInspectorTab(tab);
                        setInspectorOpen(true);
                      }}
                      className={`rounded px-2.5 py-1 text-xs font-medium ${
                        inspectorTab === tab && inspectorOpen
                          ? 'bg-neutral-800 text-emerald-400'
                          : 'text-neutral-400 hover:text-neutral-200'
                      }`}
                    >
                      {label}
                    </button>
                  ))}
                </div>
                <button
                  onClick={() => setInspectorOpen((v) => !v)}
                  className="text-[11px] text-neutral-400 hover:text-neutral-200"
                >
                  {inspectorOpen ? 'â–¾ Minimize' : 'â–´ Expand'}
                </button>
              </div>

              {inspectorOpen && (
                <div className="h-44 overflow-y-auto p-3">
                  {inspectorTab === 'speed' && (
                    <SpeedGraph
                      currentSpeedBps={totalSpeed}
                      samples={speedHistory}
                      formatBytes={formatBytes}
                    />
                  )}

                  {inspectorTab === 'general' && (
                    selectedTransfer ? (
                      <div className="grid grid-cols-1 gap-2 text-xs sm:grid-cols-2 lg:grid-cols-3">
                        <div className="rounded border border-neutral-800 bg-neutral-950/60 p-2.5">
                          <div className="text-[10px] text-neutral-500 uppercase">Name</div>
                          <div className="mt-0.5 truncate font-medium text-neutral-100">
                            {selectedTransfer.name}
                          </div>
                        </div>
                        <div className="rounded border border-neutral-800 bg-neutral-950/60 p-2.5">
                          <div className="text-[10px] text-neutral-500 uppercase">Progress</div>
                          <div className="mt-0.5 font-medium text-neutral-100">
                            {formatBytes(selectedTransfer.downloadedBytes)} /{' '}
                            {selectedTransfer.totalBytes
                              ? formatBytes(selectedTransfer.totalBytes)
                              : 'Unknown'}
                          </div>
                        </div>
                        <div className="rounded border border-neutral-800 bg-neutral-950/60 p-2.5">
                          <div className="text-[10px] text-neutral-500 uppercase">Engine / Mode</div>
                          <div className="mt-0.5 font-medium text-neutral-100">
                            {selectedTransfer.kind.toUpperCase()} ({selectedTransfer.meta})
                          </div>
                        </div>
                        <div className="rounded border border-neutral-800 bg-neutral-950/60 p-2.5 sm:col-span-2 lg:col-span-3">
                          <div className="text-[10px] text-neutral-500 uppercase">
                            {selectedTransfer.kind === 'http' ? 'Source URL & Destination' : 'Info Hash'}
                          </div>
                          <div className="mt-0.5 break-all font-mono text-[11px] text-neutral-300">
                            {selectedTransfer.kind === 'http'
                              ? `${selectedTransfer.raw.url} â†’ ${selectedTransfer.raw.destination}`
                              : selectedTransfer.raw.infoHash}
                          </div>
                          {selectedTransfer.error && (
                            <div className="mt-1 text-rose-400">Error: {selectedTransfer.error}</div>
                          )}
                        </div>
                      </div>
                    ) : (
                      <div className="flex h-full items-center justify-center text-xs text-neutral-500">
                        Select a transfer row above to inspect its details.
                      </div>
                    )
                  )}

                  {inspectorTab === 'controls' && (
                    selectedTransfer ? (
                      <div className="flex flex-wrap items-center gap-2 text-xs">
                        <button
                          onClick={() => handleResumeTransfer(selectedTransfer)}
                          className="rounded-md bg-emerald-600 px-3 py-1.5 font-semibold text-white hover:bg-emerald-500"
                        >
                          Resume
                        </button>
                        <button
                          onClick={() => handlePauseTransfer(selectedTransfer)}
                          className="rounded-md bg-amber-600 px-3 py-1.5 font-semibold text-white hover:bg-amber-500"
                        >
                          Pause
                        </button>
                        <button
                          onClick={() => handleRemoveTransfer(selectedTransfer)}
                          className="rounded-md bg-rose-600 px-3 py-1.5 font-semibold text-white hover:bg-rose-500"
                        >
                          Remove
                        </button>
                        {selectedTransfer.kind === 'http' && (
                          <button
                            onClick={async () => {
                              const ok = await copyToClipboard(selectedTransfer.raw.destination);
                              showToast(ok ? 'File path copied' : 'Could not copy file path');
                            }}
                            className="rounded-md border border-[#1E292B] px-3 py-1.5 text-neutral-200 hover:bg-[#1E292B]"
                          >
                            Copy File Path
                          </button>
                        )}
                      </div>
                    ) : (
                      <div className="flex h-full items-center justify-center text-xs text-neutral-500">
                        Select a transfer row above to control it.
                      </div>
                    )
                  )}
                </div>
              )}
            </div>
          </div>
        </div>
      ) : (
        <div className="min-h-0 flex-1 overflow-y-auto p-3 pb-5 md:p-5">
          {view === 'media' && (
            <div className="mx-auto w-full max-w-3xl space-y-4">
              <div className="flex items-start gap-3">
                <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl border border-emerald-500/30 bg-emerald-500/10 text-emerald-400">
                  <Icon name="media" className="h-5 w-5" />
                </div>
                <div>
                  <h2 className="text-lg font-semibold tracking-tight text-neutral-100">Media Grabber</h2>
                  <p className="text-xs text-neutral-400">
                    Paste an HLS (.m3u8) or DASH (.mpd) stream link to inspect qualities and download.
                  </p>
                </div>
              </div>
              <form
                onSubmit={handleAnalyzeMedia}
                className="flex flex-col gap-2 rounded-2xl border border-[#1E292B] bg-[#12181A] p-3 sm:flex-row sm:items-center"
              >
                <div className="flex min-w-0 flex-1 items-center gap-2 rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 focus-within:border-emerald-500/60">
                  <Icon name="link" className="h-4 w-4 shrink-0 text-neutral-500" />
                  <input
                    type="url"
                    value={mediaUrl}
                    onChange={(e) => setMediaUrl(e.target.value)}
                    placeholder="https://example.com/master.m3u8"
                    className="min-w-0 flex-1 bg-transparent py-2.5 text-sm text-neutral-100 outline-none placeholder:text-neutral-500"
                  />
                  {mediaUrl && (
                    <button
                      type="button"
                      onClick={() => {
                        setMediaUrl('');
                        setMediaAnalysis(null);
                        setMediaStatusMsg(null);
                      }}
                      className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-neutral-500 hover:bg-[#1E292B] hover:text-neutral-200"
                      aria-label="Clear media URL"
                    >
                      <Icon name="x" className="h-3.5 w-3.5" />
                    </button>
                  )}
                </div>
                <button
                  type="submit"
                  disabled={mediaBusy || !mediaUrl.trim()}
                  className="flex min-h-[42px] shrink-0 items-center justify-center gap-1.5 rounded-xl bg-emerald-500 px-4 py-2 text-sm font-semibold text-white hover:bg-emerald-400 disabled:opacity-50"
                >
                  {mediaBusy ? 'Analyzingâ€¦' : 'Analyze Stream'}
                </button>
              </form>

              {mediaStatusMsg && (
                <div className="flex items-center gap-2 rounded-xl border border-emerald-500/30 bg-emerald-500/10 p-3 text-sm text-emerald-300">
                  <Icon name="check" className="h-4 w-4 shrink-0" />
                  {mediaStatusMsg}
                </div>
              )}

              {mediaAnalysis && (
                <div className="space-y-4 rounded-2xl border border-[#1E292B] bg-[#12181A] p-4 sm:p-5">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="text-sm font-semibold text-neutral-100">
                      Stream Type: <span className="text-emerald-400">{mediaAnalysis.kind}</span>
                    </div>
                    <span
                      className={`rounded-full px-3 py-1 text-xs font-medium tabular-nums ${
                        mediaAnalysis.protection.status === 'drm_protected_media'
                          ? 'bg-amber-500/15 text-amber-300'
                          : 'bg-[#1E292B] text-neutral-300'
                      }`}
                    >
                      DRM: {mediaAnalysis.protection.status}
                    </span>
                  </div>
                  <div className="flex flex-wrap gap-x-4 gap-y-1 text-[11px] text-neutral-400 tabular-nums">
                    <span>{mediaAnalysis.qualities.length} quality option(s)</span>
                    <span>{mediaAnalysis.segmentsCount} segments</span>
                    {mediaAnalysis.durationSecs ? <span>{formatEta(Math.round(mediaAnalysis.durationSecs))} duration</span> : null}
                    {mediaAnalysis.estimatedSizeBytes ? <span>â‰ˆ {formatBytes(mediaAnalysis.estimatedSizeBytes)}</span> : null}
                  </div>

                  {mediaAnalysis.protection.status === 'drm_protected_media' && (
                    <div className="rounded-lg border border-amber-500/40 bg-amber-500/10 p-3 text-xs text-amber-300">
                      {mediaAnalysis.protection.notes}
                    </div>
                  )}

                  <div className="grid gap-4 sm:grid-cols-2">
                    <div>
                      <label className="text-xs text-neutral-400">Video Quality</label>
                      <select
                        value={selectedQualityIdx}
                        onChange={(e) => setSelectedQualityIdx(Number(e.target.value))}
                        className="mt-1 w-full rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-2 text-sm outline-none focus:border-emerald-500/60"
                      >
                        {mediaAnalysis.qualities.map((q, i) => (
                          <option key={q.id} value={i}>
                            {q.label} {q.bandwidth ? `(${Math.round(q.bandwidth / 1000)} kbps)` : ''}
                          </option>
                        ))}
                      </select>
                    </div>
                    <div>
                      <label className="text-xs text-neutral-400">Audio Track</label>
                      <select
                        value={selectedAudioIdx}
                        onChange={(e) => setSelectedAudioIdx(Number(e.target.value))}
                        className="mt-1 w-full rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-2 text-sm outline-none focus:border-emerald-500/60"
                      >
                        <option value={-1}>Default / Muxed</option>
                        {mediaAnalysis.audioTracks.map((a, i) => (
                          <option key={a.id} value={i}>
                            {a.name} ({a.language})
                          </option>
                        ))}
                      </select>
                    </div>
                  </div>

                  <div className="flex flex-col gap-3 sm:flex-row sm:items-end">
                    <div className="min-w-0 flex-1">
                      <label className="text-xs text-neutral-400">Output Filename</label>
                      <input
                        type="text"
                        value={mediaFilename}
                        onChange={(e) => setMediaFilename(e.target.value)}
                        className="mt-1 w-full rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-2 text-sm outline-none focus:border-emerald-500/60"
                      />
                    </div>
                    <button
                      onClick={handleDownloadMedia}
                      disabled={
                        mediaBusy ||
                        mediaAnalysis.protection.status === 'drm_protected_media' ||
                        mediaAnalysis.protection.status === 'encrypted_media'
                      }
                      className="flex min-h-[42px] items-center justify-center gap-1.5 rounded-xl bg-emerald-500 px-5 py-2 text-sm font-semibold text-white hover:bg-emerald-400 disabled:opacity-40"
                    >
                      <Icon name="download" className="h-4 w-4" />
                      {mediaBusy ? 'Startingâ€¦' : 'Download Stream'}
                    </button>
                  </div>
                </div>
              )}
            </div>
          )}

          {view === 'browser' && (
            <div className="flex h-full flex-col gap-3">
              {/* Solid Top Browser Bar (status-bar safe, never overlapping page) */}
              <div className="flex flex-col">
                <form
                  onSubmit={handleBrowserNavigate}
                  className={`flex items-center gap-1.5 rounded-xl border p-1.5 ${
                    resolvedTheme === 'light'
                      ? 'border-slate-200 bg-white text-slate-900'
                      : 'border-neutral-800 bg-neutral-900'
                  }`}
                >
                  <button
                    type="button"
                    onClick={() => setShowBrowserTabsModal((v) => !v)}
                    className={`flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border text-xs font-bold ${
                      privateMode
                        ? 'border-amber-500/50 bg-amber-500/15 text-amber-300'
                        : resolvedTheme === 'light'
                          ? 'border-slate-300 bg-slate-100 text-slate-800 hover:bg-slate-200'
                          : 'border-neutral-700 bg-neutral-950 text-neutral-200 hover:bg-neutral-800'
                    }`}
                    title="Manage Tabs"
                  >
                    {privateMode ? 'ðŸ•µ' : tabs.length}
                  </button>
                  <div
                    className={`flex min-w-0 flex-1 items-center gap-1.5 rounded-lg px-2.5 py-1 focus-within:ring-1 focus-within:ring-emerald-500 ${
                      resolvedTheme === 'light' ? 'bg-slate-100' : 'bg-neutral-950'
                    }`}
                  >
                    <span
                      className={`shrink-0 ${
                        browserUrl.startsWith('https://')
                          ? 'text-emerald-400'
                          : browserUrl.startsWith('http://')
                            ? 'text-amber-400'
                            : 'text-neutral-500'
                      }`}
                      title={browserUrl.startsWith('https://') ? 'Secure (HTTPS)' : 'Search or address'}
                    >
                      <Icon
                        name={browserUrl.startsWith('https://') ? 'lock' : 'browser'}
                        className="h-3.5 w-3.5"
                      />
                    </span>
                    <input
                      type="text"
                      value={browserUrl}
                      onChange={(e) => setBrowserUrl(e.target.value)}
                      onFocus={(e) => e.currentTarget.select()}
                      placeholder="Search or type URL / magnet:?..."
                      className={`min-w-0 flex-1 bg-transparent py-0.5 text-xs outline-none sm:text-sm ${
                        resolvedTheme === 'light' ? 'text-slate-900' : 'text-neutral-100'
                      }`}
                    />
                    {browserUrl && (
                      <button
                        type="button"
                        onClick={() => setBrowserUrl('')}
                        className="flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-neutral-500 hover:bg-neutral-800 hover:text-neutral-200"
                        aria-label="Clear address bar"
                        title="Clear address"
                      >
                        <Icon name="x" className="h-3 w-3" />
                      </button>
                    )}
                  </div>
                  <button
                    type="submit"
                    onClick={(e) => {
                      if (scanning) {
                        e.preventDefault();
                        setScanning(false);
                        showToast('Navigation cancelled');
                      }
                    }}
                    className={`flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border text-sm text-neutral-200 ${
                      scanning
                        ? 'border-rose-500/40 bg-rose-500/10 text-rose-300'
                        : 'border-[#1E292B] bg-[#0B0F10] hover:bg-[#1E292B]'
                    }`}
                    title={scanning ? 'Stop loading' : 'Go / Reload'}
                    aria-label={scanning ? 'Stop loading' : 'Go or reload'}
                  >
                    {scanning ? <Icon name="x" className="h-4 w-4" /> : <Icon name="refresh" className="h-4 w-4" />}
                  </button>
                  <button
                    type="button"
                    onClick={() => setShowCapturedDrawer((v) => !v)}
                    className={`relative flex h-8 shrink-0 items-center gap-1 rounded-lg px-2.5 text-xs font-semibold transition-colors ${
                      scannedLinks.length > 0
                        ? 'bg-emerald-600 text-white hover:bg-emerald-500'
                        : 'border border-neutral-700 bg-neutral-950 text-neutral-300 hover:bg-neutral-800'
                    }`}
                    title="Captured Videos, Subtitles, Audio & Files"
                  >
                    <span>â¬‡</span>
                    <span>{scannedLinks.length}</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setBrowserMenuPanel('menu');
                      setShowBrowserMenu((v) => !v);
                    }}
                    className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-[#1E292B] bg-[#0B0F10] text-sm text-neutral-300 hover:bg-[#1E292B]"
                    title="Browser Menu"
                    aria-label="Browser menu"
                  >
                    â‹®
                  </button>
                </form>
                <div className="mt-1 h-[2px] w-full overflow-hidden rounded-full bg-neutral-800">
                  <div
                    className={`h-full bg-emerald-400 transition-all duration-300 ${
                      scanning ? 'w-3/4 animate-pulse opacity-100' : 'w-0 opacity-0'
                    }`}
                  />
                </div>
              </div>

              {showFindInPage && (
                <div className="flex items-center gap-2 rounded-xl border border-neutral-800 bg-neutral-900 px-3 py-1.5 text-xs">
                  <input
                    type="text"
                    value={findQuery}
                    onChange={(e) => setFindQuery(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') {
                        e.preventDefault();
                        handleFindInPage();
                      }
                    }}
                    placeholder="Find in page..."
                    className="min-w-0 flex-1 bg-transparent text-neutral-100 outline-none placeholder:text-neutral-500"
                  />
                  <button
                    type="button"
                    onClick={handleFindInPage}
                    className="rounded-md bg-emerald-600 px-2.5 py-1 text-[11px] font-semibold text-white hover:bg-emerald-500"
                  >
                    Find
                  </button>
                  <button
                    type="button"
                    onClick={() => setShowFindInPage(false)}
                    className="text-neutral-400 hover:text-neutral-100"
                  >
                    âœ•
                  </button>
                </div>
              )}

              {tabs.length > 1 && (
                <div className="flex items-center gap-1.5 overflow-x-auto pb-0.5 text-xs">
                  {tabs.map((tab) => {
                    const active = tab.id === activeTabId;
                    return (
                      <div
                        key={tab.id}
                        className={`flex shrink-0 items-center gap-1.5 rounded-lg border px-2.5 py-1 ${
                          active
                            ? 'border-emerald-500/60 bg-emerald-600/15 text-emerald-300'
                            : 'border-neutral-800 bg-neutral-900 text-neutral-400 hover:text-neutral-200'
                        }`}
                      >
                        <button
                          type="button"
                          onClick={() => {
                            if (tab.id === activeTabId) return;
                            setActiveTabId(tab.id);
                            setBrowserUrl(tab.url);
                            if (!tab.url) {
                              setBrowseResult(null);
                              setBrowserPaneActive(false);
                            } else if (tab.url !== browserUrl || !browserPaneActive) {
                              navigateBrowser(tab.url, tab.id);
                            }
                          }}
                          className="max-w-[160px] truncate text-left"
                          title={tab.url || tab.title}
                        >
                          {tab.title || 'Start'}
                        </button>
                        <button
                          type="button"
                          onClick={() => {
                            const next = tabs.filter((t) => t.id !== tab.id);
                            if (next.length === 0) {
                              const fresh = { id: `tab-${Date.now()}`, title: 'Start', url: '' };
                              setTabs([fresh]);
                              setActiveTabId(fresh.id);
                              setBrowserUrl('');
                              setBrowseResult(null);
                              setBrowserPaneActive(false);
                              return;
                            }
                            setTabs(next);
                            if (active) {
                              const target = next[next.length - 1];
                              setActiveTabId(target.id);
                              setBrowserUrl(target.url);
                              if (!target.url) {
                                setBrowseResult(null);
                                setBrowserPaneActive(false);
                              } else {
                                navigateBrowser(target.url, target.id);
                              }
                            }
                          }}
                          className="ml-1 text-neutral-500 hover:text-rose-400"
                          title="Close Tab"
                        >
                          Ã—
                        </button>
                      </div>
                    );
                  })}
                </div>
              )}

              {/* Right-Side Slide-Over Browser Drawer (â‹®) */}
              {showBrowserMenu && (
                <div
                  className="fixed inset-0 z-50 flex justify-end bg-black/60 backdrop-blur-sm"
                  onClick={() => {
                    setShowBrowserMenu(false);
                    setBrowserMenuPanel('menu');
                  }}
                >
                  <div
                    onClick={(e) => e.stopPropagation()}
                    className={`flex h-full w-80 max-w-[88vw] flex-col overflow-y-auto border-l p-4 text-xs shadow-2xl ${
                      resolvedTheme === 'light'
                        ? 'border-slate-200 bg-white text-slate-900'
                        : 'border-[#1E292B] bg-[#12181A] text-neutral-100'
                    }`}
                  >
                    <div className="mb-3 flex items-center justify-between border-b border-[#1E292B] pb-2.5">
                      <div className="flex items-center gap-2">
                        {browserMenuPanel !== 'menu' && (
                          <button
                            type="button"
                            onClick={() => setBrowserMenuPanel('menu')}
                            className="flex h-8 w-8 items-center justify-center rounded-lg text-neutral-400 hover:bg-[#1E292B] hover:text-neutral-100"
                            aria-label="Back to browser menu"
                          >
                            <Icon name="arrowLeft" className="h-4 w-4" />
                          </button>
                        )}
                        <span
                          className={`text-sm font-bold ${
                            resolvedTheme === 'light' ? 'text-slate-900' : 'text-neutral-100'
                          }`}
                        >
                          {browserMenuPanel === 'menu'
                            ? 'Browser Menu'
                            : browserMenuPanel === 'bookmarks'
                              ? `Bookmarks (${bookmarks.length})`
                              : `History (${history.length})`}
                        </span>
                      </div>
                      <button
                        type="button"
                        onClick={() => {
                          setShowBrowserMenu(false);
                          setBrowserMenuPanel('menu');
                        }}
                        className="flex h-8 w-8 items-center justify-center rounded-lg text-neutral-400 hover:bg-[#1E292B] hover:text-neutral-100"
                        aria-label="Close browser menu"
                      >
                        <Icon name="x" className="h-4 w-4" />
                      </button>
                    </div>

                    {browserMenuPanel === 'bookmarks' && (
                      <div className="space-y-1.5">
                        <button
                          type="button"
                          onClick={async () => {
                            if (!browserUrl || !/^https?:\/\//i.test(browserUrl)) {
                              showToast('Open a web page first');
                              return;
                            }
                            setBookmarks((prev) => (prev.includes(browserUrl) ? prev : [...prev, browserUrl]));
                            if (isTauri) {
                              try {
                                await invoke('add_bookmark', { url: browserUrl, title: formatTabTitle(browserUrl) });
                                showToast('Bookmark added');
                              } catch (e) {
                                setErrorMsg(String(e));
                                showToast('Could not save bookmark');
                              }
                            } else {
                              showToast('Bookmark added');
                            }
                          }}
                          className="flex w-full items-center justify-center gap-1.5 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3 py-2.5 font-medium text-emerald-300 hover:bg-emerald-500/20"
                        >
                          <Icon name="plus" className="h-3.5 w-3.5" /> Bookmark current page
                        </button>
                        {bookmarks.length === 0 ? (
                          <div className="rounded-xl border border-dashed border-[#1E292B] px-3 py-8 text-center text-neutral-500">
                            No bookmarks saved yet.
                          </div>
                        ) : (
                          bookmarks.map((bm) => (
                            <div
                              key={bm}
                              className="flex items-center gap-1.5 rounded-xl border border-[#1E292B] bg-[#0B0F10] px-2.5 py-2"
                            >
                              <button
                                type="button"
                                onClick={() => {
                                  setShowBrowserMenu(false);
                                  navigateBrowser(bm);
                                }}
                                className="min-w-0 flex-1 text-left"
                                title={bm}
                              >
                                <div className="truncate font-medium text-neutral-200">{formatTabTitle(bm)}</div>
                                <div className="truncate text-[10px] text-neutral-500">{bm}</div>
                              </button>
                              <button
                                type="button"
                                onClick={async () => {
                                  setBookmarks((prev) => prev.filter((x) => x !== bm));
                                  if (isTauri) {
                                    try {
                                      await invoke('remove_bookmark', { url: bm });
                                      showToast('Bookmark removed');
                                    } catch (e) {
                                      setErrorMsg(String(e));
                                    }
                                  }
                                }}
                                className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg text-neutral-500 hover:bg-rose-500/10 hover:text-rose-400"
                                aria-label="Remove bookmark"
                              >
                                <Icon name="trash" className="h-3.5 w-3.5" />
                              </button>
                            </div>
                          ))
                        )}
                      </div>
                    )}

                    {browserMenuPanel === 'history' && (
                      <div className="space-y-1.5">
                        <div className="flex items-center gap-2">
                          <input
                            type="text"
                            value={historySearch}
                            onChange={(e) => setHistorySearch(e.target.value)}
                            placeholder="Search history..."
                            className="min-w-0 flex-1 rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-2 text-xs outline-none placeholder:text-neutral-500 focus:border-emerald-500/60"
                          />
                          <button
                            type="button"
                            disabled={history.length === 0}
                            onClick={async () => {
                              if (!window.confirm('Clear all browsing history?')) return;
                              setHistory([]);
                              try {
                                if (isTauri) await invoke('clear_history');
                                showToast('History cleared');
                              } catch (e) {
                                setErrorMsg(String(e));
                              }
                            }}
                            className="shrink-0 rounded-xl border border-rose-500/30 bg-rose-500/10 px-2.5 py-2 text-[11px] font-medium text-rose-300 disabled:opacity-40"
                          >
                            Clear
                          </button>
                        </div>
                        {(() => {
                          const q = historySearch.trim().toLowerCase();
                          const rows = history.filter((h) => !q || h.toLowerCase().includes(q));
                          if (rows.length === 0) {
                            return (
                              <div className="rounded-xl border border-dashed border-[#1E292B] px-3 py-8 text-center text-neutral-500">
                                {history.length === 0 ? 'No browsing history yet.' : 'No history entries match your search.'}
                              </div>
                            );
                          }
                          return rows.map((h) => (
                            <div
                              key={h}
                              className="flex items-center gap-1.5 rounded-xl border border-[#1E292B] bg-[#0B0F10] px-2.5 py-2"
                            >
                              <button
                                type="button"
                                onClick={() => {
                                  setShowBrowserMenu(false);
                                  navigateBrowser(h);
                                }}
                                className="min-w-0 flex-1 text-left"
                                title={h}
                              >
                                <div className="truncate font-medium text-neutral-200">{formatTabTitle(h)}</div>
                                <div className="truncate text-[10px] text-neutral-500">{h}</div>
                              </button>
                              <button
                                type="button"
                                onClick={async () => {
                                  const ok = await copyToClipboard(h);
                                  showToast(ok ? 'Link copied' : 'Could not copy link');
                                }}
                                className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg text-neutral-500 hover:bg-[#1E292B] hover:text-neutral-200"
                                aria-label="Copy history link"
                              >
                                <Icon name="copy" className="h-3.5 w-3.5" />
                              </button>
                            </div>
                          ));
                        })()}
                      </div>
                    )}

                    {browserMenuPanel === 'menu' && (
                      <>
                        {/* Quick-action icon row */}
                        <div className="mb-3 grid grid-cols-6 gap-1 rounded-xl border border-[#1E292B] bg-[#0B0F10] p-1.5 text-center">
                          <button
                            type="button"
                            onClick={() => {
                              if (isTauri) invoke('browser_control', { action: 'back' }).catch((e) => showToast(String(e)));
                              setShowBrowserMenu(false);
                            }}
                            className="flex flex-col items-center gap-1 rounded-lg py-1.5 text-neutral-300 hover:bg-[#1E292B]"
                            title="Back"
                          >
                            <Icon name="arrowLeft" className="h-4 w-4" />
                            <span className="text-[9px]">Back</span>
                          </button>
                          <button
                            type="button"
                            onClick={() => {
                              if (isTauri) invoke('browser_control', { action: 'forward' }).catch((e) => showToast(String(e)));
                              setShowBrowserMenu(false);
                            }}
                            className="flex flex-col items-center gap-1 rounded-lg py-1.5 text-neutral-300 hover:bg-[#1E292B]"
                            title="Forward"
                          >
                            <Icon name="arrowRight" className="h-4 w-4" />
                            <span className="text-[9px]">Fwd</span>
                          </button>
                          <button
                            type="button"
                            onClick={async () => {
                              if (!browserUrl || !/^https?:\/\//i.test(browserUrl)) {
                                showToast('Open a web page first');
                                return;
                              }
                              setBookmarks((prev) => (prev.includes(browserUrl) ? prev : [...prev, browserUrl]));
                              if (isTauri) {
                                try {
                                  await invoke('add_bookmark', { url: browserUrl, title: formatTabTitle(browserUrl) });
                                  showToast('Bookmarked');
                                } catch (e) {
                                  setErrorMsg(String(e));
                                  showToast('Could not save bookmark');
                                }
                              } else {
                                showToast('Bookmarked');
                              }
                              setShowBrowserMenu(false);
                            }}
                            className="flex flex-col items-center gap-1 rounded-lg py-1.5 text-amber-400 hover:bg-[#1E292B]"
                            title="Bookmark"
                          >
                            <Icon name="star" className="h-4 w-4" />
                            <span className="text-[9px]">Save</span>
                          </button>
                          <button
                            type="button"
                            onClick={() => {
                              if (browserUrl) navigateBrowser(browserUrl);
                              setShowBrowserMenu(false);
                            }}
                            className="flex flex-col items-center gap-1 rounded-lg py-1.5 text-neutral-300 hover:bg-[#1E292B]"
                            title="Reload"
                          >
                            <Icon name="refresh" className="h-4 w-4" />
                            <span className="text-[9px]">Reload</span>
                          </button>
                          <button
                            type="button"
                            onClick={() => {
                              setShowBrowserMenu(false);
                              setView('settings');
                            }}
                            className="flex flex-col items-center gap-1 rounded-lg py-1.5 text-neutral-300 hover:bg-[#1E292B]"
                            title="Settings"
                          >
                            <Icon name="settings" className="h-4 w-4" />
                            <span className="text-[9px]">Settings</span>
                          </button>
                          <button
                            type="button"
                            onClick={() => {
                              setShowBrowserMenu(false);
                              setShowCapturedDrawer(true);
                            }}
                            className="flex flex-col items-center gap-1 rounded-lg py-1.5 text-emerald-400 hover:bg-[#1E292B]"
                            title="Captured Files"
                          >
                            <Icon name="download" className="h-4 w-4" />
                            <span className="text-[9px]">Capture</span>
                          </button>
                        </div>

                        {/* Tabs & Navigation */}
                        <div className="mb-3 space-y-1.5">
                          <div className="text-[10px] font-bold uppercase tracking-wider text-neutral-500">Tabs &amp; Navigation</div>
                          <button
                            type="button"
                            onClick={() => {
                              const id = `tab-${Date.now()}`;
                              setTabs((prev) => [...prev, { id, title: 'Start', url: '' }]);
                              setActiveTabId(id);
                              setBrowserUrl('');
                              setBrowseResult(null);
                              setBrowserPaneActive(false);
                              setShowBrowserMenu(false);
                            }}
                            className="flex w-full items-center justify-between rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-2.5 hover:bg-[#1E292B]"
                          >
                            <span className="flex items-center gap-2"><Icon name="plus" className="h-3.5 w-3.5" /> New Tab</span>
                            <span className="text-neutral-500 tabular-nums">{tabs.length}</span>
                          </button>
                          <button
                            type="button"
                            onClick={() => {
                              setPrivateMode((v) => !v);
                              showToast(!privateMode ? 'Private Incognito ON' : 'Private Incognito OFF');
                            }}
                            className={`flex w-full items-center justify-between rounded-xl border px-3 py-2.5 ${
                              privateMode
                                ? 'border-amber-500/40 bg-amber-500/15 text-amber-300'
                                : 'border-[#1E292B] bg-[#0B0F10] text-neutral-300'
                            }`}
                          >
                            <span>Private / Incognito</span>
                            <span className="tabular-nums">{privateMode ? 'ON' : 'OFF'}</span>
                          </button>
                          <button
                            type="button"
                            onClick={() => setBrowserMenuPanel('bookmarks')}
                            className="flex w-full items-center justify-between rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-2.5 hover:bg-[#1E292B]"
                          >
                            <span className="flex items-center gap-2"><Icon name="star" className="h-3.5 w-3.5 text-amber-400" /> Bookmarks</span>
                            <span className="flex items-center gap-1 text-neutral-500 tabular-nums">{bookmarks.length} <Icon name="chevronRight" className="h-3.5 w-3.5" /></span>
                          </button>
                          <button
                            type="button"
                            onClick={() => setBrowserMenuPanel('history')}
                            className="flex w-full items-center justify-between rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-2.5 hover:bg-[#1E292B]"
                          >
                            <span className="flex items-center gap-2"><Icon name="clock" className="h-3.5 w-3.5 text-sky-400" /> History</span>
                            <span className="flex items-center gap-1 text-neutral-500 tabular-nums">{history.length} <Icon name="chevronRight" className="h-3.5 w-3.5" /></span>
                          </button>
                          <button
                            type="button"
                            onClick={() => {
                              setShowBrowserMenu(false);
                              setView('transfers');
                            }}
                            className="flex w-full items-center justify-between rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-2.5 hover:bg-[#1E292B]"
                          >
                            <span className="flex items-center gap-2"><Icon name="transfers" className="h-3.5 w-3.5 text-emerald-400" /> Return to ADM Transfers</span>
                          </button>
                        </div>

                        {/* Ad-Blocker */}
                        <div className="mb-3 space-y-1.5">
                          <div className="text-[10px] font-bold uppercase tracking-wider text-neutral-500">Ad-Blocker &amp; Privacy</div>
                          <button
                            type="button"
                            onClick={async () => {
                              const next = !shieldsEnabled;
                              setAdblockState((prev) => ({ ...prev, shieldsEnabled: next }));
                              if (isTauri) {
                                try {
                                  const updated = await invoke<AdblockState>('set_shields_enabled', { enabled: next });
                                  setAdblockState(updated);
                                  showToast(next ? 'Shields ON' : 'Shields OFF');
                                } catch (e) {
                                  setAdblockState((prev) => ({ ...prev, shieldsEnabled: !next }));
                                  setErrorMsg(String(e));
                                }
                              }
                            }}
                            className={`flex w-full items-center justify-between rounded-xl border px-3 py-2.5 font-medium ${
                              shieldsEnabled
                                ? 'border-emerald-500/40 bg-emerald-500/15 text-emerald-300'
                                : 'border-[#1E292B] bg-[#0B0F10] text-neutral-400'
                            }`}
                          >
                            <span className="flex items-center gap-2"><Icon name="shield" className="h-3.5 w-3.5" /> Block Ads</span>
                            <span className="tabular-nums">{shieldsEnabled ? `ON Â· ${shieldsBlocked.toLocaleString()} blocked` : 'OFF'}</span>
                          </button>
                          {browserUrl && (
                            <button
                              type="button"
                              onClick={async () => {
                                try {
                                  const host = new URL(browserUrl).hostname;
                                  if (isTauri && host) {
                                    const updated = await invoke<AdblockState>('toggle_site_allowlist', { host });
                                    setAdblockState(updated);
                                    const nowAllowed = updated.allowlistedSites.some(
                                      (d) => host === d || host.endsWith(`.${d}`)
                                    );
                                    showToast(nowAllowed ? `Ads allowed on ${host}` : `Ads blocked on ${host}`);
                                  }
                                } catch (e) {
                                  setErrorMsg(String(e));
                                }
                              }}
                              className="flex w-full items-center justify-between rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-2.5 text-neutral-300 hover:bg-[#1E292B]"
                            >
                              <span>Allow ads on this site</span>
                              <span className="text-[11px] text-neutral-500">
                                {(() => {
                                  try {
                                    const host = new URL(browserUrl).hostname.toLowerCase();
                                    return adblockState.allowlistedSites.some((d) => host === d || host.endsWith(`.${d}`)) ? 'ON' : 'OFF';
                                  } catch {
                                    return '';
                                  }
                                })()}
                              </span>
                            </button>
                          )}
                          <button
                            type="button"
                            onClick={() => {
                              setShowFiltersModal(true);
                              setShowBrowserMenu(false);
                            }}
                            className="flex w-full items-center justify-between rounded-xl border border-purple-500/30 bg-purple-500/10 px-3 py-2.5 text-purple-300 hover:bg-purple-500/20"
                          >
                            <span className="flex items-center gap-2"><Icon name="sliders" className="h-3.5 w-3.5" /> Hosts &amp; Custom Filters</span>
                            <span className="text-[11px] tabular-nums">{adblockState.customDomains.length} custom</span>
                          </button>
                        </div>

                        {/* Granular What to Capture */}
                        <div className="mb-3 space-y-1.5">
                          <div className="text-[10px] font-bold uppercase tracking-wider text-neutral-500">What to Capture</div>
                          <div className="grid grid-cols-2 gap-1.5">
                            {([
                              ['video', 'Video'],
                              ['audio', 'Audio'],
                              ['documents', 'Documents'],
                              ['subtitles', 'Subtitles'],
                              ['torrents', 'Torrents'],
                            ] as const).map(([key, label]) => (
                              <label
                                key={key}
                                className="flex cursor-pointer items-center justify-between rounded-xl border border-[#1E292B] bg-[#0B0F10] px-2.5 py-2 text-neutral-300"
                              >
                                <span>{label}</span>
                                <input
                                  type="checkbox"
                                  checked={captureEnabledTypes[key]}
                                  onChange={(e) => {
                                    const next = { ...captureEnabledTypes, [key]: e.target.checked };
                                    setCaptureEnabledTypes(next);
                                    try {
                                      localStorage.setItem('adm_capture_types', JSON.stringify(next));
                                    } catch {
                                      // ignore storage errors
                                    }
                                  }}
                                  className="h-4 w-4 accent-emerald-500"
                                />
                              </label>
                            ))}
                          </div>
                        </div>

                        {/* Power Tools */}
                        <div className="mb-3 space-y-1.5">
                          <div className="text-[10px] font-bold uppercase tracking-wider text-neutral-500">Power Tools</div>
                          <button
                            type="button"
                            onClick={() => {
                              const next = !desktopSite;
                              setDesktopSite(next);
                              if (isTauri) {
                                invoke('browser_control', { action: next ? 'desktop_on' : 'desktop_off' }).catch((e) =>
                                  setErrorMsg(String(e))
                                );
                              }
                              showToast(next ? 'Desktop site UA enabled' : 'Mobile site UA enabled');
                            }}
                            className={`flex w-full items-center justify-between rounded-xl border px-3 py-2.5 ${
                              desktopSite
                                ? 'border-emerald-500/40 bg-emerald-500/15 text-emerald-300'
                                : 'border-[#1E292B] bg-[#0B0F10] text-neutral-300'
                            }`}
                          >
                            <span className="flex items-center gap-2"><Icon name="monitor" className="h-3.5 w-3.5" /> Desktop Site</span>
                            <span className="tabular-nums">{desktopSite ? 'ON' : 'OFF'}</span>
                          </button>
                          <button
                            type="button"
                            onClick={() => {
                              setShowFindInPage(true);
                              setShowBrowserMenu(false);
                            }}
                            className="flex w-full items-center justify-between rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-2.5 text-neutral-300 hover:bg-[#1E292B]"
                          >
                            <span className="flex items-center gap-2"><Icon name="search" className="h-3.5 w-3.5" /> Find in page</span>
                          </button>
                          <button
                            type="button"
                            onClick={async () => {
                              const target = browserUrl.trim() || 'https://www.google.com';
                              if (navigator.share) {
                                try {
                                  await navigator.share({ title: formatTabTitle(target), url: target });
                                } catch {
                                  // user cancelled share sheet
                                }
                              } else {
                                const ok = await copyToClipboard(target);
                                showToast(ok ? 'Page URL copied' : 'Could not copy URL');
                              }
                              setShowBrowserMenu(false);
                            }}
                            className="flex w-full items-center justify-between rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-2.5 text-neutral-300 hover:bg-[#1E292B]"
                          >
                            <span className="flex items-center gap-2"><Icon name="send" className="h-3.5 w-3.5" /> Share page URL</span>
                          </button>
                          <button
                            type="button"
                            onClick={() => {
                              const target = browserUrl.trim() || 'https://www.google.com';
                              if (isTauri) {
                                invoke('open_external_url', { url: target }).catch((err) => setErrorMsg(String(err)));
                              }
                              setShowBrowserMenu(false);
                            }}
                            className="flex w-full items-center justify-between rounded-xl border border-sky-500/30 bg-sky-500/10 px-3 py-2.5 text-sky-300 hover:bg-sky-500/20"
                          >
                            <span className="flex items-center gap-2"><Icon name="external" className="h-3.5 w-3.5" /> Open in external browser</span>
                          </button>
                          <div className="grid grid-cols-2 gap-1.5">
                            <button
                              type="button"
                              onClick={() => {
                                showToast('Cookies stay isolated inside the native WebView sandbox');
                                setShowBrowserMenu(false);
                              }}
                              className="rounded-xl border border-[#1E292B] bg-[#0B0F10] px-2 py-2 text-[11px] text-neutral-300 hover:bg-[#1E292B]"
                            >
                              Cookies Info
                            </button>
                            <button
                              type="button"
                              onClick={() => {
                                if (isTauri) invoke('browser_control', { action: 'reload' }).catch((e) => showToast(String(e)));
                                setShowBrowserMenu(false);
                              }}
                              className="rounded-xl border border-[#1E292B] bg-[#0B0F10] px-2 py-2 text-[11px] text-neutral-300 hover:bg-[#1E292B]"
                            >
                              Reload Page
                            </button>
                          </div>
                        </div>

                        {/* Session */}
                        <div className="mt-auto space-y-1.5 border-t border-[#1E292B] pt-3">
                          <button
                            type="button"
                            onClick={() => {
                              try {
                                localStorage.setItem('adm_browser_tabs', JSON.stringify(tabs));
                                localStorage.setItem('adm_browser_active_tab', activeTabId);
                              } catch {
                                // ignore storage errors
                              }
                              setShowBrowserMenu(false);
                              setView('transfers');
                              showToast(`Tabs saved (${tabs.length})`);
                            }}
                            className="w-full rounded-xl border border-[#1E292B] bg-[#1E292B] py-2.5 font-medium text-neutral-200 hover:bg-[#1E292B]/80"
                          >
                            Remember tabs &amp; Return to ADM
                          </button>
                          <button
                            type="button"
                            onClick={() => {
                              if (!window.confirm('Close all tabs and exit the browser?')) return;
                              const id = `tab-${Date.now()}`;
                              setTabs([{ id, title: 'Start', url: '' }]);
                              setActiveTabId(id);
                              setBrowserUrl('');
                              setBrowseResult(null);
                              setBrowserPaneActive(false);
                              setBrowserMenuPanel('menu');
                              if (isTauri) invoke('browser_control', { action: 'close' }).catch((e) => setErrorMsg(String(e)));
                              setShowBrowserMenu(false);
                              setView('transfers');
                              showToast('All tabs closed');
                            }}
                            className="w-full rounded-xl border border-rose-500/30 bg-rose-500/10 py-2.5 font-medium text-rose-300 hover:bg-rose-500/20"
                          >
                            Close all tabs &amp; Exit Browser
                          </button>
                        </div>
                      </>
                    )}
                  </div>
                </div>
              )}

              {/* Tab Switcher Modal */}
              {showBrowserTabsModal && (
                <div className="rounded-xl border border-neutral-800 bg-neutral-900 p-3 text-xs">
                  <div className="mb-2 flex items-center justify-between">
                    <span className="font-semibold text-neutral-200">Open Tabs ({tabs.length})</span>
                    <button
                      type="button"
                      onClick={() => {
                        const id = `tab-${Date.now()}`;
                        setTabs((prev) => [...prev, { id, title: 'Start', url: '' }]);
                        setActiveTabId(id);
                        setBrowserUrl('');
                        setBrowseResult(null);
                        setBrowserPaneActive(false);
                        setShowBrowserTabsModal(false);
                      }}
                      className="rounded-lg bg-emerald-600 px-2.5 py-1 font-semibold text-white"
                    >
                      + New Tab
                    </button>
                  </div>
                  <div className="grid gap-1.5 sm:grid-cols-2">
                    {tabs.map((tab) => (
                      <div
                        key={tab.id}
                        className={`flex items-center justify-between rounded-lg border px-2.5 py-2 ${
                          tab.id === activeTabId ? 'border-emerald-500/50 bg-emerald-500/10' : 'border-neutral-800 bg-neutral-950'
                        }`}
                      >
                        <button
                          type="button"
                          onClick={() => {
                            setActiveTabId(tab.id);
                            setBrowserUrl(tab.url);
                            setShowBrowserTabsModal(false);
                            if (tab.url) navigateBrowser(tab.url, tab.id);
                            else { setBrowseResult(null); setBrowserPaneActive(false); }
                          }}
                          className="min-w-0 flex-1 truncate text-left font-medium text-neutral-200"
                        >
                          {tab.title || formatTabTitle(tab.url)}
                        </button>
                        {tabs.length > 1 && (
                          <button
                            type="button"
                            onClick={() => {
                              const nextTabs = tabs.filter((t) => t.id !== tab.id);
                              setTabs(nextTabs);
                              if (tab.id === activeTabId && nextTabs.length > 0) {
                                const fallback = nextTabs[0];
                                setActiveTabId(fallback.id);
                                setBrowserUrl(fallback.url);
                                if (fallback.url) {
                                  navigateBrowser(fallback.url, fallback.id);
                                } else {
                                  setBrowseResult(null);
                                  setBrowserPaneActive(false);
                                }
                              }
                            }}
                            className="ml-2 text-neutral-500 hover:text-rose-400"
                          >âœ•</button>
                        )}
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {/* â¬‡ Smart Capture Picker Drawer (Categorized, Recommended Video, Subtitle Languages) */}
              {showCapturedDrawer && (() => {
                const filteredByPref = scannedLinks.filter((l) => {
                  if (['directvideo', 'hls', 'dash'].includes(l.kind)) return captureEnabledTypes.video;
                  if (l.kind === 'directaudio') return captureEnabledTypes.audio;
                  if (l.kind === 'subtitle') return captureEnabledTypes.subtitles;
                  if (l.kind === 'torrent') return captureEnabledTypes.torrents;
                  return captureEnabledTypes.documents;
                });
                const hasVariantHls = filteredByPref.some((l) => l.kind === 'hls' && !/master\.m3u8/i.test(l.url));
                const cleanedList = filteredByPref.filter((l) => !(hasVariantHls && l.kind === 'hls' && /master\.m3u8/i.test(l.url)));
                const bestVideoUrl = cleanedList
                  .filter((l) => ['directvideo', 'hls', 'dash'].includes(l.kind))
                  .sort((a, b) => {
                    const qa = parseInt((a.quality || '').replace(/\D/g, ''), 10) || 0;
                    const qb = parseInt((b.quality || '').replace(/\D/g, ''), 10) || 0;
                    return qb - qa || (b.sizeBytes || 0) - (a.sizeBytes || 0);
                  })[0]?.url;

                const catCounts = {
                  all: cleanedList.length,
                  video: cleanedList.filter((l) => ['directvideo', 'hls', 'dash'].includes(l.kind)).length,
                  audio: cleanedList.filter((l) => l.kind === 'directaudio').length,
                  documents: cleanedList.filter((l) => ['document', 'archive', 'unknown'].includes(l.kind)).length,
                  subtitles: cleanedList.filter((l) => l.kind === 'subtitle').length,
                  torrents: cleanedList.filter((l) => l.kind === 'torrent').length,
                };
                const visibleItems = cleanedList.filter((l) => {
                  if (captureFilter === 'all') return true;
                  if (captureFilter === 'video') return ['directvideo', 'hls', 'dash'].includes(l.kind);
                  if (captureFilter === 'audio') return l.kind === 'directaudio';
                  if (captureFilter === 'documents') return ['document', 'archive', 'unknown'].includes(l.kind);
                  if (captureFilter === 'subtitles') return l.kind === 'subtitle';
                  return l.kind === 'torrent';
                });

                return (
                  <div className="rounded-xl border border-emerald-500/30 bg-neutral-900 p-3">
                    <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
                      <span className="text-xs font-semibold text-emerald-400">
                        Captured Files ({cleanedList.length})
                      </span>
                      <div className="flex items-center gap-2 text-[11px]">
                        {selectedCapturedUrls.length > 0 && (
                          <button
                            type="button"
                            onClick={async () => {
                              const picked = visibleItems.filter((x) => selectedCapturedUrls.includes(x.url));
                              if (picked.length === 0) {
                                showToast('Select at least one captured item first');
                                return;
                              }
                              if (picked.length === 1) {
                                setShowCapturedDrawer(false);
                                setAddSheetData(null);
                                setView('transfers');
                                await openAddSheetFromCapture(picked[0]).catch((err) => setErrorMsg(String(err)));
                              } else {
                                let queued = 0;
                                let failed = 0;
                                for (const item of picked) {
                                  try {
                                    await invoke('download_captured_item', {
                                      url: item.url,
                                      filename: item.filename || null,
                                      kind: item.kind,
                                      headers: item.headers || {},
                                    });
                                    queued += 1;
                                  } catch {
                                    failed += 1;
                                  }
                                }
                                setSelectedCapturedUrls([]);
                                setShowCapturedDrawer(false);
                                setView('transfers');
                                await refreshDownloads();
                                await refreshTorrents();
                                showToast(
                                  failed > 0
                                    ? `Queued ${queued} item(s), ${failed} failed`
                                    : `Queued ${queued} item(s)`
                                );
                              }
                            }}
                            className="rounded bg-emerald-600 px-2 py-0.5 font-semibold text-white hover:bg-emerald-500"
                          >
                            Download Selected ({selectedCapturedUrls.length})
                          </button>
                        )}
                        {visibleItems.length > 0 && (
                          <button
                            type="button"
                            onClick={() =>
                              setSelectedCapturedUrls((prev) =>
                                prev.length === visibleItems.length ? [] : visibleItems.map((x) => x.url)
                              )
                            }
                            className="text-neutral-300 hover:text-white"
                          >
                            {selectedCapturedUrls.length === visibleItems.length ? 'Unselect All' : 'Select All'}
                          </button>
                        )}
                        {scannedLinks.length > 0 && (
                          <button
                            type="button"
                            onClick={async () => {
                              setScannedLinks([]);
                              setSelectedCapturedUrls([]);
                              try {
                                if (isTauri) await invoke('clear_captured_media');
                                showToast('Captured list cleared');
                              } catch (e) {
                                setErrorMsg(String(e));
                              }
                            }}
                            className="text-neutral-400 hover:text-neutral-200"
                          >
                            Clear All
                          </button>
                        )}
                      </div>
                    </div>

                    {/* Category Tabs */}
                    <div
                      className="no-scrollbar mb-2.5 flex scroll-smooth gap-1 overflow-x-auto pb-1 pr-6 text-[11px]"
                      style={{
                        maskImage: 'linear-gradient(to right, #000 0, #000 calc(100% - 20px), transparent 100%)',
                        WebkitMaskImage: 'linear-gradient(to right, #000 0, #000 calc(100% - 20px), transparent 100%)',
                      }}
                    >
                      {([
                        ['all', `All (${catCounts.all})`],
                        ['video', `Video (${catCounts.video})`],
                        ['audio', `Audio (${catCounts.audio})`],
                        ['documents', `Docs (${catCounts.documents})`],
                        ['subtitles', `Subtitles (${catCounts.subtitles})`],
                        ['torrents', `Torrents (${catCounts.torrents})`],
                      ] as const).map(([key, label]) => (
                        <button
                          key={key}
                          type="button"
                          onClick={() => setCaptureFilter(key)}
                          className={`shrink-0 rounded-lg px-2.5 py-1 font-medium ${
                            captureFilter === key ? 'bg-emerald-600 text-white' : 'bg-neutral-950 text-neutral-400 hover:text-neutral-200'
                          }`}
                        >
                          {label}
                        </button>
                      ))}
                    </div>

                    {visibleItems.length === 0 ? (
                      <div className="text-xs text-neutral-400">
                        Nothing captured in this category yet. Play a video or open a media/file link to capture it here.
                      </div>
                    ) : (
                      <div className="max-h-64 space-y-1.5 overflow-y-auto pr-1">
                        {visibleItems.map((l) => {
                          const isRec = l.url === bestVideoUrl;
                          const safeFilename = cleanMetaText(l.filename);
                          const safeHost = cleanMetaText(l.host);
                          const safeQuality = cleanMetaText(l.quality);
                          const subLang = l.kind === 'subtitle' ? inferLangLabel(l.url, safeFilename) : null;
                          const displayName =
                            ['hls', 'dash'].includes(l.kind) && !/\.(mp4|mkv)$/i.test(safeFilename)
                              ? `${(safeFilename || 'stream').replace(/\.(m3u8|mpd)$/i, '')}.mp4`
                              : safeFilename || l.url;
                          const isChecked = selectedCapturedUrls.includes(l.url);
                          return (
                            <div
                              key={l.url}
                              className={`flex items-center justify-between gap-2 rounded-lg border bg-neutral-950 p-2 text-xs ${
                                isRec ? 'border-emerald-500/40' : 'border-neutral-800'
                              }`}
                            >
                              <input
                                type="checkbox"
                                checked={isChecked}
                                onChange={(e) =>
                                  setSelectedCapturedUrls((prev) =>
                                    e.target.checked ? [...prev, l.url] : prev.filter((u) => u !== l.url)
                                  )
                                }
                                className="h-3.5 w-3.5 shrink-0 accent-emerald-500"
                              />
                              <div className="min-w-0 flex-1">
                                <div className="flex items-center gap-1.5">
                                  <span className="truncate font-medium text-neutral-100">{displayName}</span>
                                  {isRec && (
                                    <span className="shrink-0 rounded bg-emerald-500/20 px-1.5 py-0.5 text-[9px] font-bold uppercase text-emerald-300">
                                      Recommended
                                    </span>
                                  )}
                                </div>
                                <div className="mt-0.5 flex flex-wrap items-center gap-1.5 text-[10px] text-neutral-400">
                                  <span className="rounded bg-emerald-500/15 px-1.5 py-0.5 font-semibold uppercase text-emerald-300">
                                    {l.kind}
                                  </span>
                                  {safeQuality && (
                                    <span className="rounded bg-purple-500/15 px-1.5 py-0.5 font-semibold text-purple-300">
                                      {safeQuality}
                                    </span>
                                  )}
                                  {subLang && (
                                    <span className="rounded bg-amber-500/15 px-1.5 py-0.5 font-semibold text-amber-300">
                                      {subLang}
                                    </span>
                                  )}
                                  {l.sizeBytes ? <span>{formatBytes(l.sizeBytes)}</span> : null}
                                  {safeHost && <span className="truncate">{safeHost}</span>}
                                </div>
                              </div>
                              <div className="flex shrink-0 items-center gap-1">
                                {l.kind !== 'torrent' && (
                                  <button
                                    type="button"
                                    onClick={() => {
                                      setShowCapturedDrawer(false);
                                      navigateBrowser(l.url);
                                    }}
                                    className="rounded border border-neutral-800 px-1.5 py-1 text-[10px] text-cyan-300 hover:bg-neutral-800"
                                    title="Preview / Play"
                                  >
                                    Preview
                                  </button>
                                )}
                                <button
                                  type="button"
                                  onClick={async () => {
                                    const ok = await copyToClipboard(l.url);
                                    showToast(ok ? 'Link copied' : 'Could not copy link');
                                  }}
                                  className="rounded border border-neutral-800 px-1.5 py-1 text-[10px] text-neutral-400 hover:text-neutral-200"
                                  title="Copy Link"
                                >
                                  Copy
                                </button>
                                <button
                                  type="button"
                                  onClick={() => {
                                    setShowCapturedDrawer(false);
                                    setAddSheetData(null);
                                    setQualityPickerItem(null);
                                    setQualityPickerAnalysis(null);
                                    setView('transfers');
                                    if (l.kind === 'torrent') setEngineFilter('torrent');
                                    void openAddSheetFromCapture(l).catch((err) =>
                                      setErrorMsg(err instanceof Error ? err.message : String(err))
                                    );
                                  }}
                                  className={`rounded px-2.5 py-1 text-[11px] font-semibold text-white ${
                                    l.kind === 'torrent' ? 'bg-purple-600 hover:bg-purple-500' : 'bg-emerald-600 hover:bg-emerald-500'
                                  }`}
                                >
                                  {l.kind === 'torrent' ? 'Add Torrent' : 'Download'}
                                </button>
                              </div>
                            </div>
                          );
                        })}
                      </div>
                    )}
                  </div>
                );
              })()}



              {/* Main Browser Content: Start Page (2nd Search Bar) OR Live Results/Page */}
              {!browseResult ? (
                <div
                  ref={browserPaneRef}
                  className="flex flex-1 flex-col items-center justify-center overflow-y-auto rounded-2xl border border-[#1E292B] bg-[#12181A]/60 px-4 py-8"
                >
                  <div className="mb-4 flex h-12 w-12 items-center justify-center rounded-2xl border border-emerald-500/30 bg-emerald-500/10 text-emerald-400">
                    <Icon name="search" className="h-5 w-5" />
                  </div>
                  <div className="text-2xl font-semibold tracking-tight text-neutral-100">
                    Search &amp; Grab
                  </div>
                  <div className="mb-5 mt-1 text-center text-xs text-neutral-400">
                    Search the web, enter an address, or paste a magnet link.
                  </div>
                  <form
                    onSubmit={handleBrowserNavigate}
                    className="flex w-full max-w-md items-center gap-2 rounded-full border border-[#1E292B] bg-[#0B0F10] px-4 py-1.5 shadow-lg focus-within:border-emerald-500/60"
                  >
                    <Icon name="search" className="h-4 w-4 shrink-0 text-neutral-500" />
                    <input
                      type="text"
                      value={browserUrl}
                      onChange={(e) => setBrowserUrl(e.target.value)}
                      placeholder="Keywords, URL, or magnet:?..."
                      className="min-w-0 flex-1 bg-transparent py-1.5 text-sm text-neutral-100 outline-none placeholder:text-neutral-500"
                    />
                    {browserUrl && (
                      <button
                        type="button"
                        onClick={() => setBrowserUrl('')}
                        className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-neutral-500 hover:bg-[#1E292B] hover:text-neutral-200"
                        aria-label="Clear search"
                      >
                        <Icon name="x" className="h-3.5 w-3.5" />
                      </button>
                    )}
                    <button
                      type="submit"
                      disabled={scanning || !browserUrl.trim()}
                      className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-emerald-500 text-white hover:bg-emerald-400 disabled:opacity-50"
                      aria-label="Go"
                    >
                      {scanning ? (
                        <span className="adm-pulse-dot text-xs">â€¦</span>
                      ) : (
                        <Icon name="arrowRight" className="h-4 w-4" />
                      )}
                    </button>
                  </form>
                  <div className="mt-6 flex flex-wrap justify-center gap-2 text-xs">
                    {[
                      ['Google', 'https://www.google.com'],
                      ['YouTube', 'https://www.youtube.com'],
                      ['Archive.org', 'https://archive.org'],
                      ['Ubuntu ISOs', 'https://releases.ubuntu.com'],
                      ['GitHub', 'https://github.com'],
                    ].map(([label, target]) => (
                      <button
                        key={label}
                        type="button"
                        onClick={() => navigateBrowser(target)}
                        className="rounded-full border border-[#1E292B] bg-[#12181A] px-3.5 py-1.5 text-neutral-300 hover:border-emerald-500/40 hover:text-white"
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                  {bookmarks.length > 0 && (
                    <div className="mt-6 w-full max-w-md">
                      <div className="mb-2 text-[10px] font-bold tracking-wider text-neutral-500 uppercase">
                        Bookmarks
                      </div>
                      <div className="flex flex-wrap gap-1.5 text-[11px]">
                        {bookmarks.slice(0, 8).map((bm) => (
                          <div
                            key={bm}
                            className="flex max-w-[210px] items-center gap-1 rounded-lg border border-[#1E292B] bg-[#0B0F10] py-1 pl-2 pr-1 text-neutral-300 hover:border-emerald-500/40"
                          >
                            <button
                              type="button"
                              onClick={() => navigateBrowser(bm)}
                              className="flex min-w-0 flex-1 items-center gap-1 truncate text-left"
                            >
                              <Icon name="star" className="h-3 w-3 shrink-0 text-amber-400" />
                              <span className="truncate">{formatTabTitle(bm)}</span>
                            </button>
                            <button
                              type="button"
                              onClick={async () => {
                                setBookmarks((prev) => prev.filter((x) => x !== bm));
                                if (isTauri) {
                                  try {
                                    await invoke('remove_bookmark', { url: bm });
                                    showToast('Bookmark removed');
                                  } catch (e) {
                                    setErrorMsg(String(e));
                                  }
                                }
                              }}
                              className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-neutral-500 hover:bg-rose-500/10 hover:text-rose-400"
                              title="Delete Bookmark"
                              aria-label="Delete bookmark"
                            >
                              <Icon name="x" className="h-3 w-3" />
                            </button>
                          </div>
                        ))}
                      </div>
                    </div>
                  )}
                  {history.length > 0 && (
                    <div className="mt-4 w-full max-w-md">
                      <div className="mb-2 flex items-center justify-between text-[10px] font-bold tracking-wider text-neutral-500 uppercase">
                        <span>Recent History</span>
                        <button
                          type="button"
                          onClick={async () => {
                            if (!window.confirm('Clear all browsing history?')) return;
                            setHistory([]);
                            try {
                              if (isTauri) await invoke('clear_history');
                              showToast('History cleared');
                            } catch (e) {
                              setErrorMsg(String(e));
                            }
                          }}
                          className="font-semibold text-neutral-400 hover:text-rose-400"
                        >
                          Clear
                        </button>
                      </div>
                      <div className="flex flex-wrap gap-1.5 text-[11px]">
                        {history.slice(0, 6).map((h) => (
                          <button
                            key={h}
                            type="button"
                            onClick={() => navigateBrowser(h)}
                            className="flex max-w-[200px] items-center gap-1 truncate rounded-lg border border-[#1E292B] bg-[#0B0F10] px-2.5 py-1 text-neutral-400 hover:text-neutral-200"
                          >
                            <Icon name="clock" className="h-3 w-3 shrink-0" />
                            <span className="truncate">{formatTabTitle(h)}</span>
                          </button>
                        ))}
                      </div>
                    </div>
                  )}
                </div>
              ) : (
                <div className="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto rounded-xl border border-neutral-800 bg-neutral-900/60 p-3">
                  <div className="flex items-center justify-between border-b border-neutral-800 pb-2">
                    <div className="min-w-0">
                      <div className="truncate text-xs font-semibold text-neutral-100">
                        {browseResult.title}
                      </div>
                      <div className="truncate text-[11px] text-neutral-500">
                        {browseResult.finalUrl}
                      </div>
                    </div>
                    <button
                      type="button"
                      onClick={() => setBrowseResult(null)}
                      className="shrink-0 rounded border border-neutral-700 px-2 py-1 text-[11px] text-neutral-300 hover:bg-neutral-800"
                    >
                      Home
                    </button>
                  </div>
                  {browseResult.links.length === 0 ? (
                    <div className="py-8 text-center text-xs text-neutral-400">
                      No links found on this page. Check the â¬‡ {scannedLinks.length} button above for captured media.
                    </div>
                  ) : (
                    <div className="space-y-1.5">
                      {browseResult.links.map((item) => (
                        <button
                          key={item.url}
                          type="button"
                          onClick={() => {
                            if (
                              /\.(m3u8|mpd|mp4|mkv|webm|mp3|m4a|aac|flac|wav|vtt|srt|pdf|zip|7z|rar|iso|exe|apk|torrent)(\?|$)/i.test(
                                item.url
                              ) ||
                              item.url.startsWith('magnet:?')
                            ) {
                              queueUrl(item.url).catch((err) => setErrorMsg(String(err)));
                            } else {
                              navigateBrowser(item.url);
                            }
                          }}
                          className="block w-full rounded-lg border border-neutral-800 bg-neutral-950/70 p-2.5 text-left hover:border-emerald-500/40"
                        >
                          <div className="truncate text-xs font-medium text-emerald-400">
                            {item.title}
                          </div>
                          <div className="truncate text-[10px] text-neutral-500">{item.url}</div>
                        </button>
                      ))}
                    </div>
                  )}
                </div>
              )}
            </div>
          )}

          {view === 'settings' && (
            <div className="mx-auto w-full max-w-3xl space-y-4 pb-4">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <h2 className="text-lg font-semibold tracking-tight text-neutral-100">Settings</h2>
                  <p className="text-xs text-neutral-400">
                    Downloads, speed, appearance, storage, and device transfer.
                  </p>
                </div>
                <div className="flex items-center gap-2">
                  {savedNotice && (
                    <span className="flex items-center gap-1 text-xs font-medium text-emerald-400">
                      <Icon name="check" className="h-3.5 w-3.5" /> Saved
                    </span>
                  )}
                  <button
                    type="button"
                    onClick={handleSaveSettings}
                    className="flex min-h-[40px] items-center gap-1.5 rounded-xl bg-emerald-500 px-4 py-2 text-sm font-semibold text-white hover:bg-emerald-400 active:scale-[0.98]"
                  >
                    <Icon name="check" className="h-4 w-4" /> Save Settings
                  </button>
                </div>
              </div>

              {/* Downloads */}
              <SettingsCard
                icon="folder"
                title="Downloads"
                subtitle="Where files are saved and how many run in parallel"
              >
                <div>
                  <label className="text-[11px] font-medium uppercase tracking-wide text-neutral-500">
                    Default Download Folder
                  </label>
                  <div className="mt-1.5 flex gap-2">
                    <input
                      type="text"
                      value={settings.defaultDestination}
                      onChange={(e) => {
                        setSettings({ ...settings, defaultDestination: e.target.value });
                        setDestError(null);
                      }}
                      placeholder={isAndroid ? 'e.g. /storage/emulated/0/Download/ADM' : 'e.g. C:\\Users\\...\\Downloads'}
                      className="min-w-0 flex-1 rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-2.5 text-sm outline-none placeholder:text-neutral-500 focus:border-emerald-500/60"
                    />
                    <button
                      type="button"
                      onClick={handlePickFolder}
                      className="flex min-h-[42px] shrink-0 items-center gap-1.5 rounded-xl border border-[#1E292B] bg-[#1E292B]/60 px-3 py-2 text-sm text-neutral-200 hover:bg-[#1E292B] active:scale-95"
                    >
                      <Icon name="folder" className="h-4 w-4" /> Select Location
                    </button>
                  </div>
                  {destError && (
                    <p className="mt-1.5 break-words text-xs text-rose-400">{destError}</p>
                  )}
                </div>
                <div className="grid grid-cols-2 gap-3">
                  <div>
                    <label className="text-[11px] font-medium uppercase tracking-wide text-neutral-500">
                      Max Concurrent
                    </label>
                    <input
                      type="number"
                      min={1}
                      max={10}
                      inputMode="numeric"
                      value={settings.maxConcurrentDownloads}
                      onChange={(e) =>
                        setSettings({ ...settings, maxConcurrentDownloads: Number(e.target.value) })
                      }
                      className="mt-1.5 w-full rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-2.5 text-sm tabular-nums outline-none focus:border-emerald-500/60"
                    />
                  </div>
                  <div>
                    <label className="text-[11px] font-medium uppercase tracking-wide text-neutral-500">
                      Segments (1â€“32)
                    </label>
                    <input
                      type="number"
                      min={1}
                      max={32}
                      inputMode="numeric"
                      value={settings.defaultConnections}
                      onChange={(e) =>
                        setSettings({ ...settings, defaultConnections: Number(e.target.value) })
                      }
                      className="mt-1.5 w-full rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-2.5 text-sm tabular-nums outline-none focus:border-emerald-500/60"
                    />
                  </div>
                </div>
              </SettingsCard>

              {/* Speed & Engine */}
              <SettingsCard
                icon="sliders"
                title="Speed & Engine"
                subtitle="Bandwidth limits, parallel chunks, and proxy"
              >
                <div>
                  <label className="text-[11px] font-medium uppercase tracking-wide text-neutral-500">
                    Global Speed Limit (Bytes/sec, 0 = unlimited)
                  </label>
                  <input
                    type="number"
                    min={0}
                    inputMode="numeric"
                    value={settings.globalSpeedLimitBps}
                    onChange={(e) =>
                      setSettings({ ...settings, globalSpeedLimitBps: Number(e.target.value) })
                    }
                    className="mt-1.5 w-full rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-2.5 text-sm tabular-nums outline-none focus:border-emerald-500/60"
                  />
                  <p className="mt-1 text-[11px] text-neutral-500 tabular-nums">
                    {Number(settings.globalSpeedLimitBps) > 0
                      ? `Cap: ${formatBytes(Number(settings.globalSpeedLimitBps))}/s`
                      : 'Unlimited â€” uses full available bandwidth'}
                  </p>
                </div>
                <div>
                  <div className="text-[11px] font-medium uppercase tracking-wide text-neutral-500">
                    Speed Preset (Parallel Chunks &amp; Segments)
                  </div>
                  <div className="mt-1.5 grid grid-cols-3 gap-2">
                    {(
                      [
                        ['turbo', 'Turbo', 24],
                        ['balanced', 'Balanced', 16],
                        ['saver', 'Saver', 4],
                      ] as const
                    ).map(([preset, label, conns]) => (
                      <button
                        key={preset}
                        type="button"
                        onClick={async () => {
                          const nextSettings: AppSettings = {
                            ...settings,
                            speedPreset: preset,
                            defaultConnections: conns,
                          };
                          setSettings(nextSettings);
                          try {
                            if (isTauri) await invoke('save_settings', { settings: nextSettings });
                            showToast(`Speed preset: ${label} (${conns} segments) â€” saved`);
                          } catch (e) {
                            setErrorMsg(String(e));
                            showToast('Could not save speed preset');
                          }
                        }}
                        className={`min-h-[40px] rounded-xl border px-3 py-2 text-xs font-medium transition-colors active:scale-95 ${
                          (settings.speedPreset ?? 'balanced') === preset
                            ? 'border-emerald-500 bg-emerald-500 text-white'
                            : 'border-[#1E292B] bg-[#0B0F10] text-neutral-300 hover:bg-[#1E292B]'
                        }`}
                      >
                        {label} ({conns})
                      </button>
                    ))}
                  </div>
                </div>
                <div>
                  <label className="text-[11px] font-medium uppercase tracking-wide text-neutral-500">
                    HTTP/SOCKS5 Proxy URL (optional)
                  </label>
                  <input
                    type="text"
                    value={settings.proxyUrl || ''}
                    onChange={(e) => setSettings({ ...settings, proxyUrl: e.target.value })}
                    placeholder="http://127.0.0.1:8080"
                    className="mt-1.5 w-full rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-2.5 text-sm outline-none placeholder:text-neutral-500 focus:border-emerald-500/60"
                  />
                </div>
              </SettingsCard>

              {/* Background & Notifications */}
              <SettingsCard
                icon="download"
                title="Background Engine &amp; Notifications"
                subtitle="Keep transfers alive when the app is in the background"
              >
                <ToggleRow
                  title="Background Downloads"
                  subtitle="Keep active downloads & torrents running when switching apps"
                  checked={settings.backgroundDownloadsEnabled ?? true}
                  onChange={(v) => setSettings({ ...settings, backgroundDownloadsEnabled: v })}
                />
                <ToggleRow
                  title="Live Progress Notification"
                  subtitle="Show ongoing progress & speed in the status bar while downloading"
                  checked={settings.liveProgressNotifications ?? true}
                  onChange={(v) => setSettings({ ...settings, liveProgressNotifications: v })}
                />
                <ToggleRow
                  title="Completion Notifications"
                  subtitle="Notify when a download or torrent finishes"
                  checked={settings.completionNotifications ?? true}
                  onChange={(v) => setSettings({ ...settings, completionNotifications: v })}
                />
                <ToggleRow
                  title="Wi-Fi Only Downloads"
                  subtitle="Pause/queue HTTP & media downloads on cellular data"
                  checked={settings.wifiOnly ?? false}
                  onChange={(v) => setSettings({ ...settings, wifiOnly: v })}
                />
              </SettingsCard>

              {/* Appearance */}
              <SettingsCard
                icon="sun"
                title="Appearance"
                subtitle="Theme for the app interface"
              >
                <div className="grid grid-cols-3 gap-2">
                  {(
                    [
                      ['system', 'System', 'auto'],
                      ['dark', 'Dark', 'moon'],
                      ['light', 'Light', 'sun'],
                    ] as const
                  ).map(([mode, label, icon]) => (
                    <button
                      key={mode}
                      type="button"
                      onClick={() => {
                        setThemeMode(mode);
                        showToast(`Theme: ${label}`);
                      }}
                      className={`flex min-h-[42px] items-center justify-center gap-1.5 rounded-xl border px-3 py-2 text-xs font-medium transition-colors active:scale-95 ${
                        themeMode === mode
                          ? 'border-emerald-500 bg-emerald-500 text-white'
                          : 'border-[#1E292B] bg-[#0B0F10] text-neutral-300 hover:bg-[#1E292B]'
                      }`}
                    >
                      <Icon name={icon} className="h-4 w-4" /> {label}
                    </button>
                  ))}
                </div>
              </SettingsCard>

              {/* Storage & Cache */}
              <SettingsCard
                icon="database"
                title="Storage &amp; Cache"
                subtitle="Inspect device space and remove temporary .part files"
                action={
                  <button
                    type="button"
                    onClick={async () => {
                      const ok = await refreshStorageStats();
                      if (ok) showToast('Storage stats refreshed');
                    }}
                    className="flex min-h-[34px] items-center gap-1.5 rounded-lg border border-[#1E292B] px-2.5 py-1.5 text-[11px] text-neutral-300 hover:bg-[#1E292B]"
                  >
                    <Icon name="refresh" className="h-3.5 w-3.5" /> Refresh
                  </button>
                }
              >
                {storageStats ? (
                  <div className="grid grid-cols-3 gap-2 text-[11px] tabular-nums">
                    <div className="rounded-xl border border-[#1E292B] bg-[#0B0F10]/60 p-2.5">
                      <div className="text-neutral-500">Device Free</div>
                      <div className="mt-0.5 font-semibold text-emerald-400">
                        {storageStats.totalBytes > 0
                          ? `${formatBytes(storageStats.freeBytes)} / ${formatBytes(storageStats.totalBytes)}`
                          : 'N/A'}
                      </div>
                    </div>
                    <div className="rounded-xl border border-[#1E292B] bg-[#0B0F10]/60 p-2.5">
                      <div className="text-neutral-500">ADM Folder</div>
                      <div className="mt-0.5 font-semibold text-neutral-200">
                        {formatBytes(storageStats.admBytes)}
                      </div>
                    </div>
                    <div className="rounded-xl border border-[#1E292B] bg-[#0B0F10]/60 p-2.5">
                      <div className="text-neutral-500">Temp .part</div>
                      <div className="mt-0.5 font-semibold text-amber-300">
                        {storageStats.tempFilesCount} ({formatBytes(storageStats.tempBytes)})
                      </div>
                    </div>
                  </div>
                ) : (
                  <div className="rounded-xl border border-dashed border-[#1E292B] px-3 py-3 text-[11px] text-neutral-500">
                    Tap Refresh to inspect ADM folder &amp; temp `.part` usage.
                  </div>
                )}
                <button
                  type="button"
                  onClick={handleCleanTempFiles}
                  className="flex min-h-[40px] items-center gap-1.5 rounded-xl border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-xs font-medium text-amber-300 hover:bg-amber-500/20 active:scale-95"
                >
                  <Icon name="trash" className="h-3.5 w-3.5" /> Clean temp / failed .part files
                </button>
              </SettingsCard>

              {/* Data Usage */}
              <SettingsCard
                icon="activity"
                title="Data Usage"
                subtitle="Wi-Fi vs Cellular transfer usage"
                action={
                  <div className="flex gap-1.5">
                    <button
                      type="button"
                      onClick={() => refreshDataUsage(true)}
                      className="flex min-h-[34px] items-center gap-1.5 rounded-lg border border-[#1E292B] px-2.5 py-1.5 text-[11px] text-neutral-300 hover:bg-[#1E292B]"
                    >
                      <Icon name="refresh" className="h-3.5 w-3.5" /> Refresh
                    </button>
                    <button
                      type="button"
                      onClick={handleResetDataUsage}
                      className="min-h-[34px] rounded-lg border border-rose-500/30 px-2.5 py-1.5 text-[11px] text-rose-300 hover:bg-rose-500/10"
                    >
                      Reset
                    </button>
                  </div>
                }
              >
                {dataUsage ? (
                  <div className="grid grid-cols-2 gap-2 text-[11px] tabular-nums">
                    <div className="rounded-xl border border-[#1E292B] bg-[#0B0F10]/60 p-2.5">
                      <div className="flex items-center gap-1.5 text-neutral-500">
                        <Icon name="wifi" className="h-3.5 w-3.5 text-emerald-400" /> Wi-Fi (Today / Month)
                      </div>
                      <div className="mt-1 font-semibold text-emerald-400">
                        {formatBytes(dataUsage.wifiBytesToday)} / {formatBytes(dataUsage.wifiBytesMonth)}
                      </div>
                    </div>
                    <div className="rounded-xl border border-[#1E292B] bg-[#0B0F10]/60 p-2.5">
                      <div className="flex items-center gap-1.5 text-neutral-500">
                        <Icon name="activity" className="h-3.5 w-3.5 text-amber-400" /> Cellular (Today / Month)
                      </div>
                      <div className="mt-1 font-semibold text-amber-300">
                        {formatBytes(dataUsage.cellularBytesToday)} / {formatBytes(dataUsage.cellularBytesMonth)}
                      </div>
                    </div>
                  </div>
                ) : (
                  <div className="rounded-xl border border-dashed border-[#1E292B] px-3 py-3 text-[11px] text-neutral-500">
                    Tap Refresh to view Wi-Fi vs Cellular usage.
                  </div>
                )}
              </SettingsCard>

              {/* Device Transfer (Phone <-> PC) */}
              <SettingsCard
                icon="route"
                title="Device Transfer"
                subtitle="Send files to your PC or receive transfers on this device over the same Wi-Fi"
                action={
                  <button
                    type="button"
                    role="switch"
                    aria-checked={!!handoffStatus?.enabled}
                    onClick={async () => {
                      if (!isTauri) {
                        showToast('Device transfer requires the desktop or Android app');
                        return;
                      }
                      const next = !(handoffStatus?.enabled ?? false);
                      try {
                        const res = await invoke<typeof handoffStatus>('set_handoff_enabled', { enabled: next });
                        setHandoffStatus(res);
                        if (next) {
                          const port = res?.port || 47832;
                          try {
                            await fetch(`http://127.0.0.1:${port}/adm/ping`, {
                              method: 'OPTIONS',
                            }).catch(() => {});
                          } catch {
                            // ignore
                          }
                        }
                        showToast(next ? 'Receive enabled' : 'Receive turned off');
                      } catch (err) {
                        setErrorMsg(String(err));
                        showToast('Could not update receiver');
                      }
                    }}
                    className="flex min-h-[38px] items-center gap-2 rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-1.5 text-xs font-semibold text-neutral-200 active:scale-95"
                  >
                    <span>Receive {handoffStatus?.enabled ? 'ON' : 'OFF'}</span>
                    <span
                      className={`relative inline-flex h-5 w-9 shrink-0 items-center rounded-full transition-colors ${
                        handoffStatus?.enabled ? 'bg-emerald-500' : 'bg-neutral-700'
                      }`}
                    >
                      <span
                        className={`inline-block h-4 w-4 rounded-full bg-white shadow transition-transform ${
                          handoffStatus?.enabled ? 'translate-x-[18px]' : 'translate-x-0.5'
                        }`}
                      />
                    </span>
                  </button>
                }
              >
                {handoffStatus?.enabled && (
                  <div className="space-y-2">
                    <div className="flex items-center justify-between gap-2 rounded-xl border border-emerald-500/25 bg-[#0B0F10]/60 p-3">
                      <div className="min-w-0 space-y-1">
                        <div className="text-[10px] font-semibold uppercase tracking-wide text-neutral-500">
                          LAN IP &amp; Pairing Code
                        </div>
                        <div className="break-all font-mono text-xs text-emerald-300 tabular-nums">
                          {(handoffStatus.localIps && handoffStatus.localIps[0]) || '0.0.0.0'}:{handoffStatus.port}
                        </div>
                        <div className="break-all font-mono text-[11px] text-neutral-200">{handoffStatus.token}</div>
                        <div className="text-[10px] text-neutral-500">
                          This device: {handoffStatus.deviceName || (isAndroid ? 'Android Device' : 'ADM Device')}
                        </div>
                      </div>
                      <button
                        type="button"
                        onClick={async () => {
                          const ip = (handoffStatus.localIps && handoffStatus.localIps[0]) || '0.0.0.0';
                          const ok = await copyToClipboard(`${ip}:${handoffStatus.port}\n${handoffStatus.token}`);
                          showToast(ok ? 'IP and pairing code copied' : 'Could not copy');
                        }}
                        className="flex min-h-[36px] shrink-0 items-center gap-1 rounded-lg border border-[#1E292B] bg-[#12181A] px-3 py-1.5 text-[11px] font-medium text-neutral-200 hover:bg-[#1E292B] active:scale-95"
                      >
                        <Icon name="copy" className="h-3.5 w-3.5" /> Copy
                      </button>
                    </div>
                  </div>
                )}

                {/* Dedicated receive folder (separate from download destination) */}
                <div className="rounded-xl border border-[#1E292B] bg-[#0B0F10]/60 p-3">
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0 space-y-1">
                      <div className="text-[10px] font-semibold uppercase tracking-wide text-neutral-500">
                        Transfer Destination
                      </div>
                      <div className="break-all text-[11px] text-neutral-200">
                        {transferDestination || 'No folder chosen yet'}
                      </div>
                      <div className="text-[10px] text-neutral-500">
                        Incoming files are saved here. Kept separate from your download folder.
                      </div>
                    </div>
                    <button
                      type="button"
                      onClick={() => void handlePickTransferDestination()}
                      className="flex min-h-[36px] shrink-0 items-center gap-1 rounded-lg border border-[#1E292B] bg-[#12181A] px-3 py-1.5 text-[11px] font-medium text-neutral-200 hover:bg-[#1E292B] active:scale-95"
                    >
                      <Icon name="folder" className="h-3.5 w-3.5" /> {transferDestination ? 'Change' : 'Choose Folder'}
                    </button>
                  </div>
                </div>

                <div className="space-y-2">
                  <div className="flex items-center justify-between gap-2">
                    <div className="text-[11px] font-medium uppercase tracking-wide text-neutral-500">
                      Send to paired device
                    </div>
                    {(() => {
                      const host = pcTargetHost.trim();
                      const token = pcTargetToken.trim();
                      const reachable = !!(transferPing && transferPing.online && transferPing.authorized);
                      let dotCls = 'bg-neutral-600';
                      let label = 'Not paired';
                      let textCls = 'text-neutral-500';
                      if (host && token) {
                        if (reachable) {
                          dotCls = 'bg-emerald-500';
                          textCls = 'text-emerald-300';
                          label = `Online â€¢ ${transferPing?.deviceName || pcTargetName.trim() || host}`;
                        } else if (transferPingBusy && !transferPing) {
                          dotCls = 'bg-amber-400';
                          textCls = 'text-amber-300';
                          label = 'Checkingâ€¦';
                        } else if (transferPing?.online && !transferPing.authorized) {
                          dotCls = 'bg-amber-400';
                          textCls = 'text-amber-300';
                          label = 'Reachable â€” pairing code mismatch';
                        } else {
                          dotCls = 'bg-rose-500';
                          textCls = 'text-rose-300';
                          label = 'Offline / unreachable';
                        }
                      }
                      return (
                        <div className={`flex min-w-0 items-center gap-1.5 text-[11px] font-medium ${textCls}`}>
                          <span className={`inline-block h-2 w-2 shrink-0 rounded-full ${dotCls} ${transferPingBusy ? 'animate-pulse' : ''}`} />
                          <span className="truncate">{label}</span>
                        </div>
                      );
                    })()}
                  </div>
                  <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
                    <input
                      type="text"
                      value={pcTargetName}
                      onChange={(e) => {
                        setPcTargetName(e.target.value);
                        try {
                          localStorage.setItem('adm_pc_handoff_name', e.target.value);
                        } catch {
                          // ignore storage errors
                        }
                      }}
                      placeholder="Device name"
                      className="min-w-0 rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-2.5 text-xs outline-none placeholder:text-neutral-500 focus:border-emerald-500/60"
                    />
                    <input
                      type="text"
                      value={pcTargetHost}
                      onChange={(e) => {
                        setPcTargetHost(e.target.value);
                        try {
                          localStorage.setItem('adm_pc_handoff_target', e.target.value);
                        } catch {
                          // ignore storage errors
                        }
                      }}
                      placeholder="IP (e.g. 192.168.1.20)"
                      className="min-w-0 rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-2.5 text-xs outline-none placeholder:text-neutral-500 focus:border-emerald-500/60"
                    />
                    <input
                      type="text"
                      value={pcTargetToken}
                      onChange={(e) => {
                        setPcTargetToken(e.target.value);
                        try {
                          localStorage.setItem('adm_pc_handoff_token', e.target.value);
                        } catch {
                          // ignore storage errors
                        }
                      }}
                      placeholder="Pairing code"
                      className="min-w-0 rounded-xl border border-[#1E292B] bg-[#0B0F10] px-3 py-2.5 text-xs outline-none placeholder:text-neutral-500 focus:border-emerald-500/60"
                    />
                  </div>
                  <div className="grid grid-cols-2 gap-2">
                    <button
                      type="button"
                      disabled={sendingLocalFiles || transferPicking}
                      onClick={() => void handlePickTransferFiles()}
                      className="flex min-h-[40px] items-center justify-center gap-1.5 rounded-xl border border-sky-500/30 bg-sky-500/10 px-3 py-2 text-xs font-semibold text-sky-300 hover:bg-sky-500/20 disabled:opacity-50 active:scale-95"
                    >
                      <Icon name="file" className="h-3.5 w-3.5" /> {transferPicking ? 'Choosingâ€¦' : 'Choose Files'}
                    </button>
                    <button
                      type="button"
                      disabled={sendingLocalFiles || transferPicking}
                      onClick={() => void handlePickTransferFolder()}
                      className="flex min-h-[40px] items-center justify-center gap-1.5 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-xs font-semibold text-emerald-300 hover:bg-emerald-500/20 disabled:opacity-50 active:scale-95"
                    >
                      <Icon name="folder" className="h-3.5 w-3.5" /> Choose Folder
                    </button>
                  </div>
                  <input
                    ref={sendFileInputRef}
                    type="file"
                    multiple
                    className="hidden"
                    onChange={(e) => {
                      const picked = e.target.files;
                      handleWebFilesPicked(picked, false);
                      e.target.value = '';
                    }}
                  />
                  <input
                    ref={sendFolderInputRef}
                    type="file"
                    multiple
                    className="hidden"
                    {...({ webkitdirectory: 'true', directory: 'true' } as Record<string, string>)}
                    onChange={(e) => {
                      const picked = e.target.files;
                      handleWebFilesPicked(picked, true);
                      e.target.value = '';
                    }}
                  />

                  {/* Pre-send preview: exact payload before anything is sent */}
                  {sendPreview && (
                    <div className="space-y-2 rounded-xl border border-sky-500/25 bg-[#0B0F10]/70 p-3">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="rounded-full border border-sky-500/40 bg-sky-500/15 px-2 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-sky-300">
                          {transferModeLabel(
                            sendPreview.mode,
                            sendPreview.files.length,
                            computeFoldersFromOffer(sendPreview.files, sendPreview.emptyDirs)
                          )}
                        </span>
                        <span className="text-[11px] text-neutral-300">
                          {sendPreview.files.length} item{sendPreview.files.length === 1 ? '' : 's'}
                        </span>
                        <span className="text-[11px] text-neutral-300">â€¢ {formatBytes(sendPreview.totalBytes)}</span>
                        {sendPreview.rootName && (
                          <span className="truncate text-[11px] text-neutral-500">â€¢ {sendPreview.rootName}</span>
                        )}
                      </div>
                      <details className="group rounded-lg border border-[#1E292B] bg-[#0B0F10] px-2.5 py-2">
                        <summary className="cursor-pointer select-none text-[11px] font-medium text-neutral-300">
                          Preview files ({sendPreview.files.length + sendPreview.emptyDirs.length})
                        </summary>
                        <div className="mt-2 max-h-40 space-y-1 overflow-y-auto pr-1">
                          {sendPreview.emptyDirs.map((d) => (
                            <div key={`dir:${d}`} className="flex items-center justify-between gap-2 text-[11px] text-neutral-500">
                              <span className="min-w-0 truncate font-mono">{d}/</span>
                              <span className="shrink-0 text-[10px] uppercase">empty folder</span>
                            </div>
                          ))}
                          {sendPreview.files.map((f, idx) => (
                            <div key={`${f.relativePath}:${idx}`} className="flex items-center justify-between gap-2 text-[11px] text-neutral-200">
                              <span className="min-w-0 truncate font-mono">{f.relativePath}</span>
                              <span className="shrink-0 text-neutral-500 tabular-nums">{formatBytes(f.sizeBytes)}</span>
                            </div>
                          ))}
                        </div>
                      </details>
                      <div className="flex items-center gap-2">
                        <button
                          type="button"
                          disabled={sendingLocalFiles || !(transferPing && transferPing.online && transferPing.authorized)}
                          onClick={() => void handleConfirmSend()}
                          className="flex min-h-[38px] flex-1 items-center justify-center gap-1.5 rounded-xl bg-emerald-600 px-3 py-2 text-xs font-semibold text-white hover:bg-emerald-500 disabled:cursor-not-allowed disabled:opacity-40 active:scale-95"
                        >
                          <Icon name="send" className="h-3.5 w-3.5" /> {sendingLocalFiles ? 'Sendingâ€¦' : 'Send'}
                        </button>
                        <button
                          type="button"
                          disabled={sendingLocalFiles}
                          onClick={() => setSendPreview(null)}
                          className="min-h-[38px] rounded-xl border border-[#1E292B] bg-[#12181A] px-3 py-2 text-xs font-semibold text-neutral-300 hover:bg-[#1E292B] disabled:opacity-40"
                        >
                          Clear
                        </button>
                      </div>
                      {!(transferPing && transferPing.online && transferPing.authorized) && (
                        <div className="text-[11px] text-amber-300">
                          Target device must be online with a matching pairing code before sending.
                        </div>
                      )}
                    </div>
                  )}

                  {/* Sender live progress */}
                  {sendProgress && (
                    <div className="space-y-2 rounded-xl border border-[#1E292B] bg-[#0B0F10]/70 p-3">
                      <div className="flex items-center justify-between gap-2">
                        <div className="min-w-0">
                          <div className="truncate text-xs font-semibold text-neutral-100">
                            Sending to {sendProgress.peerName || pcTargetName.trim() || pcTargetHost.trim()}
                          </div>
                          <div className="text-[10px] uppercase tracking-wide text-neutral-500">
                            {transferModeLabel(sendProgress.mode, sendProgress.filesTotal, sendProgress.foldersTotal)}
                          </div>
                        </div>
                        <span
                          className={`shrink-0 rounded-full px-2 py-0.5 text-[10px] font-semibold ${
                            sendProgress.status === 'completed'
                              ? 'bg-emerald-500/15 text-emerald-300'
                              : sendProgress.status === 'failed' || sendProgress.status === 'declined'
                                ? 'bg-rose-500/15 text-rose-300'
                                : 'bg-sky-500/15 text-sky-300'
                          }`}
                        >
                          {transferStatusLabel(sendProgress.status)}
                        </span>
                      </div>
                      {sendProgress.status === 'waiting' && (
                        <div className="text-[11px] text-neutral-400">
                          Waiting for {sendProgress.peerName || 'the other device'} to acceptâ€¦
                        </div>
                      )}
                      {(sendProgress.status === 'transferring' || sendProgress.status === 'completed') && (
                        <>
                          {sendProgress.fileName && (
                            <div className="flex items-center justify-between gap-2 text-[11px] text-neutral-300">
                              <span className="min-w-0 truncate font-mono">
                                {sendProgress.fileIndex}/{sendProgress.fileCount} {sendProgress.fileName}
                              </span>
                              {sendProgress.fileSize > 0 && (
                                <span className="shrink-0 text-neutral-500 tabular-nums">
                                  {Math.min(100, Math.round((sendProgress.fileBytesDone / sendProgress.fileSize) * 100))}%
                                </span>
                              )}
                            </div>
                          )}
                          <div className="h-1.5 w-full overflow-hidden rounded-full bg-neutral-800">
                            <div
                              className="h-full rounded-full bg-emerald-500 transition-all"
                              style={{
                                width: `${sendProgress.totalBytes > 0 ? Math.min(100, (sendProgress.bytesDone / sendProgress.totalBytes) * 100) : sendProgress.status === 'completed' ? 100 : 0}%`,
                              }}
                            />
                          </div>
                          <div className="flex items-center justify-between gap-2 text-[10px] text-neutral-400 tabular-nums">
                            <span>
                              {sendProgress.totalBytes > 0
                                ? Math.round((sendProgress.bytesDone / sendProgress.totalBytes) * 100)
                                : 0}
                              % â€¢ {formatBytes(sendProgress.bytesDone)} / {formatBytes(sendProgress.totalBytes)}
                            </span>
                            <span>{formatSpeedBps(sendProgress.speedBps)}</span>
                          </div>
                        </>
                      )}
                      {sendProgress.status === 'completed' && sendProgress.destination && (
                        <div className="break-all text-[11px] text-neutral-400">
                          Saved to {sendProgress.destination}
                        </div>
                      )}
                      {(sendProgress.status === 'failed' || sendProgress.status === 'declined') && (
                        <div className="break-words text-[11px] text-rose-300">
                          {sendProgress.error || (sendProgress.status === 'declined' ? 'Declined by the other device' : 'Transfer failed')}
                        </div>
                      )}
                      <div className="flex gap-2">
                        {(sendProgress.status === 'waiting' || sendProgress.status === 'transferring') && (
                          <button
                            type="button"
                            onClick={() => void handleCancelSend()}
                            className="min-h-[34px] flex-1 rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-1.5 text-[11px] font-semibold text-rose-300 hover:bg-rose-500/20 active:scale-95"
                          >
                            Cancel
                          </button>
                        )}
                        {(sendProgress.status === 'completed' || sendProgress.status === 'failed' || sendProgress.status === 'declined') && (
                          <button
                            type="button"
                            onClick={() => setSendProgress(null)}
                            className="min-h-[34px] flex-1 rounded-lg border border-[#1E292B] bg-[#12181A] px-3 py-1.5 text-[11px] font-semibold text-neutral-300 hover:bg-[#1E292B] active:scale-95"
                          >
                            Dismiss
                          </button>
                        )}
                      </div>
                    </div>
                  )}

                  {/* Receiver live progress */}
                  {receiveProgress && (
                    <div className="space-y-2 rounded-xl border border-[#1E292B] bg-[#0B0F10]/70 p-3">
                      <div className="flex items-center justify-between gap-2">
                        <div className="min-w-0">
                          <div className="truncate text-xs font-semibold text-neutral-100">
                            Receiving from {receiveProgress.peerName || 'paired device'}
                          </div>
                          <div className="text-[10px] uppercase tracking-wide text-neutral-500">
                            {transferModeLabel(receiveProgress.mode, receiveProgress.filesTotal, receiveProgress.foldersTotal)}
                          </div>
                        </div>
                        <span
                          className={`shrink-0 rounded-full px-2 py-0.5 text-[10px] font-semibold ${
                            receiveProgress.status === 'completed'
                              ? 'bg-emerald-500/15 text-emerald-300'
                              : receiveProgress.status === 'failed' || receiveProgress.status === 'declined'
                                ? 'bg-rose-500/15 text-rose-300'
                                : 'bg-sky-500/15 text-sky-300'
                          }`}
                        >
                          {transferStatusLabel(receiveProgress.status)}
                        </span>
                      </div>
                      {receiveProgress.status === 'importing' && (
                        <div className="text-[11px] text-neutral-400">Saving files to the selected folderâ€¦</div>
                      )}
                      {(receiveProgress.status === 'transferring' || receiveProgress.status === 'importing' || receiveProgress.status === 'completed') && (
                        <>
                          {receiveProgress.fileName && (
                            <div className="flex items-center justify-between gap-2 text-[11px] text-neutral-300">
                              <span className="min-w-0 truncate font-mono">
                                {receiveProgress.fileIndex}/{receiveProgress.fileCount} {receiveProgress.fileName}
                              </span>
                              {receiveProgress.fileSize > 0 && (
                                <span className="shrink-0 text-neutral-500 tabular-nums">
                                  {Math.min(100, Math.round((receiveProgress.fileBytesDone / receiveProgress.fileSize) * 100))}%
                                </span>
                              )}
                            </div>
                          )}
                          <div className="h-1.5 w-full overflow-hidden rounded-full bg-neutral-800">
                            <div
                              className="h-full rounded-full bg-sky-500 transition-all"
                              style={{
                                width: `${receiveProgress.totalBytes > 0 ? Math.min(100, (receiveProgress.bytesDone / receiveProgress.totalBytes) * 100) : receiveProgress.status === 'completed' ? 100 : 0}%`,
                              }}
                            />
                          </div>
                          <div className="flex items-center justify-between gap-2 text-[10px] text-neutral-400 tabular-nums">
                            <span>
                              {receiveProgress.totalBytes > 0
                                ? Math.round((receiveProgress.bytesDone / receiveProgress.totalBytes) * 100)
                                : 0}
                              % â€¢ {formatBytes(receiveProgress.bytesDone)} / {formatBytes(receiveProgress.totalBytes)}
                            </span>
                            <span>{formatSpeedBps(receiveProgress.speedBps)}</span>
                          </div>
                        </>
                      )}
                      {receiveProgress.status === 'completed' && receiveProgress.destination && (
                        <div className="break-all text-[11px] text-neutral-400">
                          Saved to {receiveProgress.destination}
                        </div>
                      )}
                      {(receiveProgress.status === 'failed' || receiveProgress.status === 'declined') && (
                        <div className="break-words text-[11px] text-rose-300">
                          {receiveProgress.error || (receiveProgress.status === 'declined' ? 'Declined' : 'Transfer failed')}
                        </div>
                      )}
                      {(receiveProgress.status === 'completed' || receiveProgress.status === 'failed' || receiveProgress.status === 'declined') && (
                        <button
                          type="button"
                          onClick={() => setReceiveProgress(null)}
                          className="min-h-[34px] w-full rounded-lg border border-[#1E292B] bg-[#12181A] px-3 py-1.5 text-[11px] font-semibold text-neutral-300 hover:bg-[#1E292B] active:scale-95"
                        >
                          Dismiss
                        </button>
                      )}
                    </div>
                  )}

                  <p className="text-[11px] text-neutral-500">
                    {pcTargetHost.trim() && pcTargetToken.trim()
                      ? transferPing && transferPing.online && transferPing.authorized
                        ? `Ready to send to ${transferPing.deviceName || pcTargetName.trim() || pcTargetHost.trim()}`
                        : transferPing && transferPing.online
                          ? 'Device reachable but the pairing code does not match.'
                          : 'Target unreachable. Check that Receive is ON on the other device and both are on the same Wi-Fi.'
                      : 'Enter the LAN IP and pairing code shown on the receiving device.'}
                  </p>
                </div>
              </SettingsCard>

              {/* About */}
              <SettingsCard icon="info" title="About Advanced DM" subtitle="Version, engine, and diagnostics">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="text-[11px] text-neutral-400">
                    v0.1.0 â€¢ {isAndroid ? 'Android' : 'Desktop'} â€¢ HTTP Range + HLS/DASH + librqbit 9.1.0
                  </div>
                  <button
                    type="button"
                    onClick={async () => {
                      const diag = [
                        `App: Advanced DM v0.1.0 (${isAndroid ? 'Android' : 'Desktop'})`,
                        `Destination: ${friendlyDestination(settings.defaultDestination)}`,
                        `Speed Preset: ${settings.speedPreset ?? 'balanced'} (${settings.defaultConnections} conns)`,
                        `Wi-Fi Only: ${settings.wifiOnly ? 'true' : 'false'}`,
                        `Shields: ${shieldsEnabled ? 'ON' : 'OFF'} (blocked=${shieldsBlocked})`,
                        `Storage Free: ${storageStats ? formatBytes(storageStats.freeBytes) : 'unknown'}`,
                      ].join('\n');
                      const ok = await copyToClipboard(diag);
                      showToast(ok ? 'Diagnostics copied' : 'Could not copy diagnostics');
                    }}
                    className="flex min-h-[34px] items-center gap-1.5 rounded-lg border border-[#1E292B] bg-[#0B0F10] px-2.5 py-1.5 text-[11px] font-medium text-neutral-300 hover:bg-[#1E292B]"
                  >
                    <Icon name="copy" className="h-3.5 w-3.5" /> Copy diagnostics
                  </button>
                </div>
                <div className="break-all rounded-xl border border-[#1E292B] bg-[#0B0F10]/60 px-3 py-2 text-[11px] text-neutral-500">
                  Storage: {friendlyDestination(settings.defaultDestination)}
                </div>
              </SettingsCard>

              {/* Sticky-style save bar */}
              <div className="flex flex-wrap items-center gap-3 rounded-2xl border border-[#1E292B] bg-[#12181A] px-4 py-3">
                <button
                  type="button"
                  onClick={handleSaveSettings}
                  className="flex min-h-[42px] items-center gap-1.5 rounded-xl bg-emerald-500 px-4 py-2 text-sm font-semibold text-white hover:bg-emerald-400 active:scale-[0.98]"
                >
                  <Icon name="check" className="h-4 w-4" /> Save Settings
                </button>
                <button
                  type="button"
                  disabled={resettingSettings}
                  onClick={handleResetDefaults}
                  className="flex min-h-[42px] items-center gap-1.5 rounded-xl border border-[#1E292B] bg-[#0B0F10] px-4 py-2 text-sm text-neutral-300 hover:bg-[#1E292B] disabled:opacity-50"
                >
                  <Icon name="retry" className="h-4 w-4" /> {resettingSettings ? 'Resettingâ€¦' : 'Reset Defaults'}
                </button>
                {savedNotice && (
                  <span className="flex items-center gap-1 text-sm font-medium text-emerald-400">
                    <Icon name="check" className="h-4 w-4" /> Saved!
                  </span>
                )}
              </div>
            </div>
          )}
        </div>
      )}

      {/* Mobile Bottom Navigation Bar */}
      <nav className="flex shrink-0 items-stretch justify-around border-t border-[#1E292B] bg-[#12181A] px-1 pb-[max(env(safe-area-inset-bottom),0.35rem)] pt-1 md:hidden">
        {([
          ['transfers', 'Transfers', 'transfers'],
          ['media', 'Media', 'media'],
          ['browser', 'Browser', 'browser'],
          ['settings', 'Settings', 'settings'],
        ] as [WorkspaceView, string, IconName][]).map(([key, label, icon]) => {
          const active = view === key;
          const badge = key === 'transfers' && counts.downloading > 0 ? counts.downloading : 0;
          return (
            <button
              key={key}
              type="button"
              onClick={() => setView(key)}
              aria-current={active ? 'page' : undefined}
              className={`flex min-h-[52px] flex-1 flex-col items-center justify-center gap-0.5 rounded-xl px-1 py-1 transition-colors active:scale-95 ${
                active ? 'text-emerald-300' : 'text-neutral-400'
              }`}
            >
              <span
                className={`relative flex h-7 w-12 items-center justify-center rounded-full transition-colors ${
                  active ? 'bg-emerald-500/15 text-emerald-300' : 'text-neutral-400'
                }`}
              >
                <Icon name={icon} className="h-[18px] w-[18px]" />
                {badge > 0 && (
                  <span className="absolute -right-0.5 -top-0.5 flex h-4 min-w-4 items-center justify-center rounded-full bg-emerald-500 px-1 text-[9px] font-bold text-white tabular-nums">
                    {badge > 99 ? '99+' : badge}
                  </span>
                )}
              </span>
              <span className={`text-[10px] leading-none ${active ? 'font-semibold' : 'font-medium'}`}>
                {label}
              </span>
            </button>
          );
        })}
      </nav>

      {/* Bottom Status Bar (Desktop) */}
      <footer className="hidden shrink-0 items-center justify-between border-t border-[#1E292B] bg-[#12181A] px-4 py-1.5 text-[11px] text-neutral-400 md:flex">
        <div className="flex items-center gap-4 tabular-nums">
          <span>Transfers: {counts.all}</span>
          <span>Active: {counts.downloading}</span>
          <span>Torrents: {counts.torrent}</span>
          <span>Shields Blocked: {shieldsBlocked.toLocaleString()}</span>
        </div>
        <div className="flex items-center gap-1.5 font-semibold text-emerald-400 tabular-nums">
          <Icon name="download" className="h-3 w-3" /> {formatBytes(totalSpeed)}/s
        </div>
      </footer>

      {(torrentDetails || torrentDetailsLoading) && (
        <TorrentDetailsModal
          details={torrentDetails}
          loading={torrentDetailsLoading}
          onClose={() => {
            setTorrentDetailsId(null);
            setTorrentDetails(null);
          }}
          onRefresh={() =>
            torrentDetailsId !== null
              ? fetchTorrentDetails(torrentDetailsId)
              : Promise.resolve()
          }
          onError={(msg) => setErrorMsg(msg)}
          formatBytes={formatBytes}
          formatEta={formatEta}
          statusBadgeClass={statusBadgeClass}
          isLight={resolvedTheme === 'light'}
        />
      )}

      {torrentFilesModal && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4">
          <div className="flex max-h-[85vh] w-full max-w-lg flex-col rounded-xl border border-neutral-800 bg-neutral-900 p-4 shadow-2xl">
            <div className="mb-2 flex items-center justify-between gap-2">
              <div className="min-w-0">
                <div className="truncate text-sm font-semibold text-neutral-100">
                  Torrent Files
                </div>
                <div className="truncate text-[11px] text-neutral-400">
                  {torrentFilesModal.name}
                </div>
              </div>
              <button
                onClick={() => setTorrentFilesModal(null)}
                className="rounded border border-neutral-700 px-2 py-1 text-xs text-neutral-300 hover:bg-neutral-800"
              >
                Close
              </button>
            </div>
            <div className="mb-2 flex gap-2 text-[11px]">
              <button
                onClick={() =>
                  setTorrentFilesModal((prev) =>
                    prev
                      ? { ...prev, files: prev.files.map((f) => ({ ...f, included: true })) }
                      : null,
                  )
                }
                className="rounded border border-neutral-700 px-2 py-1 text-neutral-200 hover:bg-neutral-800"
              >
                Select All
              </button>
              <button
                onClick={() =>
                  setTorrentFilesModal((prev) =>
                    prev
                      ? { ...prev, files: prev.files.map((f) => ({ ...f, included: false })) }
                      : null,
                  )
                }
                className="rounded border border-neutral-700 px-2 py-1 text-neutral-200 hover:bg-neutral-800"
              >
                Deselect All
              </button>
            </div>
            <div className="min-h-0 flex-1 space-y-1.5 overflow-y-auto pr-1">
              {torrentFilesModal.files.map((f) => (
                <label
                  key={f.index}
                  className="flex cursor-pointer items-center justify-between gap-2 rounded-lg border border-neutral-800 bg-neutral-950/60 px-2.5 py-2 text-xs hover:border-neutral-700"
                >
                  <div className="flex min-w-0 items-center gap-2">
                    <input
                      type="checkbox"
                      checked={f.included}
                      onChange={(e) => {
                        const checked = e.target.checked;
                        setTorrentFilesModal((prev) =>
                          prev
                            ? {
                                ...prev,
                                files: prev.files.map((item) =>
                                  item.index === f.index
                                    ? { ...item, included: checked }
                                    : item,
                                ),
                              }
                            : null,
                        );
                      }}
                      className="h-4 w-4 accent-emerald-500"
                    />
                    <span className="truncate text-neutral-200">{f.name}</span>
                  </div>
                  <span className="shrink-0 text-[11px] text-neutral-400">
                    {formatBytes(f.length)}
                  </span>
                </label>
              ))}
            </div>
            <div className="mt-3 flex justify-end gap-2">
              <button
                onClick={() => setTorrentFilesModal(null)}
                className="rounded-lg border border-neutral-700 px-3 py-1.5 text-xs text-neutral-300 hover:bg-neutral-800"
              >
                Cancel
              </button>
              <button
                onClick={async () => {
                  try {
                    const indices = torrentFilesModal.files
                      .filter((f) => f.included)
                      .map((f) => f.index);
                    await invoke('set_torrent_selected_files', {
                      id: torrentFilesModal.id,
                      indices,
                    });
                    setTorrentFilesModal(null);
                  } catch (e) {
                    setErrorMsg(String(e));
                  }
                }}
                className="rounded-lg bg-emerald-600 px-4 py-1.5 text-xs font-semibold text-white hover:bg-emerald-500"
              >
                Apply Selection
              </button>
            </div>
          </div>
        </div>
      )}
      {/* 1DM-style Slide-out Categories & Quick Sliders Drawer */}
      {showCategoryDrawer && (
        <div
          className="fixed inset-0 z-50 flex bg-black/70"
          onClick={() => setShowCategoryDrawer(false)}
        >
          <div
            className="flex h-full w-72 max-w-[85vw] flex-col overflow-y-auto border-r border-neutral-800 bg-neutral-950 p-4 shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="mb-3 flex items-center justify-between border-b border-neutral-800 pb-2.5">
              <span className="text-sm font-bold text-neutral-100">Categories &amp; Limits</span>
              <button
                type="button"
                onClick={() => setShowCategoryDrawer(false)}
                className="rounded px-2 py-0.5 text-sm text-neutral-400 hover:bg-neutral-800"
              >
                Ã—
              </button>
            </div>
            <div className="mb-1.5 text-[10px] font-bold tracking-wider text-neutral-500 uppercase">
              Types
            </div>
            <div className="flex flex-col gap-1">
              {(
                [
                  ['Everything', 'all', 'all', 'â–¦'],
                  ['Torrents', 'all', 'torrent', 'ðŸ§²'],
                  ['Videos', 'video', 'all', 'ðŸŽ¬'],
                  ['Music / Audio', 'audio', 'all', 'ðŸŽµ'],
                  ['Compressed', 'archives', 'all', 'ðŸ“¦'],
                  ['Documents', 'documents', 'all', 'ðŸ“„'],
                  ['Others', 'other', 'all', 'ðŸ“'],
                ] as const
              ).map(([label, cat, eng, icon]) => {
                const active = categoryFilter === cat && engineFilter === eng;
                return (
                  <button
                    key={label}
                    type="button"
                    onClick={() => {
                      setCategoryFilter(cat);
                      setEngineFilter(eng);
                      setShowCategoryDrawer(false);
                    }}
                    className={`flex items-center gap-3 rounded-lg px-3 py-2 text-left text-xs font-medium transition-colors ${
                      active
                        ? 'bg-emerald-600/20 text-emerald-400'
                        : 'text-neutral-300 hover:bg-neutral-900'
                    }`}
                  >
                    <span className="text-sm">{icon}</span>
                    <span>{label}</span>
                  </button>
                );
              })}
            </div>

            <div className="mt-5 border-t border-neutral-800 pt-4">
              <div className="mb-2 text-[10px] font-bold tracking-wider text-neutral-500 uppercase">
                Download Location
              </div>
              <div className="truncate rounded-lg border border-neutral-800 bg-neutral-900 px-2.5 py-1.5 text-[11px] text-neutral-300">
                {friendlyDestination(customDest.trim() || settings.defaultDestination)}
              </div>
              <button
                type="button"
                onClick={() => {
                  setCustomDest('');
                  void handlePickFolder();
                }}
                className="mt-2 flex min-h-[36px] w-full items-center justify-center gap-1.5 rounded-lg border border-neutral-800 bg-neutral-900 px-2.5 py-1.5 text-[11px] font-medium text-neutral-200 hover:bg-neutral-800 active:scale-95"
              >
                <Icon name="folder" className="h-3.5 w-3.5" /> Select Location
              </button>

              <div className="mt-4">
                <div className="flex justify-between text-xs text-neutral-300">
                  <span>Concurrent downloads</span>
                  <span className="font-semibold text-emerald-400">
                    {settings.maxConcurrentDownloads}
                  </span>
                </div>
                <input
                  type="range"
                  min={1}
                  max={10}
                  value={settings.maxConcurrentDownloads}
                  onChange={(e) => {
                    const updated = { ...settings, maxConcurrentDownloads: Number(e.target.value) };
                    setSettings(updated);
                    if (isTauri) {
                      if (sliderSaveTimerRef.current) window.clearTimeout(sliderSaveTimerRef.current);
                      sliderSaveTimerRef.current = window.setTimeout(() => {
                        invoke('save_settings', { settings: updated }).catch((err) => setErrorMsg(String(err)));
                      }, 300);
                    }
                  }}
                  className="mt-1 w-full accent-emerald-500"
                />
              </div>

              <div className="mt-3">
                <div className="flex justify-between text-xs text-neutral-300">
                  <span>Number of parts (segments)</span>
                  <span className="font-semibold text-cyan-400">
                    {settings.defaultConnections}
                  </span>
                </div>
                <input
                  type="range"
                  min={1}
                  max={32}
                  value={settings.defaultConnections}
                  onChange={(e) => {
                    const updated = { ...settings, defaultConnections: Number(e.target.value) };
                    setSettings(updated);
                    if (isTauri) {
                      if (sliderSaveTimerRef.current) window.clearTimeout(sliderSaveTimerRef.current);
                      sliderSaveTimerRef.current = window.setTimeout(() => {
                        invoke('save_settings', { settings: updated }).catch((err) => setErrorMsg(String(err)));
                      }, 300);
                    }
                  }}
                  className="mt-1 w-full accent-cyan-500"
                />
              </div>
            </div>
          </div>
        </div>
      )}

              {/* Quality Picker Modal for HLS/DASH streams */}
              {qualityPickerItem && qualityPickerAnalysis && (
                <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4">
                  <div className="w-full max-w-2xl rounded-2xl border border-emerald-500/30 bg-[#12181A] p-4 shadow-2xl overflow-hidden">
                    <div className="mb-3 flex items-center justify-between border-b border-[#1E292B] pb-2">
                      <span className="text-sm font-semibold text-neutral-100">Select Quality</span>
                      <button
                        type="button"
                        onClick={cancelQualityPicker}
                        className="rounded-lg p-1.5 text-neutral-400 hover:bg-[#1E292B] hover:text-neutral-200"
                      >
                        <Icon name="x" className="h-5 w-5" />
                      </button>
                    </div>
                    <div className="mb-3 text-xs text-neutral-400">
                      <div className="truncate font-medium text-neutral-200">
                        {qualityPickerItem.filename || qualityPickerItem.url.split('/').pop() || 'stream'}
                      </div>
                      <div className="text-[10px]">{qualityPickerItem.url}</div>
                    </div>
                    <div className="max-h-64 overflow-y-auto space-y-2">
                      {qualityPickerAnalysis.qualities.map((q, idx) => (
                        <button
                          key={q.id}
                          type="button"
                          onClick={() => setQpSelectedQualityIdx(idx)}
                          className={`w-full text-left rounded-lg border p-2 transition-colors ${
                            qpSelectedQualityIdx === idx
                              ? 'border-emerald-500 bg-emerald-500/10'
                              : 'border-[#1E292B] bg-[#0B0F10] hover:border-emerald-500/30'
                          }`}
                        >
                          <div className="flex items-center justify-between">
                            <span className="font-medium text-neutral-100">{q.label}</span>
                            {qpSelectedQualityIdx === idx && (
                              <span className="text-emerald-400">âœ“</span>
                            )}
                          </div>
                          <div className="mt-0.5 flex flex-wrap gap-1.5 text-[10px] text-neutral-400">
                            {q.width && q.height && (
                              <span className="rounded bg-emerald-500/15 px-1.5 py-0.5 font-semibold text-emerald-300">
                                {q.width}x{q.height}
                              </span>
                            )}
                            {q.bandwidth && (
                              <span className="rounded bg-blue-500/15 px-1.5 py-0.5 font-semibold text-blue-300">
                                {(q.bandwidth / 1_000_000).toFixed(1)} Mbps
                              </span>
                            )}
                            {q.codecs && (
                              <span className="rounded bg-purple-500/15 px-1.5 py-0.5 font-semibold text-purple-300 truncate max-w-[120px]">
                                {q.codecs}
                              </span>
                            )}
                            {q.segmentsCount && (
                              <span className="rounded bg-neutral-500/15 px-1.5 py-0.5 font-semibold text-neutral-300">
                                {q.segmentsCount} segments
                              </span>
                            )}
                            {q.estimatedSizeBytes && (
                              <span className="rounded bg-amber-500/15 px-1.5 py-0.5 font-semibold text-amber-300">
                                ~{(q.estimatedSizeBytes / 1_048_576).toFixed(1)} MB
                              </span>
                            )}
                          </div>
                        </button>
                      ))}
                    </div>
                    {qualityPickerAnalysis.audioTracks.length > 0 && (
                      <div className="mt-3 space-y-1.5 border-t border-[#1E292B] pt-3">
                        <div className="mb-1.5 flex items-center gap-1.5 text-xs font-semibold text-emerald-400">
                          <Icon name="music" className="h-3.5 w-3.5" />
                          Audio Tracks
                        </div>
                        <div className="grid gap-1 sm:grid-cols-2">
                          {qualityPickerAnalysis.audioTracks.map((a, idx) => (
                            <label
                              key={a.id}
                              className={`flex items-center gap-1.5 rounded-lg border p-1.5 cursor-pointer ${
                                qpSelectedAudioIdx === idx
                                  ? 'border-emerald-500 bg-emerald-500/10'
                                  : 'border-[#1E292B] bg-[#0B0F10] hover:border-emerald-500/30'
                              }`}
                            >
                              <input
                                type="radio"
                                name="quality-audio"
                                checked={qpSelectedAudioIdx === idx}
                                onChange={() => setQpSelectedAudioIdx(idx)}
                                className="accent-emerald-500"
                              />
                              <span className="text-xs text-neutral-200 truncate">{a.name} â€” {a.language}</span>
                            </label>
                          ))}
                        </div>
                      </div>
                    )}
                    {qualityPickerAnalysis.subtitleTracks.length > 0 && (
                      <div className="mt-3 space-y-1.5 border-t border-[#1E292B] pt-3">
                        <div className="mb-1.5 flex items-center gap-1.5 text-xs font-semibold text-amber-400">
                          <Icon name="file" className="h-3.5 w-3.5" />
                          Subtitles (multi-select)
                        </div>
                        <div className="grid gap-1 sm:grid-cols-2">
                          {qualityPickerAnalysis.subtitleTracks.map((s, idx) => (
                            <label
                              key={s.id}
                              className={`flex items-center gap-1.5 rounded-lg border p-1.5 cursor-pointer ${
                                qpSelectedSubtitleIdxs.includes(idx)
                                  ? 'border-amber-500 bg-amber-500/10'
                                  : 'border-[#1E292B] bg-[#0B0F10] hover:border-amber-500/30'
                              }`}
                            >
                              <input
                                type="checkbox"
                                checked={qpSelectedSubtitleIdxs.includes(idx)}
                                onChange={(e) =>
                                  setQpSelectedSubtitleIdxs((prev) =>
                                    e.target.checked ? [...prev, idx] : prev.filter((i) => i !== idx)
                                  )
                                }
                                className="accent-amber-500"
                              />
                              <span className="text-xs text-neutral-200 truncate">{s.name} â€” {s.language}</span>
                            </label>
                          ))}
                        </div>
                      </div>
                    )}
                    <div className="mt-4 flex gap-2 border-t border-[#1E292B] pt-3">
                      <button
                        type="button"
                        onClick={cancelQualityPicker}
                        className="flex-1 rounded-lg border border-neutral-700 bg-[#0B0F10] py-2 font-semibold text-neutral-300 hover:bg-neutral-800"
                      >
                        Cancel
                      </button>
                      <button
                        type="button"
                        onClick={confirmQualityPicker}
                        className="flex-1 rounded-lg bg-emerald-600 py-2 font-semibold text-white hover:bg-emerald-500"
                      >
                        Confirm & Download
                      </button>
                    </div>
                  </div>
                </div>
              )}

      <AddDownloadModal
        open={!!addSheetData}
        data={addSheetData}
        isAndroid={isAndroid}
        storageStats={storageStats}
        onClose={() => setAddSheetData(null)}
        onPickFolder={async () => {
          if (!isTauri) return null;
          folderPickPurposeRef.current = 'download';
          const res = await invoke<string>('pick_folder');
          if (!res || res === 'pending' || res === 'android_saf') return null;
          applyPickedFolder(res);
          return res;
        }}
        onSubmit={async (payload) => {
          const trimmedUrl = payload.url.trim();
          const isTorrentLink =
            /^magnet:/i.test(trimmedUrl) || /\.torrent(\?|$)/i.test(trimmedUrl);
          if (isTorrentLink && isTauri) {
            try {
              await invoke<TorrentProgress>('add_torrent', {
                source: trimmedUrl,
                destination: payload.destination?.trim() || null,
              });
              await refreshTorrents();
              setAddSheetData(null);
              setShowCapturedDrawer(false);
              setUrlInput('');
              setView('transfers');
              setEngineFilter('torrent');
              showToast('Torrent added');
            } catch (err) {
              const msg = err instanceof Error ? err.message : String(err);
              setErrorMsg(msg);
              throw new Error(msg);
            }
            return;
          }
          try {
            await invoke('queue_download_from_sheet', {
              params: {
                url: payload.url,
                filename: payload.filename,
                destination: payload.destination,
                startImmediately: payload.startImmediately,
                wifiOnly: payload.wifiOnly,
                sourcePage: payload.sourcePage ?? null,
                headers: payload.headers ?? null,
                mediaType: payload.mediaType ?? null,
                durationSecs: payload.durationSecs ?? null,
                resolution: payload.resolution ?? null,
                partsTotal: payload.partsTotal ?? null,
                canResume: payload.canResume ?? null,
                subtitles: payload.subtitles,
              },
            });
            setAddSheetData(null);
            setShowCapturedDrawer(false);
            setUrlInput('');
            setView('transfers');
            await refreshDownloads();
            showToast(payload.startImmediately ? 'Download started' : 'Added to Transfers');
          } catch (err) {
            const msg = err instanceof Error ? err.message : String(err);
            setErrorMsg(msg);
            throw new Error(msg);
          }
        }}
        onCopy={async (t) => {
          const ok = await copyToClipboard(t);
          showToast(ok ? 'Copied to clipboard' : 'Could not copy to clipboard');
        }}
        onPreview={(u) => {
          setAddSheetData(null);
          setBrowserUrl(u);
          setView('browser');
          void navigateBrowser(u);
        }}
        onSendToPc={
          pcTargetHost.trim()
            ? async (p) => {
                await invoke('send_to_pc_handoff', {
                  targetHost: pcTargetHost.trim(),
                  token: pcTargetToken.trim(),
                  payload: {
                    url: p.url,
                    filename: p.filename,
                    headers: p.headers ?? null,
                    isTorrent: p.url.startsWith('magnet:?'),
                  },
                });
                setAddSheetData(null);
                showToast('Sent to Paired PC');
              }
            : undefined
        }
        formatBytes={(b) => formatBytes(b ?? undefined)}
        isLight={resolvedTheme === 'light'}
      />

      <DownloadPropertiesModal
        item={propertiesItem}
        onClose={() => setPropertiesItem(null)}
        onCopy={async (t) => {
          const ok = await copyToClipboard(t);
          showToast(ok ? 'Copied to clipboard' : 'Could not copy to clipboard');
        }}
        onOpenFile={handleOpenCompletedFile}
        onToggleWifiOnly={async (id, wifiOnly) => {
          try {
            await invoke('set_download_wifi_only', { id, wifiOnly });
            await refreshDownloads();
            setPropertiesItem((prev) => (prev && prev.id === id ? { ...prev, wifiOnly } : prev));
          } catch (err) {
            setErrorMsg(String(err));
          }
        }}
        formatBytes={formatBytes}
        isLight={resolvedTheme === 'light'}
      />

      {toastMsg && (
        <div className="pointer-events-none fixed bottom-20 left-1/2 z-[60] -translate-x-1/2 rounded-full border border-emerald-500/40 bg-neutral-900/95 px-4 py-1.5 text-xs font-medium text-emerald-300 shadow-lg backdrop-blur">
          {toastMsg}
        </div>
      )}
      {/* Real Brave-Style Shields & Hosts Ad-Blocker Manager */}
      {showFiltersModal && (() => {
        let currentSiteHost = '';
        try {
          if (browserUrl.trim()) {
            currentSiteHost = new URL(browserUrl.trim()).hostname.toLowerCase();
          }
        } catch {
          // ignore
        }
        const siteAllowed =
          !!currentSiteHost &&
          adblockState.allowlistedSites.some(
            (d) => currentSiteHost === d || currentSiteHost.endsWith(`.${d}`)
          );
        return (
          <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4">
            <div className="flex max-h-[85vh] w-full max-w-lg flex-col rounded-2xl border border-neutral-800 bg-neutral-900 p-4 shadow-2xl">
              <div className="mb-3 flex items-center justify-between border-b border-neutral-800 pb-2.5">
                <div>
                  <h3 className="text-sm font-bold text-neutral-100">Shields &amp; Ad-Blocker</h3>
                  <p className="text-[11px] text-neutral-400">
                    Requests blocked:{' '}
                    <span className="font-semibold text-emerald-400">
                      {adblockState.blockedCount.toLocaleString()}
                    </span>
                  </p>
                </div>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={async () => {
                      if (!isTauri) return;
                      try {
                        const updated = await invoke<AdblockState>('reset_adblock_stats');
                        setAdblockState(updated);
                      } catch (e) {
                        setErrorMsg(String(e));
                      }
                    }}
                    className="rounded border border-neutral-700 px-2 py-0.5 text-[11px] text-neutral-300 hover:bg-neutral-800"
                  >
                    Reset Count
                  </button>
                  <button
                    type="button"
                    onClick={() => setShowFiltersModal(false)}
                    className="rounded px-2 py-0.5 text-sm text-neutral-400 hover:bg-neutral-800"
                  >
                    Ã—
                  </button>
                </div>
              </div>

              <div className="mb-3 space-y-2">
                <div className="flex items-center justify-between rounded-xl border border-neutral-800 bg-neutral-950/70 px-3 py-2.5">
                  <div>
                    <div className="text-xs font-semibold text-neutral-100">
                      Global ADM Shields
                    </div>
                    <div className="text-[11px] text-neutral-400">
                      Blocks ad networks, trackers, popups &amp; ad containers
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={async () => {
                      const next = !adblockState.shieldsEnabled;
                      setAdblockState((prev) => ({ ...prev, shieldsEnabled: next }));
                      if (isTauri) {
                        try {
                          const updated = await invoke<AdblockState>('set_shields_enabled', {
                            enabled: next,
                          });
                          setAdblockState(updated);
                        } catch (e) {
                          setErrorMsg(String(e));
                        }
                      }
                    }}
                    className={`relative h-6 w-11 shrink-0 rounded-full transition-colors ${
                      adblockState.shieldsEnabled ? 'bg-emerald-600' : 'bg-neutral-700'
                    }`}
                  >
                    <span
                      className={`block h-4 w-4 rounded-full bg-white transition-transform ${
                        adblockState.shieldsEnabled ? 'translate-x-6' : 'translate-x-1'
                      }`}
                    />
                  </button>
                </div>

                {currentSiteHost && (
                  <div className="flex items-center justify-between rounded-xl border border-neutral-800 bg-neutral-950/70 px-3 py-2.5">
                    <div className="min-w-0 flex-1 pr-2">
                      <div className="truncate text-xs font-semibold text-neutral-100">
                        Site Shields: {currentSiteHost}
                      </div>
                      <div className="text-[11px] text-neutral-400">
                        {siteAllowed ? 'Allowlisted (Shields paused on this site)' : 'Protected'}
                      </div>
                    </div>
                    <button
                      type="button"
                      onClick={async () => {
                        if (!isTauri) return;
                        try {
                          const updated = await invoke<AdblockState>('toggle_site_allowlist', {
                            host: currentSiteHost,
                          });
                          setAdblockState(updated);
                        } catch (e) {
                          setErrorMsg(String(e));
                        }
                      }}
                      className={`shrink-0 rounded-lg border px-2.5 py-1 text-[11px] font-semibold ${
                        siteAllowed
                          ? 'border-amber-500/40 bg-amber-500/15 text-amber-300'
                          : 'border-emerald-500/40 bg-emerald-500/15 text-emerald-300'
                      }`}
                    >
                      {siteAllowed ? 'Enable Shields' : 'Allow Site'}
                    </button>
                  </div>
                )}
              </div>

              <form
                onSubmit={async (e) => {
                  e.preventDefault();
                  const host = manualHostInput.trim();
                  if (!host || !isTauri) return;
                  try {
                    const updated = await invoke<AdblockState>('add_custom_ad_domain', {
                      domain: host,
                    });
                    setAdblockState(updated);
                    setManualHostInput('');
                  } catch (err) {
                    setErrorMsg(String(err));
                  }
                }}
                className="mb-3 flex gap-2"
              >
                <input
                  type="text"
                  value={manualHostInput}
                  onChange={(e) => setManualHostInput(e.target.value)}
                  placeholder="Block custom domain (e.g. ads.example.com)"
                  className="min-w-0 flex-1 rounded-lg border border-neutral-700 bg-neutral-950 px-3 py-1.5 text-xs text-neutral-100 outline-none focus:border-purple-500"
                />
                <button
                  type="submit"
                  className="shrink-0 rounded-lg bg-purple-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-purple-500"
                >
                  + Block
                </button>
              </form>

              <div className="min-h-0 flex-1 space-y-3 overflow-y-auto pr-1">
                <div>
                  <div className="mb-1.5 text-[10px] font-bold uppercase tracking-wider text-neutral-500">
                    Custom Blocked Domains ({adblockState.customDomains.length})
                  </div>
                  {adblockState.customDomains.length === 0 ? (
                    <div className="rounded-lg border border-dashed border-neutral-800 px-3 py-3 text-center text-[11px] text-neutral-500">
                      No custom domains added. Built-in tracker &amp; ad-network rules are active.
                    </div>
                  ) : (
                    <div className="space-y-1.5">
                      {adblockState.customDomains.map((dom) => (
                        <div
                          key={dom}
                          className="flex items-center justify-between gap-2 rounded-lg border border-neutral-800 bg-neutral-950/70 px-3 py-2 text-xs"
                        >
                          <span className="truncate font-mono text-neutral-200">{dom}</span>
                          <button
                            type="button"
                            onClick={async () => {
                              if (!isTauri) return;
                              try {
                                const updated = await invoke<AdblockState>(
                                  'remove_custom_ad_domain',
                                  { domain: dom }
                                );
                                setAdblockState(updated);
                              } catch (err) {
                                setErrorMsg(String(err));
                              }
                            }}
                            className="shrink-0 rounded border border-rose-500/30 px-2 py-0.5 text-[11px] text-rose-300 hover:bg-rose-500/15"
                          >
                            Remove
                          </button>
                        </div>
                      ))}
                    </div>
                  )}
                </div>

                {adblockState.allowlistedSites.length > 0 && (
                  <div>
                    <div className="mb-1.5 text-[10px] font-bold uppercase tracking-wider text-neutral-500">
                      Allowlisted Sites ({adblockState.allowlistedSites.length})
                    </div>
                    <div className="space-y-1.5">
                      {adblockState.allowlistedSites.map((site) => (
                        <div
                          key={site}
                          className="flex items-center justify-between gap-2 rounded-lg border border-neutral-800 bg-neutral-950/70 px-3 py-2 text-xs"
                        >
                          <span className="truncate font-mono text-amber-300">{site}</span>
                          <button
                            type="button"
                            onClick={async () => {
                              if (!isTauri) return;
                              try {
                                const updated = await invoke<AdblockState>(
                                  'toggle_site_allowlist',
                                  { host: site }
                                );
                                setAdblockState(updated);
                              } catch (err) {
                                setErrorMsg(String(err));
                              }
                            }}
                            className="shrink-0 rounded border border-neutral-700 px-2 py-0.5 text-[11px] text-neutral-300 hover:bg-neutral-800"
                          >
                            Re-enable Shields
                          </button>
                        </div>
                      ))}
                    </div>
                  </div>
                )}
              </div>
            </div>
          </div>
        );
      })()}
    </div>
  );
}
