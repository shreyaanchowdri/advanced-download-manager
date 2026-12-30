import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { SpeedGraph } from './components/SpeedGraph';
import { TorrentDetailsModal } from './components/TorrentDetailsModal';
import { AddDownloadModal, type AddDownloadSheetData } from './components/AddDownloadModal';
import { DownloadPropertiesModal } from './components/DownloadPropertiesModal';
import type {
  AppSettings,
  DownloadCategory,
  DownloadProgress,
  DownloadRequest,
  TorrentDetails,
  TorrentFileInfo,
  TorrentProgress,
} from '../../../packages/shared-types';

type WorkspaceView = 'transfers' | 'media' | 'browser' | 'settings';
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

function formatEta(sec?: number): string {
  if (sec === undefined || sec === null || !Number.isFinite(sec) || sec < 0) return '∞';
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
  if (s === 'completed') return 'completed';
  if (s === 'paused' || s === 'pausing') return 'paused';
  if (s === 'queued' || s === 'initializing') return 'queued';
  if (s === 'failed' || s === 'error' || s === 'cancelled') return 'failed';
  return 'other';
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
  const [folderPickerOpen, setFolderPickerOpen] = useState(false);
  const [destError, setDestError] = useState<string | null>(null);
  const [urlInput, setUrlInput] = useState('');
  const [customDest, setCustomDest] = useState('');
  const [addingTransfer, setAddingTransfer] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [savedNotice, setSavedNotice] = useState(false);

  // Media Grabber
  const [mediaUrl, setMediaUrl] = useState('');
  const [mediaAnalysis, setMediaAnalysis] = useState<MediaAnalysis | null>(null);
  const [selectedQualityIdx, setSelectedQualityIdx] = useState(0);
  const [selectedAudioIdx, setSelectedAudioIdx] = useState(-1);
  const [mediaFilename, setMediaFilename] = useState('video.mp4');
  const [mediaStatusMsg, setMediaStatusMsg] = useState<string | null>(null);
  const [mediaBusy, setMediaBusy] = useState(false);

  // Integrated Browser
  const [tabs, setTabs] = useState<BrowserTab[]>([
    { id: 'tab-1', title: 'Start', url: '' },
  ]);
  const [activeTabId, setActiveTabId] = useState('tab-1');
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
  const [browserPaneActive, setBrowserPaneActive] = useState(false);
  const browserPaneRef = useRef<HTMLDivElement | null>(null);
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
  const [desktopSite, setDesktopSite] = useState(false);
  const [showBrowserTabsModal, setShowBrowserTabsModal] = useState(false);
  const [showFindInPage, setShowFindInPage] = useState(false);
  const [findQuery, setFindQuery] = useState('');
  const [handoffStatus, setHandoffStatus] = useState<{
    enabled: boolean;
    port: number;
    token: string;
    localIps: string[];
  } | null>(null);
  const [pcTargetHost, setPcTargetHost] = useState(() => {
    try { return localStorage.getItem('adm_pc_handoff_target') || ''; } catch { return ''; }
  });
  const [pcTargetToken, setPcTargetToken] = useState(() => {
    try { return localStorage.getItem('adm_pc_handoff_token') || ''; } catch { return ''; }
  });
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

  const resolvedTheme = themeMode === 'system' ? (systemPrefersLight ? 'light' : 'dark') : themeMode;

  useEffect(() => {
    document.documentElement.dataset.theme = resolvedTheme;
    try {
      localStorage.setItem('adm_theme', themeMode);
    } catch {
      // ignore storage quota errors
    }
  }, [resolvedTheme, themeMode]);

  const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
  const lastTorrentSigRef = useRef('');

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
          `${t.id}:${t.status}:${t.downloadedBytes}:${t.totalBytes}:${t.percentage}:${t.speedBytesPerSecond}:${t.uploadSpeedBytesPerSecond ?? 0}:${t.peersConnected ?? 0}:${t.name}:${t.error ?? ''}`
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

    const unlistenCapture = listen<CapturedMediaItem>('browser-media-captured', (event) => {
      const captured = event.payload;
      setScannedLinks((prev) =>
        prev.some((x) => x.url === captured.url) ? prev : [captured, ...prev]
      );
    });

    const unlistenBrowserDl = listen<ScannedLink>('browser-download-requested', (event) => {
      const item = event.payload;
      let host = '';
      try {
        host = new URL(item.url).hostname;
      } catch {
        host = '';
      }
      void openAddSheetFromCapture({
        url: item.url,
        filename: item.url.split('/').pop()?.split('?')[0] || 'download',
        kind: item.kind,
        headers: {},
        host,
      }).catch((err) => setErrorMsg(String(err)));
    });

    const unlistenMagnet = listen<string>('browser-magnet-captured', () => {
      refreshTorrents().catch(() => {});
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
    };
  }, [isTauri, refreshDownloads, refreshTorrents]);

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

  const unifiedTransfers = useMemo<UnifiedTransfer[]>(() => {
    const httpItems: UnifiedTransfer[] = downloads.map((d) => ({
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
    }));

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
        meta:
          (t.peersConnected ?? 0) > 0 || (t.uploadSpeedBytesPerSecond ?? 0) > 0
            ? `${t.peersConnected ?? 0} peers • ↑ ${formatBytes(t.uploadSpeedBytesPerSecond ?? 0)}/s`
            : normalizeStatus(t.status) === 'completed'
              ? '0 peers'
              : 'Connecting to peers...',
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

  async function refreshStorageStats() {
    if (!isTauri) return;
    try {
      const stats = await invoke<StorageStats>('get_storage_stats');
      setStorageStats(stats);
    } catch {
      // ignore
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
      await invoke('download_captured_item', {
        url: item.url,
        filename: item.filename || null,
        kind: item.kind,
        headers: item.headers || {},
      });
      setShowCapturedDrawer(false);
      setView('transfers');
      setEngineFilter('torrent');
      await refreshTorrents();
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
    if (isTauri && (item.kind === 'hls' || item.kind === 'dash')) {
      try {
        const analysis = await invoke<MediaAnalysis>('analyze_media', {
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
    const activeTabTitle = tabs.find((t) => t.id === activeTabId)?.title;
    const resolvedPageTitle =
      activeTabTitle && activeTabTitle !== 'New Tab'
        ? activeTabTitle
        : browseResult?.title || undefined;
    setAddSheetData({
      url: chosenUrl,
      filename: item.filename || guessFilenameFromUrl(chosenUrl),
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
      return;
    }
    setSettings(cleaned);
    try {
      if (isTauri) {
        await invoke('save_settings', { settings: cleaned });
      }
      setSavedNotice(true);
      setTimeout(() => setSavedNotice(false), 2000);
    } catch (err) {
      const errMsg = String(err);
      setDestError(errMsg);
      setErrorMsg(errMsg);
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

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-neutral-950 pt-[env(safe-area-inset-top)] text-neutral-100 select-none md:pt-0">
      {/* Top Toolbar (Desktop) / Clean Header (Mobile) */}
      <header className="flex shrink-0 items-center justify-between gap-2 border-b border-neutral-800 bg-neutral-900/95 px-3 py-2.5 md:py-2">
        <div className="flex min-w-0 items-center gap-2.5">
          <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl bg-gradient-to-br from-neutral-900 to-neutral-800 border border-emerald-500/40 shadow-sm">
            <svg viewBox="0 0 32 32" className="h-5 w-5" fill="none" aria-hidden="true">
              <defs>
                <linearGradient id="admLogoGrad" x1="6" y1="4" x2="26" y2="28" gradientUnits="userSpaceOnUse">
                  <stop offset="0%" stopColor="#34d399" />
                  <stop offset="100%" stopColor="#22d3ee" />
                </linearGradient>
              </defs>
              <path
                d="M16 5v15m0 0-6-6m6 6 6-6M7 26h18"
                stroke="url(#admLogoGrad)"
                strokeWidth="3"
                strokeLinecap="round"
                strokeLinejoin="round"
              />
            </svg>
          </div>
          <span className="text-sm font-semibold tracking-tight text-neutral-100">
            Advanced DM
          </span>

          <div className="ml-2 hidden items-center gap-1 rounded-lg border border-neutral-800 bg-neutral-950 p-0.5 md:flex">
            {([
              ['transfers', 'Transfers'],
              ['media', 'Media Grabber'],
              ['browser', 'Browser'],
              ['settings', 'Settings'],
            ] as [WorkspaceView, string][]).map(([key, label]) => (
              <button
                key={key}
                onClick={() => setView(key)}
                className={`shrink-0 rounded-md px-2.5 py-1 text-xs font-medium transition-colors ${
                  view === key
                    ? 'bg-emerald-600 text-white'
                    : 'text-neutral-400 hover:bg-neutral-800 hover:text-neutral-100'
                }`}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        {/* Mobile: Theme toggle + Globe Browser button + live speed pill */}
        <div className="flex items-center gap-1.5 md:hidden">
          <button
            type="button"
            onClick={() =>
              setThemeMode((m) => (m === 'system' ? 'dark' : m === 'dark' ? 'light' : 'system'))
            }
            className="flex h-7 w-7 items-center justify-center rounded-full border border-neutral-700 bg-neutral-800 text-xs text-neutral-200"
            title={`Theme: ${themeMode}`}
          >
            {themeMode === 'system' ? '🌓' : themeMode === 'light' ? '☀' : '🌙'}
          </button>
          <button
            type="button"
            onClick={() => setView('browser')}
            className={`flex h-7 w-7 items-center justify-center rounded-full border text-xs transition-colors ${
              view === 'browser'
                ? 'border-emerald-500 bg-emerald-600 text-white'
                : 'border-neutral-700 bg-neutral-800 text-neutral-200'
            }`}
            title="Open Browser"
          >
            🌐
          </button>
          <div className="rounded-full border border-emerald-500/30 bg-emerald-500/10 px-2.5 py-0.5 text-[11px] font-semibold text-emerald-400">
            ↓ {formatBytes(totalSpeed)}/s
          </div>
        </div>

        {/* Selected-row quick toolbar (Desktop) */}
        <div className="hidden items-center gap-1.5 md:flex">
          <button
            type="button"
            disabled={!selectedTransfer}
            onClick={() => selectedTransfer && handleResumeTransfer(selectedTransfer)}
            className="rounded-md border border-neutral-700 bg-neutral-800/80 px-2.5 py-1 text-xs font-medium text-emerald-400 hover:bg-neutral-700 disabled:opacity-35"
            title="Resume selected"
          >
            ▶ Resume
          </button>
          <button
            type="button"
            disabled={!selectedTransfer}
            onClick={() => selectedTransfer && handlePauseTransfer(selectedTransfer)}
            className="rounded-md border border-neutral-700 bg-neutral-800/80 px-2.5 py-1 text-xs font-medium text-amber-400 hover:bg-neutral-700 disabled:opacity-35"
            title="Pause selected"
          >
            ⏸ Pause
          </button>
          <button
            type="button"
            disabled={!selectedTransfer}
            onClick={() => selectedTransfer && handleRemoveTransfer(selectedTransfer)}
            className="rounded-md border border-neutral-700 bg-neutral-800/80 px-2.5 py-1 text-xs font-medium text-rose-400 hover:bg-neutral-700 disabled:opacity-35"
            title="Remove selected"
          >
            ✕ Remove
          </button>
          <button
            type="button"
            onClick={handlePauseAll}
            className="rounded-md border border-neutral-700 bg-neutral-800/80 px-2 py-1 text-xs text-neutral-300 hover:bg-neutral-700"
            title="Pause all transfers"
          >
            ⏸ All
          </button>
          <button
            type="button"
            onClick={handleResumeAll}
            className="rounded-md border border-neutral-700 bg-neutral-800/80 px-2 py-1 text-xs text-neutral-300 hover:bg-neutral-700"
            title="Resume all paused/failed"
          >
            ▶ All
          </button>
          <button
            type="button"
            onClick={handleRetryFailed}
            className="rounded-md border border-neutral-700 bg-neutral-800/80 px-2 py-1 text-xs text-amber-300 hover:bg-neutral-700"
            title="Retry all failed downloads"
          >
            Retry Failed
          </button>
          <button
            type="button"
            onClick={handleClearCompleted}
            className="rounded-md border border-neutral-700 bg-neutral-800/80 px-2 py-1 text-xs text-neutral-400 hover:bg-neutral-700"
            title="Clear completed/cancelled HTTP downloads"
          >
            Clear Done
          </button>
          <button
            type="button"
            onClick={() =>
              setThemeMode((m) => (m === 'system' ? 'dark' : m === 'dark' ? 'light' : 'system'))
            }
            className="rounded-md border border-neutral-700 bg-neutral-800/80 px-2 py-1 text-xs text-neutral-300 hover:bg-neutral-700"
            title={`Theme: ${themeMode} (click to switch)`}
          >
            {themeMode === 'system' ? '🌓 System' : themeMode === 'light' ? '☀ Light' : '🌙 Dark'}
          </button>
          {view === 'transfers' && (
            <input
              type="text"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="Filter transfers..."
              className="ml-1 w-40 rounded-md border border-neutral-700 bg-neutral-950 px-2.5 py-1 text-xs text-neutral-100 outline-none focus:border-emerald-500 sm:w-48"
            />
          )}
        </div>
      </header>

      {/* Quick Add URL / Magnet / .torrent bar */}
      <form
        onSubmit={handleAddDownload}
        className="flex shrink-0 items-center gap-2 border-b border-neutral-800/80 bg-neutral-900/50 px-3 py-2"
      >
        <input
          type="text"
          value={urlInput}
          onChange={(e) => setUrlInput(e.target.value)}
          placeholder="Paste URL, magnet:? link, or .torrent..."
          className="min-w-0 flex-1 rounded-md border border-neutral-700 bg-neutral-950 px-3 py-2 text-xs text-neutral-100 outline-none focus:border-emerald-500 md:py-1.5"
        />
        <input
          type="text"
          value={customDest}
          onChange={(e) => setCustomDest(e.target.value)}
          placeholder={`Save to: ${settings.defaultDestination || 'Default folder'}`}
          className="hidden w-60 rounded-md border border-neutral-700 bg-neutral-950 px-2.5 py-1.5 text-xs text-neutral-300 outline-none focus:border-emerald-500 md:block"
        />
        <button
          type="submit"
          disabled={addingTransfer}
          className="rounded-md bg-emerald-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
        >
          {addingTransfer ? 'Adding Torrent...' : '+ Add'}
        </button>
      </form>

      {errorMsg && (
        <div className="flex shrink-0 items-center justify-between border-b border-rose-500/30 bg-rose-500/10 px-4 py-1.5 text-xs text-rose-300">
          <span className="truncate">{errorMsg}</span>
          <button onClick={() => setErrorMsg(null)} className="ml-3 font-semibold hover:text-white">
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
              <div className="flex flex-col gap-2 p-2.5 md:hidden">
                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    onClick={() => setShowCategoryDrawer(true)}
                    className="rounded-md border border-neutral-800 bg-neutral-900 px-2.5 py-1.5 text-xs text-neutral-200"
                    title="Categories & Quick Settings"
                  >
                    ☰
                  </button>
                  <input
                    type="text"
                    value={searchQuery}
                    onChange={(e) => setSearchQuery(e.target.value)}
                    placeholder="Search downloads..."
                    className="min-w-0 flex-1 rounded-md border border-neutral-800 bg-neutral-900 px-2.5 py-1.5 text-xs text-neutral-100 outline-none focus:border-emerald-500"
                  />
                  <button
                    type="button"
                    onClick={handlePauseAll}
                    className="rounded-md border border-neutral-800 bg-neutral-900 px-2 py-1.5 text-[11px] text-amber-300"
                  >
                    ⏸ All
                  </button>
                  <button
                    type="button"
                    onClick={handleResumeAll}
                    className="rounded-md border border-neutral-800 bg-neutral-900 px-2 py-1.5 text-[11px] text-emerald-300"
                  >
                    ▶ All
                  </button>
                  <button
                    type="button"
                    onClick={handleRetryFailed}
                    className="rounded-md border border-neutral-800 bg-neutral-900 px-2 py-1.5 text-[11px] text-amber-300"
                  >
                    Retry
                  </button>
                  <button
                    type="button"
                    onClick={handleClearCompleted}
                    className="rounded-md border border-neutral-800 bg-neutral-900 px-2 py-1.5 text-[11px] text-neutral-400"
                  >
                    Clear
                  </button>
                </div>
                <div className="flex flex-wrap gap-1 text-[11px]">
                  {([
                    ['all', 'All'],
                    ['http', 'HTTP'],
                    ['torrent', 'Torrents'],
                  ] as [EngineFilter, string][]).map(([key, label]) => (
                    <button
                      key={key}
                      type="button"
                      onClick={() => setEngineFilter(key)}
                      className={`rounded-full px-2.5 py-0.5 font-medium ${
                        engineFilter === key
                          ? 'bg-emerald-600 text-white'
                          : 'border border-neutral-800 bg-neutral-900 text-neutral-400'
                      }`}
                    >
                      {label}
                    </button>
                  ))}
                  {([
                    ['all', 'Any Status'],
                    ['downloading', 'Active'],
                    ['completed', 'Done'],
                    ['failed', 'Failed'],
                  ] as [StatusFilter, string][]).map(([key, label]) => (
                    <button
                      key={key}
                      type="button"
                      onClick={() => setStatusFilter(key)}
                      className={`rounded-full px-2.5 py-0.5 font-medium ${
                        statusFilter === key
                          ? 'bg-cyan-600 text-white'
                          : 'border border-neutral-800 bg-neutral-900 text-neutral-400'
                      }`}
                    >
                      {label}
                    </button>
                  ))}
                </div>
                {filteredTransfers.length > 0 && (
                  <div className="rounded-xl border border-slate-800/70 bg-slate-900/40 p-2">
                    <SpeedGraph
                      currentSpeedBps={totalSpeed}
                      samples={speedHistory}
                      formatBytes={formatBytes}
                    />
                  </div>
                )}
                {filteredTransfers.length === 0 ? (
                  <div className="rounded-lg border border-dashed border-neutral-800 px-4 py-12 text-center text-xs text-neutral-500">
                    <div>No transfers match this filter. Paste a URL, magnet link, or `.torrent` above.</div>
                    {restoringTorrents && torrents.length === 0 && (
                      <div className="mt-2 text-[11px] text-purple-300/80">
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
                            if (item.raw.status === 'initializing' || item.raw.id >= 4294957296) {
                              showToast('Torrent metadata is still initializing...');
                            } else {
                              void openTorrentDetails(item.raw.id);
                            }
                          } else {
                            setPropertiesItem(item.raw);
                          }
                        }}
                        className={`cursor-pointer rounded-xl border p-3 transition ${
                          isSelected
                            ? 'border-emerald-500/50 bg-emerald-600/10'
                            : resolvedTheme === 'light'
                              ? 'border-slate-200 bg-white text-slate-900 shadow-sm'
                              : 'border-slate-800 bg-[#121821]'
                        }`}
                      >
                        <div className="flex items-start justify-between gap-2">
                          <div className="min-w-0 flex-1">
                            <div
                              className={`line-clamp-2 text-xs font-semibold ${
                                resolvedTheme === 'light' ? 'text-slate-900' : 'text-slate-100'
                              }`}
                            >
                              {item.name}
                            </div>
                            <div className="mt-1 flex flex-wrap items-center gap-1.5 text-[10px] text-slate-400 tabular-nums">
                              <span
                                className={`rounded px-1.5 py-0.5 font-semibold uppercase ${
                                  item.kind === 'torrent'
                                    ? 'bg-purple-500/15 text-purple-300'
                                    : 'bg-emerald-500/15 text-emerald-300'
                                }`}
                              >
                                {typeBadge}
                              </span>
                              <span
                                className={`rounded border px-1.5 py-0.5 font-semibold uppercase ${statusBadgeClass(
                                  item.status
                                )}`}
                              >
                                {item.status}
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
                              {item.kind === 'torrent' && (
                                <span className="text-purple-300/80">{item.meta}</span>
                              )}
                            </div>
                          </div>
                          <div className="text-right text-[11px] font-semibold text-emerald-400 tabular-nums">
                            {norm === 'completed' || item.speedBytesPerSecond <= 0
                              ? '0 B/s'
                              : `${formatBytes(item.speedBytesPerSecond)}/s`}
                            <div className="text-[10px] font-normal text-slate-500">
                              {norm === 'completed'
                                ? 'Completed'
                                : norm === 'paused'
                                  ? 'Paused'
                                  : `ETA ${formatEta(item.etaSeconds)}`}
                            </div>
                          </div>
                        </div>

                        <div className="mt-2.5 flex items-center gap-2">
                          <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-slate-800">
                            <div
                              className={`h-full w-full origin-left transition-transform duration-150 ${
                                norm === 'downloading' ? 'animate-pulse ' : ''
                              }${
                                item.kind === 'torrent' ? 'bg-purple-500' : 'bg-emerald-500'
                              }`}
                              style={{ transform: `scaleX(${pct / 100})` }}
                            />
                          </div>
                          <span className="w-8 text-right text-[10px] text-slate-400 tabular-nums">
                            {pct.toFixed(0)}%
                          </span>
                        </div>

                        {item.error && (
                          <div
                            className={`mt-2 rounded px-2 py-1 text-[10px] break-words ${
                              isReconnecting
                                ? 'bg-amber-500/15 text-amber-300'
                                : 'bg-rose-500/10 text-rose-300'
                            }`}
                          >
                            {item.error}
                          </div>
                        )}

                        <div
                          className="mt-2.5 flex flex-wrap justify-end gap-2"
                          onClick={(e) => e.stopPropagation()}
                        >
                          {item.kind === 'http' && norm === 'completed' && (
                            <button
                              onClick={() => handleOpenCompletedFile(item.raw)}
                              className="rounded-lg bg-emerald-500 px-3 py-1 text-[11px] font-semibold text-slate-950 hover:bg-emerald-400"
                            >
                              {isPlayable ? 'Play' : 'Open'}
                            </button>
                          )}
                          {item.kind === 'http' && (
                            <button
                              onClick={() => setPropertiesItem(item.raw)}
                              className="rounded-lg border border-slate-700 px-2.5 py-1 text-[11px] text-slate-200 hover:bg-slate-800"
                            >
                              Properties
                            </button>
                          )}
                          {(norm === 'downloading' || (item.kind === 'http' && norm === 'queued')) && (
                            <button
                              onClick={() => handlePauseTransfer(item)}
                              className="rounded-lg border border-slate-700 px-2.5 py-1 text-[11px] text-slate-200"
                            >
                              Pause
                            </button>
                          )}
                          {(norm === 'paused' || norm === 'failed') && (
                            <button
                              onClick={() => handleResumeTransfer(item)}
                              className="rounded-lg bg-emerald-600 px-2.5 py-1 text-[11px] font-semibold text-white"
                            >
                              Resume
                            </button>
                          )}
                          <button
                            onClick={() => handleRemoveTransfer(item, false)}
                            className="rounded-lg border border-slate-700 px-2.5 py-1 text-[11px] text-rose-400"
                          >
                            Remove
                          </button>
                          {item.kind === 'torrent' && (
                            <>
                              <button
                                disabled={item.raw.status === 'initializing' || item.raw.id >= 4294957296}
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
                                className="rounded border border-neutral-700 px-2 py-1 text-[11px] text-neutral-200 disabled:opacity-40"
                              >
                                Files
                              </button>
                              <button
                                onClick={() => handleRemoveTransfer(item, true)}
                                className="rounded border border-rose-500/30 bg-rose-500/10 px-2 py-1 text-[11px] text-rose-300"
                              >
                                Del+Files
                              </button>
                            </>
                          )}
                        </div>
                      </div>
                    );
                  })
                )}
              </div>

              <table className="hidden w-full border-collapse text-left text-xs md:table">
                <thead className="sticky top-0 z-10 border-b border-neutral-800 bg-neutral-900 text-[11px] font-semibold text-neutral-400">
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
                        <div>No transfers match this filter. Paste a URL, magnet link, or `.torrent` above.</div>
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
                      return (
                        <tr
                          key={item.key}
                          onClick={() => {
                            setSelectedKey(item.key);
                            if (item.kind === 'torrent') {
                              void openTorrentDetails(item.raw.id);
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
                              <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-slate-800">
                                <div
                                  className={`h-full w-full origin-left transition-transform duration-150 ${
                                    item.kind === 'torrent' ? 'bg-purple-500' : 'bg-emerald-500'
                                  }`}
                                  style={{ transform: `scaleX(${pct / 100})` }}
                                />
                              </div>
                              <span className="w-9 text-right text-[11px] text-slate-400 tabular-nums">
                                {pct.toFixed(0)}%
                              </span>
                            </div>
                          </td>
                          <td className="px-2 py-2">
                            <span
                              className={`inline-block rounded border px-1.5 py-0.5 text-[10px] font-semibold uppercase ${statusBadgeClass(
                                item.status
                              )}`}
                            >
                              {item.status}
                            </span>
                          </td>
                          <td className="px-2 py-2 font-medium text-emerald-400 tabular-nums">
                            {norm === 'completed' || item.speedBytesPerSecond <= 0
                              ? '0 B/s'
                              : `${formatBytes(item.speedBytesPerSecond)}/s`}
                          </td>
                          <td className="px-2 py-2 text-slate-400 tabular-nums">
                            {norm === 'completed' ? 'Completed' : formatEta(item.etaSeconds)}
                          </td>
                          <td
                            className="px-2 py-2 text-right"
                            onClick={(e) => e.stopPropagation()}
                          >
                            <div className="inline-flex gap-1">
                              {item.kind === 'http' && norm === 'completed' && (
                                <button
                                  onClick={() => handleOpenCompletedFile(item.raw)}
                                  className="rounded bg-emerald-500 px-2 py-0.5 text-[11px] font-semibold text-slate-950 hover:bg-emerald-400"
                                >
                                  {isPlayable ? 'Play' : 'Open'}
                                </button>
                              )}
                              {item.kind === 'http' && (
                                <button
                                  onClick={() => setPropertiesItem(item.raw)}
                                  className="rounded border border-slate-700 px-1.5 py-0.5 text-[11px] text-slate-200 hover:bg-slate-800"
                                >
                                  Info
                                </button>
                              )}
                              {(norm === 'downloading' || (item.kind === 'http' && norm === 'queued')) && (
                                <button
                                  onClick={() => handlePauseTransfer(item)}
                                  className="rounded border border-slate-700 px-1.5 py-0.5 text-[11px] hover:bg-slate-800"
                                >
                                  Pause
                                </button>
                              )}
                              {(norm === 'paused' || norm === 'failed') && (
                                <button
                                  onClick={() => handleResumeTransfer(item)}
                                  className="rounded bg-emerald-600 px-1.5 py-0.5 text-[11px] text-white hover:bg-emerald-500"
                                >
                                  Resume
                                </button>
                              )}
                              <button
                                onClick={() => handleRemoveTransfer(item)}
                                className="rounded border border-slate-700 px-1.5 py-0.5 text-[11px] text-rose-400 hover:bg-slate-800"
                              >
                                Del
                              </button>
                              {item.kind === 'torrent' && (
                                <>
                                  <button
                                    disabled={item.raw.status === 'initializing' || item.raw.id >= 4294957296}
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
                                    className="rounded border border-neutral-700 px-1.5 py-0.5 text-[11px] text-neutral-200 hover:bg-neutral-800 disabled:opacity-40"
                                  >
                                    Files
                                  </button>
                                  <button
                                    onClick={() => handleRemoveTransfer(item, true)}
                                    className="rounded border border-rose-500/30 bg-rose-500/10 px-1.5 py-0.5 text-[11px] text-rose-300 hover:bg-rose-500/20"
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
                  {inspectorOpen ? '▾ Minimize' : '▴ Expand'}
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
                              ? `${selectedTransfer.raw.url} → ${selectedTransfer.raw.destination}`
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
                            onClick={() => navigator.clipboard?.writeText(selectedTransfer.raw.destination)}
                            className="rounded-md border border-neutral-700 px-3 py-1.5 text-neutral-200 hover:bg-neutral-800"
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
        <div className="min-h-0 flex-1 overflow-y-auto p-5">
          {view === 'media' && (
            <div className="max-w-3xl space-y-5">
              <form onSubmit={handleAnalyzeMedia} className="flex gap-2">
                <input
                  type="url"
                  value={mediaUrl}
                  onChange={(e) => setMediaUrl(e.target.value)}
                  placeholder="Paste HLS (.m3u8) or DASH (.mpd) manifest URL..."
                  className="min-w-0 flex-1 rounded-lg border border-neutral-700 bg-neutral-900 px-3 py-2 text-sm"
                />
                <button
                  type="submit"
                  disabled={mediaBusy}
                  className="rounded-lg bg-cyan-600 px-4 py-2 text-sm font-semibold text-white hover:bg-cyan-500 disabled:opacity-50"
                >
                  {mediaBusy ? 'Analyzing...' : 'Analyze Stream'}
                </button>
              </form>

              {mediaStatusMsg && (
                <div className="rounded-lg border border-cyan-500/30 bg-cyan-500/10 p-3 text-sm text-cyan-300">
                  {mediaStatusMsg}
                </div>
              )}

              {mediaAnalysis && (
                <div className="space-y-4 rounded-xl border border-neutral-800 bg-neutral-900 p-5">
                  <div className="flex items-center justify-between">
                    <div className="text-sm font-semibold">
                      Stream Type: <span className="text-cyan-400">{mediaAnalysis.kind}</span>
                    </div>
                    <span className="rounded-full bg-neutral-800 px-3 py-1 text-xs text-neutral-300">
                      DRM: {mediaAnalysis.protection.status}
                    </span>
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
                        className="mt-1 w-full rounded-lg border border-neutral-700 bg-neutral-950 px-3 py-2 text-sm"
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
                        className="mt-1 w-full rounded-lg border border-neutral-700 bg-neutral-950 px-3 py-2 text-sm"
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

                  <div className="flex items-end gap-3">
                    <div className="min-w-0 flex-1">
                      <label className="text-xs text-neutral-400">Output Filename</label>
                      <input
                        type="text"
                        value={mediaFilename}
                        onChange={(e) => setMediaFilename(e.target.value)}
                        className="mt-1 w-full rounded-lg border border-neutral-700 bg-neutral-950 px-3 py-2 text-sm"
                      />
                    </div>
                    <button
                      onClick={handleDownloadMedia}
                      disabled={
                        mediaBusy ||
                        mediaAnalysis.protection.status === 'drm_protected_media' ||
                        mediaAnalysis.protection.status === 'encrypted_media'
                      }
                      className="rounded-lg bg-emerald-600 px-5 py-2 text-sm font-semibold text-white hover:bg-emerald-500 disabled:opacity-40"
                    >
                      Download Stream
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
                    {privateMode ? '🕵' : tabs.length}
                  </button>
                  <div
                    className={`flex min-w-0 flex-1 items-center gap-1.5 rounded-lg px-2.5 py-1 focus-within:ring-1 focus-within:ring-emerald-500 ${
                      resolvedTheme === 'light' ? 'bg-slate-100' : 'bg-neutral-950'
                    }`}
                  >
                    <span
                      className={`shrink-0 text-xs ${
                        browserUrl.startsWith('https://')
                          ? 'text-emerald-400'
                          : browserUrl.startsWith('http://')
                            ? 'text-amber-400'
                            : 'text-neutral-500'
                      }`}
                      title={browserUrl.startsWith('https://') ? 'Secure (HTTPS)' : 'Address'}
                    >
                      {browserUrl.startsWith('https://') ? '🔒' : '🌐'}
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
                  </div>
                  <button
                    type="submit"
                    disabled={scanning}
                    className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-neutral-700 bg-neutral-950 text-sm text-neutral-200 hover:bg-neutral-800"
                    title={scanning ? 'Loading...' : 'Go / Reload'}
                  >
                    {scanning ? '✕' : '↻'}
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
                    <span>⬇</span>
                    <span>{scannedLinks.length}</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => setShowBrowserMenu((v) => !v)}
                    className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-neutral-700 bg-neutral-950 text-sm text-neutral-300 hover:bg-neutral-800"
                    title="Browser Menu"
                  >
                    ⋮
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
                      if (e.key === 'Enter' && findQuery.trim()) {
                        (window as unknown as { find?: (q: string) => boolean }).find?.(findQuery.trim());
                      }
                    }}
                    placeholder="Find in page..."
                    className="min-w-0 flex-1 bg-transparent text-neutral-100 outline-none"
                  />
                  <button
                    type="button"
                    onClick={() => {
                      if (findQuery.trim()) {
                        const found = (window as unknown as { find?: (q: string) => boolean }).find?.(findQuery.trim());
                        if (!found) {
                          showToast('Embedded WebView content is isolated — open in external browser for full-page Find');
                        }
                      }
                    }}
                    className="rounded bg-emerald-600 px-2 py-0.5 text-[11px] font-semibold text-white"
                  >
                    Find
                  </button>
                  <button
                    type="button"
                    onClick={() => setShowFindInPage(false)}
                    className="text-neutral-400 hover:text-neutral-100"
                  >
                    ✕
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
                          ×
                        </button>
                      </div>
                    );
                  })}
                </div>
              )}

              {/* Right-Side Slide-Over Browser Drawer (⋮) */}
              {showBrowserMenu && (
                <div className="fixed inset-0 z-50 flex justify-end bg-black/60 backdrop-blur-sm">
                  <div
                    className={`flex h-full w-80 max-w-[88vw] flex-col border-l p-4 shadow-2xl overflow-y-auto text-xs ${
                      resolvedTheme === 'light'
                        ? 'border-slate-200 bg-white text-slate-900'
                        : 'border-neutral-800 bg-neutral-900 text-neutral-100'
                    }`}
                  >
                    <div className="mb-3 flex items-center justify-between border-b border-neutral-800/40 pb-2.5">
                      <span
                        className={`text-sm font-bold ${
                          resolvedTheme === 'light' ? 'text-slate-900' : 'text-neutral-100'
                        }`}
                      >
                        Browser Menu
                      </span>
                      <button
                        type="button"
                        onClick={() => setShowBrowserMenu(false)}
                        className="rounded-lg px-2 py-1 text-neutral-400 hover:bg-neutral-800 hover:text-neutral-100"
                      >
                        ✕
                      </button>
                    </div>

                    {/* Quick-action icon row */}
                    <div className="mb-3 grid grid-cols-6 gap-1 rounded-xl border border-neutral-800 bg-neutral-950 p-1.5 text-center">
                      <button
                        type="button"
                        onClick={() => { isTauri && invoke('browser_control', { action: 'back' }).catch(() => {}); setShowBrowserMenu(false); }}
                        className="rounded-lg py-1.5 text-sm hover:bg-neutral-800"
                        title="Back"
                      >←</button>
                      <button
                        type="button"
                        onClick={() => { isTauri && invoke('browser_control', { action: 'forward' }).catch(() => {}); setShowBrowserMenu(false); }}
                        className="rounded-lg py-1.5 text-sm hover:bg-neutral-800"
                        title="Forward"
                      >→</button>
                      <button
                        type="button"
                        onClick={() => {
                          if (browserUrl) {
                            setBookmarks((prev) => prev.includes(browserUrl) ? prev : [...prev, browserUrl]);
                            if (isTauri) invoke('add_bookmark', { url: browserUrl, title: formatTabTitle(browserUrl) }).catch(() => {});
                            showToast('Bookmarked');
                          }
                          setShowBrowserMenu(false);
                        }}
                        className="rounded-lg py-1.5 text-sm text-amber-400 hover:bg-neutral-800"
                        title="Bookmark"
                      >★</button>
                      <button
                        type="button"
                        onClick={() => { if (browserUrl) navigateBrowser(browserUrl); setShowBrowserMenu(false); }}
                        className="rounded-lg py-1.5 text-sm hover:bg-neutral-800"
                        title="Reload"
                      >↻</button>
                      <button
                        type="button"
                        onClick={() => { setShowBrowserMenu(false); setView('settings'); }}
                        className="rounded-lg py-1.5 text-sm hover:bg-neutral-800"
                        title="Settings"
                      >⚙</button>
                      <button
                        type="button"
                        onClick={() => { setShowBrowserMenu(false); setShowCapturedDrawer(true); }}
                        className="rounded-lg py-1.5 text-sm text-emerald-400 hover:bg-neutral-800"
                        title="Captured Files"
                      >⬇</button>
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
                        className="flex w-full items-center justify-between rounded-lg border border-neutral-800 bg-neutral-950 px-3 py-2 hover:bg-neutral-800"
                      >
                        <span>+ New Tab</span>
                        <span className="text-neutral-500">{tabs.length}</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          setPrivateMode((v) => !v);
                          showToast(!privateMode ? 'Private Incognito ON' : 'Private Incognito OFF');
                        }}
                        className={`flex w-full items-center justify-between rounded-lg border px-3 py-2 ${
                          privateMode ? 'border-amber-500/40 bg-amber-500/15 text-amber-300' : 'border-neutral-800 bg-neutral-950 text-neutral-300'
                        }`}
                      >
                        <span>🕵 Private / Incognito</span>
                        <span>{privateMode ? 'ON' : 'OFF'}</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          setBrowseResult(null);
                          setBrowserPaneActive(false);
                          if (isTauri) invoke('browser_control', { action: 'close' }).catch(() => {});
                          setShowBrowserMenu(false);
                          showToast(`Bookmarks (${bookmarks.length})`);
                        }}
                        className="flex w-full items-center justify-between rounded-lg border border-neutral-800 bg-neutral-950 px-3 py-2 hover:bg-neutral-800"
                      >
                        <span>★ Bookmarks</span>
                        <span className="text-neutral-500">{bookmarks.length}</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          setBrowseResult(null);
                          setBrowserPaneActive(false);
                          if (isTauri) invoke('browser_control', { action: 'close' }).catch(() => {});
                          setShowBrowserMenu(false);
                          showToast(`History (${history.length})`);
                        }}
                        className="flex w-full items-center justify-between rounded-lg border border-neutral-800 bg-neutral-950 px-3 py-2 hover:bg-neutral-800"
                      >
                        <span>🕒 History</span>
                        <span className="text-neutral-500">{history.length}</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => { setShowBrowserMenu(false); setView('transfers'); }}
                        className="flex w-full items-center justify-between rounded-lg border border-neutral-800 bg-neutral-950 px-3 py-2 hover:bg-neutral-800"
                      >
                        <span>← Return to ADM Transfers</span>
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
                            } catch (e) { setErrorMsg(String(e)); }
                          }
                        }}
                        className={`flex w-full items-center justify-between rounded-lg border px-3 py-2 font-medium ${
                          shieldsEnabled ? 'border-emerald-500/40 bg-emerald-500/15 text-emerald-300' : 'border-neutral-800 bg-neutral-950 text-neutral-400'
                        }`}
                      >
                        <span>🛡 Block Ads</span>
                        <span>{shieldsEnabled ? `ON (${shieldsBlocked})` : 'OFF'}</span>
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
                                showToast(`Toggled Shields on ${host}`);
                              }
                            } catch {}
                          }}
                          className="flex w-full items-center justify-between rounded-lg border border-neutral-800 bg-neutral-950 px-3 py-2 text-neutral-300 hover:bg-neutral-800"
                        >
                          <span>Allow ads on this site</span>
                        </button>
                      )}
                      <button
                        type="button"
                        onClick={() => { setShowFiltersModal(true); setShowBrowserMenu(false); }}
                        className="flex w-full items-center justify-between rounded-lg border border-purple-500/30 bg-purple-500/10 px-3 py-2 text-purple-300 hover:bg-purple-500/20"
                      >
                        <span>Hosts &amp; Custom Filters</span>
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
                          <label key={key} className="flex cursor-pointer items-center justify-between rounded-lg border border-neutral-800 bg-neutral-950 px-2.5 py-1.5">
                            <span>{label}</span>
                            <input
                              type="checkbox"
                              checked={captureEnabledTypes[key]}
                              onChange={(e) => {
                                const next = { ...captureEnabledTypes, [key]: e.target.checked };
                                setCaptureEnabledTypes(next);
                                try { localStorage.setItem('adm_capture_types', JSON.stringify(next)); } catch {}
                              }}
                              className="accent-emerald-500"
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
                            invoke('browser_control', { action: next ? 'desktop_on' : 'desktop_off' }).catch(() => {});
                          }
                          showToast(next ? 'Desktop site UA enabled' : 'Mobile site UA enabled');
                        }}
                        className={`flex w-full items-center justify-between rounded-lg border px-3 py-2 ${
                          desktopSite ? 'border-emerald-500/40 bg-emerald-500/15 text-emerald-300' : 'border-neutral-800 bg-neutral-950 text-neutral-300'
                        }`}
                      >
                        <span>🖥 Desktop Site</span>
                        <span>{desktopSite ? 'ON' : 'OFF'}</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => { setShowFindInPage(true); setShowBrowserMenu(false); }}
                        className="flex w-full items-center justify-between rounded-lg border border-neutral-800 bg-neutral-950 px-3 py-2 hover:bg-neutral-800"
                      >
                        <span>🔍 Find in page</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          const target = browserUrl.trim() || 'https://www.google.com';
                          if (navigator.share) {
                            navigator.share({ title: formatTabTitle(target), url: target }).catch(() => {});
                          } else {
                            navigator.clipboard?.writeText(target).catch(() => {});
                            showToast('Page URL copied');
                          }
                          setShowBrowserMenu(false);
                        }}
                        className="flex w-full items-center justify-between rounded-lg border border-neutral-800 bg-neutral-950 px-3 py-2 hover:bg-neutral-800"
                      >
                        <span>📤 Share page URL</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          const target = browserUrl.trim() || 'https://www.google.com';
                          if (isTauri) invoke('open_external_url', { url: target }).catch((err) => setErrorMsg(String(err)));
                          setShowBrowserMenu(false);
                        }}
                        className="flex w-full items-center justify-between rounded-lg border border-cyan-500/30 bg-cyan-500/10 px-3 py-2 text-cyan-300 hover:bg-cyan-500/20"
                      >
                        <span>↗ Open in external browser</span>
                      </button>
                      <div className="grid grid-cols-2 gap-1.5">
                        <button
                          type="button"
                          onClick={() => {
                            showToast('Cookies are isolated inside the native WebView session');
                            setShowBrowserMenu(false);
                          }}
                          className="rounded-lg border border-neutral-800 bg-neutral-950 px-2 py-1.5 text-[11px] text-neutral-300 hover:bg-neutral-800"
                        >
                          Export Cookies
                        </button>
                        <button
                          type="button"
                          onClick={() => {
                            showToast('Use Request Headers in Add Download or external browser for custom cookies');
                            setShowBrowserMenu(false);
                          }}
                          className="rounded-lg border border-neutral-800 bg-neutral-950 px-2 py-1.5 text-[11px] text-neutral-300 hover:bg-neutral-800"
                        >
                          Import Cookies
                        </button>
                      </div>
                    </div>

                    {/* Session */}
                    <div className="mt-auto space-y-1.5 border-t border-neutral-800 pt-3">
                      <button
                        type="button"
                        onClick={() => { setShowBrowserMenu(false); setView('transfers'); showToast('Tabs remembered'); }}
                        className="w-full rounded-lg border border-neutral-700 bg-neutral-800 py-2 font-medium text-neutral-200 hover:bg-neutral-700"
                      >
                        Remember tabs &amp; Return to ADM
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          const id = `tab-${Date.now()}`;
                          setTabs([{ id, title: 'Start', url: '' }]);
                          setActiveTabId(id);
                          setBrowserUrl('');
                          setBrowseResult(null);
                          setBrowserPaneActive(false);
                          if (isTauri) invoke('browser_control', { action: 'close' }).catch(() => {});
                          setShowBrowserMenu(false);
                          setView('transfers');
                        }}
                        className="w-full rounded-lg border border-rose-500/30 bg-rose-500/10 py-2 font-medium text-rose-300 hover:bg-rose-500/20"
                      >
                        Close all tabs &amp; Exit Browser
                      </button>
                    </div>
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
                          >✕</button>
                        )}
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {/* ⬇ Smart Capture Picker Drawer (Categorized, Recommended Video, Subtitle Languages) */}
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
                              if (picked.length === 1) {
                                await openAddSheetFromCapture(picked[0]).catch((err) => setErrorMsg(String(err)));
                              } else {
                                for (const item of picked) {
                                  await invoke('download_captured_item', {
                                    url: item.url,
                                    filename: item.filename || null,
                                    kind: item.kind,
                                    headers: item.headers || {},
                                  }).catch(() => {});
                                }
                                setSelectedCapturedUrls([]);
                                setShowCapturedDrawer(false);
                                setView('transfers');
                                await refreshDownloads();
                                showToast(`Queued ${picked.length} items`);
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
                            onClick={() => {
                              setScannedLinks([]);
                              setSelectedCapturedUrls([]);
                              if (isTauri) invoke('clear_captured_media').catch(() => {});
                            }}
                            className="text-neutral-400 hover:text-neutral-200"
                          >
                            Clear All
                          </button>
                        )}
                      </div>
                    </div>

                    {/* Category Tabs */}
                    <div className="mb-2.5 flex gap-1 overflow-x-auto pb-1 text-[11px]">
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
                          const subLang = l.kind === 'subtitle' ? inferLangLabel(l.url, l.filename || '') : null;
                          const displayName =
                            ['hls', 'dash'].includes(l.kind) && !/\.(mp4|mkv)$/i.test(l.filename || '')
                              ? `${(l.filename || 'stream').replace(/\.(m3u8|mpd)$/i, '')}.mp4`
                              : l.filename || l.url;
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
                                  {l.quality && (
                                    <span className="rounded bg-purple-500/15 px-1.5 py-0.5 font-semibold text-purple-300">
                                      {l.quality}
                                    </span>
                                  )}
                                  {subLang && (
                                    <span className="rounded bg-amber-500/15 px-1.5 py-0.5 font-semibold text-amber-300">
                                      {subLang}
                                    </span>
                                  )}
                                  {l.sizeBytes ? <span>{formatBytes(l.sizeBytes)}</span> : null}
                                  {l.host && <span className="truncate">{l.host}</span>}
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
                                  onClick={() => {
                                    navigator.clipboard?.writeText(l.url).catch(() => {});
                                    showToast('Link copied');
                                  }}
                                  className="rounded border border-neutral-800 px-1.5 py-1 text-[10px] text-neutral-400 hover:text-neutral-200"
                                  title="Copy Link"
                                >
                                  Copy
                                </button>
                                <button
                                  type="button"
                                  onClick={() => {
                                    void openAddSheetFromCapture(l).catch((err) => setErrorMsg(String(err)));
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
                  className="flex flex-1 flex-col items-center justify-center rounded-xl border border-neutral-800 bg-neutral-900/50 px-4 py-8 overflow-y-auto"
                >
                  <div className="mb-5 text-3xl font-bold tracking-tight text-neutral-100">
                    Search &amp; Grab
                  </div>
                  <form
                    onSubmit={handleBrowserNavigate}
                    className="flex w-full max-w-md items-center gap-2 rounded-full border border-neutral-700 bg-neutral-950 px-4 py-2 shadow-lg"
                  >
                    <span className="text-neutral-400">🔍</span>
                    <input
                      type="text"
                      value={browserUrl}
                      onChange={(e) => setBrowserUrl(e.target.value)}
                      placeholder="Keywords, URL, or magnet:?..."
                      className="min-w-0 flex-1 bg-transparent text-sm text-neutral-100 outline-none"
                    />
                    <button
                      type="submit"
                      disabled={scanning}
                      className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-emerald-600 text-sm font-bold text-white hover:bg-emerald-500"
                    >
                      {scanning ? '…' : '→'}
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
                        className="rounded-lg border border-neutral-800 bg-neutral-900 px-3 py-1.5 text-neutral-300 hover:border-emerald-500/40 hover:text-white"
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                  {bookmarks.length > 0 && (
                    <div className="mt-6 w-full max-w-md">
                      <div className="mb-1.5 text-[10px] font-bold tracking-wider text-neutral-500 uppercase">
                        Bookmarks
                      </div>
                      <div className="flex flex-wrap gap-1.5 text-[11px]">
                        {bookmarks.slice(0, 8).map((bm) => (
                          <div
                            key={bm}
                            className="flex max-w-[200px] items-center gap-1 rounded-md border border-neutral-800 bg-neutral-950 px-2 py-1 text-neutral-300 hover:border-emerald-500/40"
                          >
                            <button
                              type="button"
                              onClick={() => navigateBrowser(bm)}
                              className="min-w-0 flex-1 truncate text-left"
                            >
                              ★ {bm.replace(/^https?:\/\//, '')}
                            </button>
                            <button
                              type="button"
                              onClick={() => {
                                setBookmarks((prev) => prev.filter((x) => x !== bm));
                                if (isTauri) invoke('remove_bookmark', { url: bm }).catch(() => {});
                              }}
                              className="shrink-0 text-neutral-500 hover:text-rose-400"
                              title="Delete Bookmark"
                            >
                              ×
                            </button>
                          </div>
                        ))}
                      </div>
                    </div>
                  )}
                  {history.length > 0 && (
                    <div className="mt-4 w-full max-w-md">
                      <div className="mb-1.5 flex items-center justify-between text-[10px] font-bold tracking-wider text-neutral-500 uppercase">
                        <span>Recent History</span>
                        <button
                          type="button"
                          onClick={() => {
                            setHistory([]);
                            if (isTauri) invoke('clear_history').catch(() => {});
                          }}
                          className="text-neutral-400 hover:text-neutral-200"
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
                            className="max-w-[180px] truncate rounded-md border border-neutral-800 bg-neutral-950 px-2.5 py-1 text-neutral-400 hover:text-neutral-200"
                          >
                            {h.replace(/^https?:\/\//, '')}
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
                      No links found on this page. Check the ⬇ {scannedLinks.length} button above for captured media.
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
            <div className="max-w-2xl space-y-4 rounded-xl border border-neutral-800 bg-neutral-900 p-6">
              <div>
                <label className="text-xs text-neutral-400">Default Download Folder</label>
                <div className="mt-1 flex gap-2">
                  <input
                    type="text"
                    value={settings.defaultDestination}
                    onChange={(e) => {
                      setSettings({ ...settings, defaultDestination: e.target.value });
                      setDestError(null);
                    }}
                    placeholder={isAndroid ? 'e.g. /storage/emulated/0/Download/ADM' : 'e.g. C:\\Users\\...\\Downloads'}
                    className="flex-1 rounded-lg border border-neutral-700 bg-neutral-950 px-3 py-2 text-sm"
                  />
                  <button
                    type="button"
                    onClick={() => setFolderPickerOpen(true)}
                    className="rounded-lg border border-neutral-700 bg-neutral-800 px-3 py-2 text-sm text-neutral-300 hover:bg-neutral-700"
                  >
                    Browse
                  </button>
                </div>
                {destError && (
                  <p className="mt-1 text-xs text-red-400">{destError}</p>
                )}
                {isAndroid && (
                  <p className="mt-1 text-xs text-neutral-500">
                    Examples: <code className="text-emerald-400">/storage/emulated/0/Download/ADM</code>,{' '}
                    <code className="text-emerald-400">/storage/emulated/0/Download</code>
                  </p>
                )}
              </div>
              <div className="grid grid-cols-2 gap-4">
                <div>
                  <label className="text-xs text-neutral-400">Max Concurrent Downloads (1–10)</label>
                  <input
                    type="number"
                    min={1}
                    max={10}
                    value={settings.maxConcurrentDownloads}
                    onChange={(e) =>
                      setSettings({ ...settings, maxConcurrentDownloads: Number(e.target.value) })
                    }
                    className="mt-1 w-full rounded-lg border border-neutral-700 bg-neutral-950 px-3 py-2 text-sm"
                  />
                </div>
                <div>
                  <label className="text-xs text-neutral-400">Default Connections (Segments)</label>
                  <input
                    type="number"
                    min={1}
                    max={32}
                    value={settings.defaultConnections}
                    onChange={(e) =>
                      setSettings({ ...settings, defaultConnections: Number(e.target.value) })
                    }
                    className="mt-1 w-full rounded-lg border border-neutral-700 bg-neutral-950 px-3 py-2 text-sm"
                  />
                </div>
              </div>
              <div>
                <label className="text-xs text-neutral-400">Global Speed Limit (Bytes/sec, 0 = unlimited)</label>
                <input
                  type="number"
                  min={0}
                  value={settings.globalSpeedLimitBps}
                  onChange={(e) =>
                    setSettings({ ...settings, globalSpeedLimitBps: Number(e.target.value) })
                  }
                  className="mt-1 w-full rounded-lg border border-neutral-700 bg-neutral-950 px-3 py-2 text-sm"
                />
              </div>
              <div>
                <label className="text-xs text-neutral-400">HTTP/SOCKS5 Proxy URL (optional)</label>
                <input
                  type="text"
                  value={settings.proxyUrl || ''}
                  onChange={(e) => setSettings({ ...settings, proxyUrl: e.target.value })}
                  placeholder="http://127.0.0.1:8080"
                  className="mt-1 w-full rounded-lg border border-neutral-700 bg-neutral-950 px-3 py-2 text-sm"
                />
              </div>
              <div>
                <label className="text-xs text-neutral-400">Appearance (Theme)</label>
                <div className="mt-1.5 flex gap-2">
                  {(
                    [
                      ['system', '🌓 System'],
                      ['dark', '🌙 Dark'],
                      ['light', '☀ Light'],
                    ] as const
                  ).map(([mode, label]) => (
                    <button
                      key={mode}
                      type="button"
                      onClick={() => setThemeMode(mode)}
                      className={`rounded-lg border px-3 py-1.5 text-xs font-medium transition-colors ${
                        themeMode === mode
                          ? 'border-emerald-500 bg-emerald-600 text-white'
                          : 'border-neutral-700 bg-neutral-950 text-neutral-300 hover:bg-neutral-800'
                      }`}
                    >
                      {label}
                    </button>
                  ))}
                </div>
              </div>
              <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-4 space-y-3">
                <div className="text-xs font-semibold text-neutral-200">
                  Background Engine &amp; Notifications
                </div>
                <label className="flex cursor-pointer items-center justify-between gap-3 text-xs text-neutral-300">
                  <div>
                    <div className="font-medium text-neutral-200">Background Downloads</div>
                    <div className="text-[11px] text-neutral-500">
                      Keep active downloads &amp; torrents running when switching apps
                    </div>
                  </div>
                  <input
                    type="checkbox"
                    checked={settings.backgroundDownloadsEnabled ?? true}
                    onChange={(e) =>
                      setSettings({
                        ...settings,
                        backgroundDownloadsEnabled: e.target.checked,
                      })
                    }
                    className="h-4 w-4 accent-emerald-500"
                  />
                </label>
                <label className="flex cursor-pointer items-center justify-between gap-3 text-xs text-neutral-300">
                  <div>
                    <div className="font-medium text-neutral-200">Live Progress Notification</div>
                    <div className="text-[11px] text-neutral-500">
                      Show ongoing progress &amp; speed in the status bar while downloading
                    </div>
                  </div>
                  <input
                    type="checkbox"
                    checked={settings.liveProgressNotifications ?? true}
                    onChange={(e) =>
                      setSettings({
                        ...settings,
                        liveProgressNotifications: e.target.checked,
                      })
                    }
                    className="h-4 w-4 accent-emerald-500"
                  />
                </label>
                <label className="flex cursor-pointer items-center justify-between gap-3 text-xs text-neutral-300">
                  <div>
                    <div className="font-medium text-neutral-200">Completion Notifications</div>
                    <div className="text-[11px] text-neutral-500">
                      Notify when a download or torrent finishes
                    </div>
                  </div>
                  <input
                    type="checkbox"
                    checked={settings.completionNotifications ?? true}
                    onChange={(e) =>
                      setSettings({
                        ...settings,
                        completionNotifications: e.target.checked,
                      })
                    }
                    className="h-4 w-4 accent-emerald-500"
                  />
                </label>
                <label className="flex cursor-pointer items-center justify-between gap-3 text-xs text-neutral-300">
                  <div>
                    <div className="font-medium text-neutral-200">Wi-Fi Only Downloads</div>
                    <div className="text-[11px] text-neutral-500">
                      Pause/queue HTTP &amp; media downloads on cellular data
                    </div>
                  </div>
                  <input
                    type="checkbox"
                    checked={settings.wifiOnly ?? false}
                    onChange={(e) =>
                      setSettings({
                        ...settings,
                        wifiOnly: e.target.checked,
                      })
                    }
                    className="h-4 w-4 accent-emerald-500"
                  />
                </label>
              </div>
              <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-4 space-y-3">
                <div className="text-xs font-semibold text-neutral-200">
                  Speed Preset (Parallel Chunks &amp; Segments)
                </div>
                <div className="grid grid-cols-3 gap-2">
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
                      onClick={() => {
                        const nextSettings = {
                          ...settings,
                          speedPreset: preset,
                          defaultConnections: conns,
                        };
                        setSettings(nextSettings);
                        if (isTauri) {
                          invoke('save_settings', { settings: nextSettings }).catch(() => {});
                        }
                        showToast(`Speed preset: ${label}`);
                      }}
                      className={`rounded-lg border px-3 py-2 text-xs font-medium transition-colors ${
                        (settings.speedPreset ?? 'balanced') === preset
                          ? 'border-emerald-500 bg-emerald-600 text-white'
                          : 'border-neutral-700 bg-neutral-950 text-neutral-300 hover:bg-neutral-800'
                      }`}
                    >
                      {label} ({conns})
                    </button>
                  ))}
                </div>
              </div>
              <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-4 space-y-2.5">
                <div className="flex items-center justify-between">
                  <div className="text-xs font-semibold text-neutral-200">
                    Storage &amp; Cache Manager
                  </div>
                  <button
                    type="button"
                    onClick={refreshStorageStats}
                    className="rounded border border-neutral-700 px-2 py-1 text-[11px] text-neutral-300 hover:bg-neutral-800"
                  >
                    Refresh
                  </button>
                </div>
                {storageStats ? (
                  <div className="grid grid-cols-3 gap-2 text-[11px] tabular-nums">
                    <div className="rounded-lg bg-neutral-900 p-2">
                      <div className="text-neutral-500">Device Free</div>
                      <div className="font-semibold text-emerald-400">
                        {storageStats.totalBytes > 0
                          ? `${formatBytes(storageStats.freeBytes)} / ${formatBytes(storageStats.totalBytes)}`
                          : 'N/A'}
                      </div>
                    </div>
                    <div className="rounded-lg bg-neutral-900 p-2">
                      <div className="text-neutral-500">ADM Folder</div>
                      <div className="font-semibold text-neutral-200">
                        {formatBytes(storageStats.admBytes)}
                      </div>
                    </div>
                    <div className="rounded-lg bg-neutral-900 p-2">
                      <div className="text-neutral-500">Temp .part</div>
                      <div className="font-semibold text-amber-300">
                        {storageStats.tempFilesCount} ({formatBytes(storageStats.tempBytes)})
                      </div>
                    </div>
                  </div>
                ) : (
                  <div className="text-[11px] text-neutral-500">
                    Click Refresh to inspect ADM folder &amp; temp `.part` usage.
                  </div>
                )}
                <button
                  type="button"
                  onClick={handleCleanTempFiles}
                  className="rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-1.5 text-xs font-medium text-amber-300 hover:bg-amber-500/20"
                >
                  Clean temp / failed .part files
                </button>
              </div>

              {/* Data Usage Tracker */}
              <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-4 space-y-2.5">
                <div className="flex items-center justify-between">
                  <div className="text-xs font-semibold text-neutral-200">Data Usage (Wi-Fi vs Cellular)</div>
                  <div className="flex gap-1.5">
                    <button
                      type="button"
                      onClick={() => {
                        if (isTauri) invoke<typeof dataUsage>('get_data_usage').then(setDataUsage).catch(() => {});
                      }}
                      className="rounded border border-neutral-700 px-2 py-1 text-[11px] text-neutral-300 hover:bg-neutral-800"
                    >
                      Refresh
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        if (isTauri) invoke<typeof dataUsage>('reset_data_usage').then(setDataUsage).catch(() => {});
                      }}
                      className="rounded border border-neutral-700 px-2 py-1 text-[11px] text-neutral-400 hover:bg-neutral-800"
                    >
                      Reset
                    </button>
                  </div>
                </div>
                {dataUsage ? (
                  <div className="grid grid-cols-2 gap-2 text-[11px] tabular-nums">
                    <div className="rounded-lg bg-neutral-900 p-2">
                      <div className="text-neutral-500">Wi-Fi (Today / Month)</div>
                      <div className="font-semibold text-emerald-400">
                        {formatBytes(dataUsage.wifiBytesToday)} / {formatBytes(dataUsage.wifiBytesMonth)}
                      </div>
                    </div>
                    <div className="rounded-lg bg-neutral-900 p-2">
                      <div className="text-neutral-500">Cellular (Today / Month)</div>
                      <div className="font-semibold text-amber-300">
                        {formatBytes(dataUsage.cellularBytesToday)} / {formatBytes(dataUsage.cellularBytesMonth)}
                      </div>
                    </div>
                  </div>
                ) : (
                  <div className="text-[11px] text-neutral-500">Click Refresh to view Wi-Fi vs Cellular usage.</div>
                )}
              </div>

              {/* Phone <-> PC Handoff */}
              <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-4 space-y-2.5">
                <div className="flex items-center justify-between">
                  <div>
                    <div className="text-xs font-semibold text-neutral-200">Phone ↔ PC Handoff</div>
                    <div className="text-[11px] text-neutral-500">
                      Send downloads from phone to your PC on the same Wi-Fi (off by default).
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={async () => {
                      if (!isTauri) return;
                      const next = !(handoffStatus?.enabled ?? false);
                      try {
                        const res = await invoke<typeof handoffStatus>('set_handoff_enabled', { enabled: next });
                        setHandoffStatus(res);
                        showToast(next ? 'PC Handoff receiver enabled' : 'PC Handoff receiver stopped');
                      } catch (err) {
                        setErrorMsg(String(err));
                      }
                    }}
                    className={`rounded-lg border px-3 py-1.5 text-xs font-semibold ${
                      handoffStatus?.enabled
                        ? 'border-emerald-500/40 bg-emerald-500/20 text-emerald-300'
                        : 'border-neutral-700 bg-neutral-900 text-neutral-300'
                    }`}
                  >
                    {handoffStatus?.enabled ? 'Receiver: ON' : 'Enable Receiver'}
                  </button>
                </div>
                {handoffStatus?.enabled && (
                  <div className="rounded-lg border border-emerald-500/25 bg-neutral-900 p-2.5 text-[11px] text-neutral-300">
                    <div>
                      IP: <span className="font-mono text-emerald-300">{handoffStatus.localIps[0] || '0.0.0.0'}:{handoffStatus.port}</span>
                    </div>
                    <div>
                      Pairing Token: <span className="font-mono text-emerald-300">{handoffStatus.token}</span>
                    </div>
                  </div>
                )}
                <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                  <input
                    type="text"
                    value={pcTargetHost}
                    onChange={(e) => {
                      setPcTargetHost(e.target.value);
                      try { localStorage.setItem('adm_pc_handoff_target', e.target.value); } catch {}
                    }}
                    placeholder="Paired PC IP:47832"
                    className="rounded-lg border border-neutral-700 bg-neutral-950 px-3 py-1.5 text-xs text-neutral-100"
                  />
                  <input
                    type="text"
                    value={pcTargetToken}
                    onChange={(e) => {
                      setPcTargetToken(e.target.value);
                      try { localStorage.setItem('adm_pc_handoff_token', e.target.value); } catch {}
                    }}
                    placeholder="PC Pairing Token"
                    className="rounded-lg border border-neutral-700 bg-neutral-950 px-3 py-1.5 text-xs text-neutral-100"
                  />
                </div>
              </div>

              {/* About Card */}
              <div
                className={`rounded-xl border p-4 space-y-2 ${
                  resolvedTheme === 'light'
                    ? 'border-slate-200 bg-slate-50 text-slate-900'
                    : 'border-neutral-800 bg-neutral-950/60'
                }`}
              >
                <div className="flex items-center justify-between">
                  <div>
                    <div
                      className={`text-xs font-semibold ${
                        resolvedTheme === 'light' ? 'text-slate-900' : 'text-neutral-200'
                      }`}
                    >
                      About Advanced DM
                    </div>
                    <div className="text-[11px] text-neutral-400">
                      v0.1.0 • {isAndroid ? 'Android' : 'Desktop'} • HTTP Range + HLS/DASH + librqbit 9.1.0
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={() => {
                      const diag = [
                        `App: Advanced DM v0.1.0 (${isAndroid ? 'Android' : 'Desktop'})`,
                        `Destination: ${settings.defaultDestination}`,
                        `Speed Preset: ${settings.speedPreset ?? 'balanced'} (${settings.defaultConnections} conns)`,
                        `Wi-Fi Only: ${settings.wifiOnly ? 'true' : 'false'}`,
                        `Shields: ${shieldsEnabled ? 'ON' : 'OFF'} (blocked=${shieldsBlocked})`,
                        `Storage Free: ${storageStats ? formatBytes(storageStats.freeBytes) : 'unknown'}`,
                      ].join('\n');
                      navigator.clipboard?.writeText(diag).catch(() => {});
                      showToast('Diagnostics copied');
                    }}
                    className="rounded-lg border border-neutral-700 bg-neutral-900 px-2.5 py-1 text-[11px] font-medium text-neutral-300 hover:bg-neutral-800"
                  >
                    Copy diagnostics
                  </button>
                </div>
                <div className="truncate text-[10px] text-neutral-500">
                  Storage: {settings.defaultDestination}
                </div>
              </div>
              <div className="flex items-center gap-3 pt-2">
                <button
                  onClick={handleSaveSettings}
                  className="rounded-lg bg-emerald-600 px-4 py-2 text-sm font-semibold text-white hover:bg-emerald-500"
                >
                  Save Settings
                </button>
                <button
                  type="button"
                  onClick={() =>
                    setSettings({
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
                    })
                  }
                  className="rounded-lg border border-neutral-700 bg-neutral-950 px-4 py-2 text-sm text-neutral-300 hover:bg-neutral-800"
                >
                  Reset Defaults
                </button>
                {savedNotice && <span className="text-sm text-emerald-400">Saved!</span>}
              </div>
            </div>
          )}
          
          {/* Folder Picker Modal */}
          {folderPickerOpen && (
            <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4">
              <div className="flex max-h-[85vh] w-full max-w-lg flex-col rounded-xl border border-neutral-800 bg-neutral-900 p-4 shadow-2xl">
                <div className="mb-2 flex items-center justify-between gap-2">
                  <div className="min-w-0">
                    <div className="text-sm font-semibold text-neutral-100">Select Download Folder</div>
                    <div className="truncate text-[11px] text-neutral-500">
                      Choose where downloaded files are saved
                    </div>
                  </div>
                  <button
                    onClick={() => setFolderPickerOpen(false)}
                    className="rounded border border-neutral-700 px-2 py-1 text-xs text-neutral-300 hover:bg-neutral-800"
                  >
                    Close
                  </button>
                </div>
                <div className="overflow-y-auto max-h-[60vh] space-y-1">
                  {isAndroid &&
                    [
                      ['/storage/emulated/0/Download/ADM', 'ADM (Public Downloads)'],
                      ['/storage/emulated/0/Download', 'Download'],
                      ['/storage/emulated/0/Movies', 'Movies'],
                      ['/storage/emulated/0/Music', 'Music'],
                      ['/storage/emulated/0/Documents', 'Documents'],
                    ].map(([path, label]) => (
                      <button
                        key={path}
                        type="button"
                        onClick={() => {
                          setSettings({ ...settings, defaultDestination: path });
                          setFolderPickerOpen(false);
                        }}
                        className="w-full text-left rounded-lg border border-neutral-700 bg-neutral-950 px-3 py-2 text-sm text-neutral-300 hover:bg-neutral-800 hover:border-emerald-500/50"
                      >
                        <div className="font-medium">{label}</div>
                        <div className="text-[10px] text-neutral-500">{path}</div>
                      </button>
                    ))}
                  <div className="mt-3 pt-3 border-t border-neutral-800">
                    <div className="text-xs font-semibold text-neutral-400 mb-2">Or type a custom path:</div>
                    <input
                      type="text"
                      value={settings.defaultDestination}
                      onChange={(e) => {
                        setSettings({ ...settings, defaultDestination: e.target.value });
                        setDestError(null);
                      }}
                      className="w-full rounded-lg border border-neutral-700 bg-neutral-950 px-3 py-2 text-sm"
                    />
                  </div>
                </div>
              </div>
            </div>
          )}
          
        </div>
      )}

      {/* Mobile Bottom Navigation Bar */}
      <nav className="flex shrink-0 items-center justify-around border-t border-neutral-800 bg-neutral-900/95 px-1 py-2 pb-[max(env(safe-area-inset-bottom),0.65rem)] md:hidden">
        {([
          ['transfers', 'Transfers'],
          ['media', 'Media'],
          ['browser', 'Browser'],
          ['settings', 'Settings'],
        ] as [WorkspaceView, string][]).map(([key, label]) => (
          <button
            key={key}
            onClick={() => setView(key)}
            className={`rounded-lg px-3 py-1.5 text-xs font-medium transition-colors ${
              view === key
                ? 'bg-emerald-600 text-white'
                : 'text-neutral-400 hover:text-neutral-100'
            }`}
          >
            {label}
          </button>
        ))}
      </nav>

      {/* Bottom Status Bar (Desktop) */}
      <footer className="hidden shrink-0 items-center justify-between border-t border-neutral-800 bg-neutral-900/95 px-3 py-1 text-[11px] text-neutral-400 md:flex">
        <div className="flex items-center gap-4">
          <span>Transfers: {counts.all}</span>
          <span>Active: {counts.downloading}</span>
          <span>Torrents: {counts.torrent}</span>
          <span>Shields Blocked: {shieldsBlocked}</span>
        </div>
        <div className="font-semibold text-emerald-400">
          ↓ {formatBytes(totalSpeed)}/s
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
                ×
              </button>
            </div>
            <div className="mb-1.5 text-[10px] font-bold tracking-wider text-neutral-500 uppercase">
              Types
            </div>
            <div className="flex flex-col gap-1">
              {(
                [
                  ['Everything', 'all', 'all', '▦'],
                  ['Torrents', 'all', 'torrent', '🧲'],
                  ['Videos', 'video', 'all', '🎬'],
                  ['Music / Audio', 'audio', 'all', '🎵'],
                  ['Compressed', 'archives', 'all', '📦'],
                  ['Documents', 'documents', 'all', '📄'],
                  ['Others', 'other', 'all', '📁'],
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
                {customDest.trim() || settings.defaultDestination}
              </div>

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

      <AddDownloadModal
        open={!!addSheetData}
        data={addSheetData}
        isAndroid={isAndroid}
        storageStats={storageStats}
        onClose={() => setAddSheetData(null)}
        onSubmit={async (payload) => {
          try {
            await invoke('queue_download_from_sheet', {
              params: {
                url: payload.url,
                filename: payload.filename,
                destination: payload.destination,
                start_immediately: payload.startImmediately,
                wifi_only: payload.wifiOnly,
                source_page: payload.sourcePage ?? null,
                headers: payload.headers ?? null,
                media_type: payload.mediaType ?? null,
                duration_secs: payload.durationSecs ?? null,
                resolution: payload.resolution ?? null,
                parts_total: payload.partsTotal ?? null,
                can_resume: payload.canResume ?? null,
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
            setErrorMsg(String(err));
            throw err;
          }
        }}
        onCopy={(t) => {
          navigator.clipboard?.writeText(t).catch(() => {});
          showToast('Copied to clipboard');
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
        onCopy={(t) => {
          navigator.clipboard?.writeText(t).catch(() => {});
          showToast('Copied to clipboard');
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
        <div className="fixed bottom-20 left-1/2 z-[60] -translate-x-1/2 rounded-full border border-emerald-500/40 bg-neutral-900/95 px-4 py-1.5 text-xs font-medium text-emerald-300 shadow-lg backdrop-blur">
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
                    ×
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
