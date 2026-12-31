import { useEffect, useState } from 'react';

export interface SheetSubtitleOption {
  url: string;
  filename: string;
  label: string;
  langBadge?: string;
  headers?: Record<string, string>;
}

export interface AddDownloadSheetData {
  url: string;
  filename: string;
  destination: string;
  sourcePage?: string;
  pageTitle?: string;
  headers?: Record<string, string>;
  mediaType?: string;
  estimatedSizeBytes?: number | null;
  partsTotal?: number | null;
  durationSecs?: number | null;
  resolution?: string | null;
  canResume?: boolean;
  subtitles?: SheetSubtitleOption[];
}

interface StorageStatsLike {
  freeBytes: number;
  totalBytes: number;
}

interface AddDownloadModalProps {
  open: boolean;
  data: AddDownloadSheetData | null;
  isAndroid: boolean;
  storageStats: StorageStatsLike | null;
  onClose: () => void;
  onPickFolder?: () => Promise<string | null>;
  onSubmit: (payload: {
    url: string;
    filename: string;
    destination: string;
    startImmediately: boolean;
    wifiOnly: boolean;
    sourcePage?: string;
    headers?: Record<string, string>;
    mediaType?: string;
    durationSecs?: number | null;
    resolution?: string | null;
    partsTotal?: number | null;
    canResume?: boolean;
    subtitles: { url: string; filename: string; headers?: Record<string, string> }[];
  }) => Promise<void>;
  onCopy: (text: string) => void;
  onPreview?: (url: string) => void;
  onSendToPc?: (payload: {
    url: string;
    filename: string;
    headers?: Record<string, string>;
  }) => Promise<void>;
  formatBytes: (b?: number | null) => string;
  isLight?: boolean;
}

function splitNameExt(fullName: string): { base: string; ext: string } {
  const dot = fullName.lastIndexOf('.');
  if (dot > 0 && dot < fullName.length - 1) {
    return { base: fullName.slice(0, dot), ext: fullName.slice(dot) };
  }
  return { base: fullName, ext: '' };
}

function sanitizeBaseName(raw: string): string {
  return raw
    .replace(/[\\/:*?"<>|]/g, '_')
    .replace(/\s+/g, ' ')
    .trim()
    .slice(0, 120);
}

function isMagnetUrl(url: string): boolean {
  return /^magnet:/i.test(url.trim());
}

function isTorrentUrl(url: string): boolean {
  const trimmed = url.trim();
  return isMagnetUrl(trimmed) || /\.torrent(\?|$)/i.test(trimmed);
}

// Clean display name for a torrent before librqbit has metadata: magnet `dn`
// parameter, or the `.torrent` file name from the URL path.
function deriveTorrentName(rawUrl: string, fallback?: string): string {
  const u = rawUrl.trim();
  if (isMagnetUrl(u)) {
    try {
      const qIndex = u.indexOf('?');
      if (qIndex >= 0) {
        const params = new URLSearchParams(u.slice(qIndex + 1));
        const dn = params.get('dn');
        if (dn && dn.trim()) {
          const clean = sanitizeBaseName(dn.trim());
          if (clean) return clean;
        }
      }
    } catch {
      // fall through to fallback
    }
    return 'Torrent Download';
  }
  try {
    const withoutQuery = u.split(/[?#]/)[0];
    const seg = withoutQuery.split('/').filter(Boolean).pop() || '';
    const decoded = decodeURIComponent(seg);
    const clean = sanitizeBaseName(decoded.replace(/\.torrent$/i, '').trim());
    if (clean) return clean;
  } catch {
    // fall through to fallback
  }
  const fb = sanitizeBaseName((fallback || '').replace(/\.torrent$/i, '').trim());
  return fb || 'Torrent Download';
}

function formatDuration(secs?: number | null): string {
  if (!secs || secs <= 0) return '';
  const total = Math.round(secs);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (h > 0) return `${h}h ${m}m ${s}s`;
  if (m > 0) return `${m}m ${s}s`;
  return `${s}s`;
}

export function AddDownloadModal({
  open,
  data,
  isAndroid,
  storageStats,
  onClose,
  onPickFolder,
  onSubmit,
  onCopy,
  onPreview,
  onSendToPc,
  formatBytes,
  isLight = false,
}: AddDownloadModalProps) {
  const [baseName, setBaseName] = useState('');
  const [ext, setExt] = useState('');
  const [usePageTitle, setUsePageTitle] = useState(false);
  const [destination, setDestination] = useState('');
  const [wifiOnly, setWifiOnly] = useState(false);
  const [selectedSubs, setSelectedSubs] = useState<Record<string, boolean>>({});
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!data) return;
    const torrent = isTorrentUrl(data.url);
    if (torrent) {
      setBaseName(deriveTorrentName(data.url, data.filename));
      setExt('');
    } else {
      const parsed = splitNameExt(data.filename || 'download.mp4');
      const finalExt =
        parsed.ext.toLowerCase() === '.m3u8' || parsed.ext.toLowerCase() === '.mpd'
          ? '.mp4'
          : parsed.ext || (data.mediaType === 'HLS' || data.mediaType === 'DASH' ? '.mp4' : '');
      setBaseName(parsed.base);
      setExt(finalExt);
    }
    // Auto-set usePageTitle when a page title is available and valid
    const isBareHostname = (s: string | undefined | null) => {
      if (!s || s.trim().length === 0) return false;
      const t = s.trim().toLowerCase();
      if (!t.includes('.') || t.includes('/')) return false;
      const afterHost = t.replace(/^([^:]+)(:\d+)?$/, '$1');
      return /^[a-z0-9][a-z0-9.-]*\.[a-z]{2,}$/.test(afterHost);
    };
    const pageTitleStr = data.pageTitle || '';
    const cleanAdmPageTitle = isBareHostname(pageTitleStr) ? '' : pageTitleStr;
    const resolvedPageTitle =
      cleanAdmPageTitle && cleanAdmPageTitle !== 'New Tab'
        ? cleanAdmPageTitle
        : pageTitleStr;
    // Strip site suffixes (.html, .htm) and trailing digits/angles
    const stripSiteSuffix = (title: string): string => {
      return title
        .replace(/\.html?$/i, '')
        .replace(/\d+$/, '')
        .replace(/[<>]/g, '')
        .trim();
    };
    const sanitizedTitle = stripSiteSuffix(resolvedPageTitle);
    // Only use page title if it's not a bare hostname, not empty, and has meaningful content
    if (sanitizedTitle && sanitizedTitle.length > 3 && !isBareHostname(pageTitleStr)) {
      setUsePageTitle(true);
      const clean = sanitizeBaseName(sanitizedTitle);
      if (clean) setBaseName(clean);
    } else {
      setUsePageTitle(false);
    }
    setDestination(data.destination || '');
    setWifiOnly(false);
    const subMap: Record<string, boolean> = {};
    (data.subtitles || []).forEach((s, idx) => {
      subMap[s.url] = idx === 0;
    });
    setSelectedSubs(subMap);
    setSubmitting(false);
    setError(null);
  }, [data]);

  useEffect(() => {
    if (!open) return;
    const onPicked = (e: Event) => {
      const detail = (e as CustomEvent<string>).detail;
      if (detail && detail.trim()) setDestination(detail.trim());
    };
    window.addEventListener('adm-folder-picked', onPicked);
    return () => window.removeEventListener('adm-folder-picked', onPicked);
  }, [open]);

  if (!open || !data) return null;

  const torrent = isTorrentUrl(data.url);
  const magnet = isMagnetUrl(data.url);

  const toggleUsePageTitle = (checked: boolean) => {
    setUsePageTitle(checked);
    if (checked && data.pageTitle) {
      const isBareHostname = (s: string) => {
        if (!s || s.trim().length === 0) return false;
        const t = s.trim().toLowerCase();
        if (!t.includes('.') || t.includes('/')) return false;
        const afterHost = t.replace(/^([^:]+)(:\d+)?$/, '$1');
        return /^[a-z0-9][a-z0-9.-]*\.[a-z]{2,}$/.test(afterHost);
      };
      const cleanAdmPageTitle = isBareHostname(data.pageTitle) ? '' : data.pageTitle;
      const resolvedPageTitle =
        cleanAdmPageTitle && cleanAdmPageTitle !== 'New Tab'
          ? cleanAdmPageTitle
          : data.pageTitle;
      const stripSiteSuffix = (title: string): string => {
        return title
          .replace(/\.html?$/i, '')
          .replace(/\d+$/, '')
          .replace(/[<>]/g, '')
          .trim();
      };
      const sanitizedTitle = stripSiteSuffix(resolvedPageTitle);
      if (sanitizedTitle && sanitizedTitle.length > 3 && !isBareHostname(resolvedPageTitle)) {
        const clean = sanitizeBaseName(sanitizedTitle);
        if (clean) setBaseName(clean);
      }
    } else if (!checked) {
      if (torrent) {
        setBaseName(deriveTorrentName(data.url, data.filename));
      } else {
        const parsed = splitNameExt(data.filename || 'download.mp4');
        setBaseName(parsed.base);
      }
    }
  };

  const cleanBase = sanitizeBaseName(baseName) || (torrent ? 'Torrent Download' : 'download');
  const finalFilename = torrent
    ? cleanBase
    : `${cleanBase}${ext.startsWith('.') || ext === '' ? ext : '.' + ext}`;

  const handlePickLocation = async () => {
    if (!onPickFolder) return;
    try {
      const picked = await onPickFolder();
      if (picked && picked.trim()) setDestination(picked.trim());
    } catch (err) {
      setError(String(err));
    }
  };

  const handleAction = async (startImmediately: boolean) => {
    if (submitting) return;
    setError(null);
    setSubmitting(true);
    try {
      const chosenSubs = torrent
        ? []
        : (data.subtitles || [])
            .filter((s) => selectedSubs[s.url])
            .map((s) => {
              const subExt = splitNameExt(s.filename).ext || '.srt';
              const langSuffix = s.langBadge ? `.${s.langBadge.toLowerCase().slice(0, 3)}` : '';
              const pairedName = `${sanitizeBaseName(baseName) || 'video'}${langSuffix}${subExt}`;
              return { url: s.url, filename: pairedName, headers: s.headers };
            });
      await onSubmit({
        url: data.url,
        filename: finalFilename,
        destination,
        startImmediately,
        wifiOnly,
        sourcePage: data.sourcePage,
        headers: data.headers,
        mediaType: data.mediaType,
        durationSecs: data.durationSecs,
        resolution: data.resolution,
        partsTotal: data.partsTotal,
        canResume: data.canResume ?? true,
        subtitles: chosenSubs,
      });
      onClose();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setError(msg && msg.trim() ? msg : torrent ? 'Failed to add torrent' : 'Failed to add download');
    } finally {
      setSubmitting(false);
    }
  };

  const handleShare = async () => {
    try {
      if (navigator.share) {
        await navigator.share({ title: finalFilename, url: data.url });
        return;
      }
    } catch {
      // fallback to copy
    }
    onCopy(data.url);
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-end justify-center bg-black/70 backdrop-blur-sm sm:items-center sm:p-4"
      onClick={onClose}
    >
      <div
        className={`w-full max-w-lg rounded-t-[20px] border p-4 shadow-2xl sm:rounded-2xl sm:p-5 ${
          isLight
            ? 'border-slate-200 bg-white text-slate-900'
            : 'border-[#1E292B] bg-[#12181A] text-neutral-100'
        }`}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="mx-auto mb-3 h-1 w-10 rounded-full bg-[#1E292B] sm:hidden" />

        <div className="mb-3 flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <h3 className={`text-base font-semibold ${isLight ? 'text-slate-900' : 'text-white'}`}>
              {torrent ? 'Add torrent' : 'Download file'}
            </h3>
            {torrent ? (
              <span className="rounded-full bg-emerald-500/15 px-2 py-0.5 text-[11px] font-semibold text-emerald-400">
                {magnet ? 'MAGNET' : 'TORRENT'}
              </span>
            ) : data.mediaType ? (
              <span className="rounded-full bg-emerald-500/15 px-2 py-0.5 text-[11px] font-semibold text-emerald-400">
                {data.mediaType}
              </span>
            ) : null}
          </div>
          {!torrent && (
            <span
              className={`rounded-full px-2 py-0.5 text-[11px] font-medium ${
                data.canResume === false
                  ? 'bg-amber-500/15 text-amber-400'
                  : 'bg-emerald-500/15 text-emerald-400'
              }`}
            >
              Resume: {data.canResume === false ? 'No' : 'Yes'}
            </span>
          )}
        </div>

        <div className="space-y-3 text-xs">
          <div>
            <label className="mb-1 block text-[11px] font-medium text-slate-400">
              {torrent ? 'Torrent name' : 'File name & extension'}
            </label>
            {torrent ? (
              <input
                type="text"
                value={baseName}
                onChange={(e) => setBaseName(e.target.value)}
                className="w-full rounded-lg border border-[#1E292B] bg-[#0B0F10] px-3 py-2 text-sm text-neutral-100 outline-none focus:border-emerald-500/70"
                placeholder="Torrent name"
              />
            ) : (
              <div className="flex gap-2">
                <input
                  type="text"
                  value={baseName}
                  onChange={(e) => setBaseName(e.target.value)}
                  className="min-w-0 flex-1 rounded-lg border border-[#1E292B] bg-[#0B0F10] px-3 py-2 text-sm text-neutral-100 outline-none focus:border-emerald-500/70"
                  placeholder="File name"
                />
                <input
                  type="text"
                  value={ext}
                  onChange={(e) => setExt(e.target.value)}
                  className="w-20 rounded-lg border border-[#1E292B] bg-[#0B0F10] px-2.5 py-2 text-sm text-emerald-400 outline-none focus:border-emerald-500/70"
                  placeholder=".mp4"
                />
              </div>
            )}
            {!torrent && data.pageTitle && (
              <label className="mt-1.5 flex cursor-pointer items-center gap-2 text-[11px] text-slate-300">
                <input
                  type="checkbox"
                  checked={usePageTitle}
                  onChange={(e) => toggleUsePageTitle(e.target.checked)}
                  className="h-3.5 w-3.5 accent-emerald-500"
                />
                Use webpage title as file name
              </label>
            )}
          </div>

          <div className="rounded-lg border border-[#1E292B] bg-[#0B0F10] p-2.5">
            <div className="flex items-center justify-between gap-2">
              <span className="truncate font-mono text-[11px] text-slate-400">{data.url}</span>
              <div className="flex shrink-0 items-center gap-1">
                <button
                  type="button"
                  onClick={() => onCopy(data.url)}
                  className="rounded px-2 py-1 text-[11px] text-slate-300 hover:bg-[#1E292B]"
                  title="Copy URL"
                >
                  Copy
                </button>
                {onPreview && !torrent && (
                  <button
                    type="button"
                    onClick={() => onPreview(data.url)}
                    className="rounded px-2 py-1 text-[11px] text-emerald-400 hover:bg-[#1E292B]"
                    title="Preview / Play"
                  >
                    Play
                  </button>
                )}
                <button
                  type="button"
                  onClick={handleShare}
                  className="rounded px-2 py-1 text-[11px] text-slate-300 hover:bg-[#1E292B]"
                  title="Share URL"
                >
                  Share
                </button>
              </div>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2 text-[11px] text-slate-300 tabular-nums">
            {!torrent && data.estimatedSizeBytes ? (
              <span className="rounded bg-[#1E292B] px-2 py-1">
                Est. {formatBytes(data.estimatedSizeBytes)}
              </span>
            ) : null}
            {!torrent && data.resolution ? (
              <span className="rounded bg-[#1E292B] px-2 py-1">{data.resolution}</span>
            ) : null}
            {!torrent && data.durationSecs ? (
              <span className="rounded bg-[#1E292B] px-2 py-1">
                {formatDuration(data.durationSecs)}
              </span>
            ) : null}
            {!torrent && data.partsTotal ? (
              <span className="rounded bg-[#1E292B] px-2 py-1">{data.partsTotal} parts</span>
            ) : null}
            {storageStats && storageStats.totalBytes > 0 ? (
              <span className="ml-auto text-slate-400">
                Free {formatBytes(storageStats.freeBytes)} / {formatBytes(storageStats.totalBytes)}
              </span>
            ) : null}
          </div>

          <div>
            <label className="mb-1 block text-[11px] font-medium text-slate-400">
              Save to folder
            </label>
            <div className="flex gap-2">
              <input
                type="text"
                value={destination}
                onChange={(e) => setDestination(e.target.value)}
                className="min-w-0 flex-1 rounded-lg border border-[#1E292B] bg-[#0B0F10] px-3 py-2 text-xs text-slate-200 outline-none focus:border-emerald-500/70"
              />
              {onPickFolder && (
                <button
                  type="button"
                  onClick={() => void handlePickLocation()}
                  className="flex min-h-[36px] shrink-0 items-center gap-1 rounded-lg border border-[#1E292B] bg-[#1E292B]/60 px-2.5 py-2 text-[11px] font-medium text-slate-200 hover:bg-[#1E292B] active:scale-95"
                >
                  Select Location
                </button>
              )}
            </div>
          </div>

          {!torrent && data.subtitles && data.subtitles.length > 0 && (
            <div className="rounded-lg border border-[#1E292B] bg-[#0B0F10] p-2.5">
              <div className="mb-1.5 text-[11px] font-medium text-slate-300">
                Also download subtitle
              </div>
              <div className="max-h-24 space-y-1 overflow-y-auto">
                {data.subtitles.map((sub) => (
                  <label
                    key={sub.url}
                    className="flex cursor-pointer items-center justify-between gap-2 text-[11px] text-slate-300"
                  >
                    <span className="flex items-center gap-2 truncate">
                      <input
                        type="checkbox"
                        checked={!!selectedSubs[sub.url]}
                        onChange={(e) =>
                          setSelectedSubs((prev) => ({ ...prev, [sub.url]: e.target.checked }))
                        }
                        className="h-3.5 w-3.5 accent-emerald-500"
                      />
                      <span className="truncate">{sub.label}</span>
                    </span>
                    {sub.langBadge && (
                      <span className="shrink-0 rounded bg-[#1E292B] px-1.5 py-0.5 text-[10px] text-emerald-400">
                        {sub.langBadge}
                      </span>
                    )}
                  </label>
                ))}
              </div>
            </div>
          )}

          {!torrent && (data.estimatedSizeBytes ?? 0) > 500 * 1024 * 1024 && !wifiOnly && (
            <div className="rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-[11px] text-amber-300">
              Large download ({formatBytes(data.estimatedSizeBytes)}). Enable &ldquo;Wi-Fi only&rdquo; to avoid high cellular data usage.
            </div>
          )}

          <label className="flex cursor-pointer items-center justify-between rounded-lg border border-[#1E292B] bg-[#0B0F10] px-3 py-2">
            <span className="text-xs text-slate-300">
              {torrent ? 'Add torrent over Wi-Fi only' : 'Download on Wi-Fi only'}
            </span>
            <input
              type="checkbox"
              checked={wifiOnly}
              onChange={(e) => setWifiOnly(e.target.checked)}
              className="h-4 w-4 accent-emerald-500"
            />
          </label>

          {error && (
            <div
              role="alert"
              className="rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-[11px] text-rose-300 break-words"
            >
              {error}
            </div>
          )}
        </div>

        <div
          className="mt-4 grid grid-cols-3 gap-2"
          style={{ paddingBottom: 'env(safe-area-inset-bottom)' }}
        >
          <button
            type="button"
            onClick={() => handleAction(false)}
            disabled={submitting}
            className="min-h-[44px] rounded-xl border border-slate-700 bg-[#1E292B] text-xs font-semibold text-slate-200 transition hover:bg-[#1E292B] disabled:opacity-50"
          >
            {submitting ? 'ADDING...' : 'ADD'}
          </button>
          <button
            type="button"
            onClick={onClose}
            className="min-h-[44px] rounded-xl border border-[#1E292B] bg-transparent text-xs font-semibold text-slate-400 transition hover:bg-[#1E292B]"
          >
            CANCEL
          </button>
          <button
            type="button"
            onClick={() => handleAction(true)}
            disabled={submitting}
            className="min-h-[44px] rounded-xl bg-emerald-500 text-xs font-semibold text-slate-950 transition hover:bg-emerald-400 disabled:opacity-50"
          >
            {submitting ? 'STARTING...' : 'START'}
          </button>
        </div>

        {onSendToPc && (
          <button
            type="button"
            disabled={submitting}
            onClick={async () => {
              if (submitting) return;
              setSubmitting(true);
              try {
                const cleanExt = ext.trim().replace(/^\./, '');
                const fullFilename = torrent
                  ? cleanBase
                  : cleanExt
                    ? `${cleanBase}.${cleanExt}`
                    : cleanBase;
                await onSendToPc({
                  url: data.url,
                  filename: fullFilename,
                  headers: data.headers,
                });
              } catch (err) {
                setError(`Failed to send to paired PC: ${String(err)}`);
              } finally {
                setSubmitting(false);
              }
            }}
            className="mt-2 w-full min-h-[38px] rounded-xl border border-sky-500/30 bg-sky-500/10 text-[11px] font-semibold text-sky-300 transition hover:bg-sky-500/20 disabled:opacity-50"
          >
            {submitting ? 'Sending...' : 'Send to Paired PC'}
          </button>
        )}
      </div>
    </div>
  );
}
