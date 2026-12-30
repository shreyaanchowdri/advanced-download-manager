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

  useEffect(() => {
    if (!data) return;
    const parsed = splitNameExt(data.filename || 'download.mp4');
    const finalExt =
      parsed.ext.toLowerCase() === '.m3u8' || parsed.ext.toLowerCase() === '.mpd'
        ? '.mp4'
        : parsed.ext || (data.mediaType === 'HLS' || data.mediaType === 'DASH' ? '.mp4' : '');
    setBaseName(parsed.base);
    setExt(finalExt);
    setUsePageTitle(false);
    setDestination(data.destination || '');
    setWifiOnly(false);
    const subMap: Record<string, boolean> = {};
    (data.subtitles || []).forEach((s, idx) => {
      subMap[s.url] = idx === 0;
    });
    setSelectedSubs(subMap);
    setSubmitting(false);
  }, [data]);

  if (!open || !data) return null;

  const toggleUsePageTitle = (checked: boolean) => {
    setUsePageTitle(checked);
    if (checked && data.pageTitle) {
      const clean = sanitizeBaseName(data.pageTitle);
      if (clean) setBaseName(clean);
    } else if (!checked) {
      const parsed = splitNameExt(data.filename || 'download.mp4');
      setBaseName(parsed.base);
    }
  };

  const finalFilename = `${sanitizeBaseName(baseName) || 'download'}${ext.startsWith('.') || ext === '' ? ext : '.' + ext}`;

  const presets: [string, string][] = isAndroid
    ? [
        ['/storage/emulated/0/Download/ADM/Videos', 'Videos'],
        ['/storage/emulated/0/Download/ADM', 'ADM'],
        ['/storage/emulated/0/Download', 'Download'],
      ]
    : [];

  const handleAction = async (startImmediately: boolean) => {
    if (submitting) return;
    setSubmitting(true);
    try {
      const chosenSubs = (data.subtitles || [])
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
        className={`w-full max-w-lg rounded-t-[20px] border p-4 pb-[max(1rem,env(safe-area-inset-bottom))] shadow-2xl sm:rounded-2xl sm:p-5 ${
          isLight
            ? 'border-slate-200 bg-white text-slate-900'
            : 'border-slate-800 bg-[#121821] text-slate-100'
        }`}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="mx-auto mb-3 h-1 w-10 rounded-full bg-slate-700 sm:hidden" />

        <div className="mb-3 flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <h3 className={`text-base font-semibold ${isLight ? 'text-slate-900' : 'text-white'}`}>Download file</h3>
            {data.mediaType && (
              <span className="rounded-full bg-emerald-500/15 px-2 py-0.5 text-[11px] font-semibold text-emerald-400">
                {data.mediaType}
              </span>
            )}
          </div>
          <span
            className={`rounded-full px-2 py-0.5 text-[11px] font-medium ${
              data.canResume === false
                ? 'bg-amber-500/15 text-amber-400'
                : 'bg-emerald-500/15 text-emerald-400'
            }`}
          >
            Resume: {data.canResume === false ? 'No' : 'Yes'}
          </span>
        </div>

        <div className="space-y-3 text-xs">
          <div>
            <label className="mb-1 block text-[11px] font-medium text-slate-400">
              File name & extension
            </label>
            <div className="flex gap-2">
              <input
                type="text"
                value={baseName}
                onChange={(e) => setBaseName(e.target.value)}
                className="min-w-0 flex-1 rounded-lg border border-slate-700/80 bg-[#0B0F14] px-3 py-2 text-sm text-white outline-none focus:border-emerald-500"
                placeholder="File name"
              />
              <input
                type="text"
                value={ext}
                onChange={(e) => setExt(e.target.value)}
                className="w-20 rounded-lg border border-slate-700/80 bg-[#0B0F14] px-2.5 py-2 text-sm text-emerald-400 outline-none focus:border-emerald-500"
                placeholder=".mp4"
              />
            </div>
            {data.pageTitle && (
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

          <div className="rounded-lg border border-slate-800 bg-[#0B0F14] p-2.5">
            <div className="flex items-center justify-between gap-2">
              <span className="truncate font-mono text-[11px] text-slate-400">{data.url}</span>
              <div className="flex shrink-0 items-center gap-1">
                <button
                  type="button"
                  onClick={() => onCopy(data.url)}
                  className="rounded px-2 py-1 text-[11px] text-slate-300 hover:bg-slate-800"
                  title="Copy URL"
                >
                  Copy
                </button>
                {onPreview && (
                  <button
                    type="button"
                    onClick={() => onPreview(data.url)}
                    className="rounded px-2 py-1 text-[11px] text-emerald-400 hover:bg-slate-800"
                    title="Preview / Play"
                  >
                    Play
                  </button>
                )}
                <button
                  type="button"
                  onClick={handleShare}
                  className="rounded px-2 py-1 text-[11px] text-slate-300 hover:bg-slate-800"
                  title="Share URL"
                >
                  Share
                </button>
              </div>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2 text-[11px] text-slate-300 tabular-nums">
            {data.estimatedSizeBytes ? (
              <span className="rounded bg-slate-800/80 px-2 py-1">
                Est. {formatBytes(data.estimatedSizeBytes)}
              </span>
            ) : null}
            {data.resolution ? (
              <span className="rounded bg-slate-800/80 px-2 py-1">{data.resolution}</span>
            ) : null}
            {data.durationSecs ? (
              <span className="rounded bg-slate-800/80 px-2 py-1">
                {formatDuration(data.durationSecs)}
              </span>
            ) : null}
            {data.partsTotal ? (
              <span className="rounded bg-slate-800/80 px-2 py-1">{data.partsTotal} parts</span>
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
            <input
              type="text"
              value={destination}
              onChange={(e) => setDestination(e.target.value)}
              className="w-full rounded-lg border border-slate-700/80 bg-[#0B0F14] px-3 py-2 text-xs text-slate-200 outline-none focus:border-emerald-500"
            />
            {presets.length > 0 && (
              <div className="mt-1.5 flex flex-wrap gap-1.5">
                {presets.map(([path, label]) => (
                  <button
                    key={path}
                    type="button"
                    onClick={() => setDestination(path)}
                    className={`rounded-md px-2 py-1 text-[11px] ${
                      destination === path
                        ? 'bg-emerald-500/20 text-emerald-300'
                        : 'bg-slate-800 text-slate-400 hover:text-slate-200'
                    }`}
                  >
                    {label}
                  </button>
                ))}
              </div>
            )}
          </div>

          {data.subtitles && data.subtitles.length > 0 && (
            <div className="rounded-lg border border-slate-800 bg-[#0B0F14] p-2.5">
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
                      <span className="shrink-0 rounded bg-slate-800 px-1.5 py-0.5 text-[10px] text-emerald-400">
                        {sub.langBadge}
                      </span>
                    )}
                  </label>
                ))}
              </div>
            </div>
          )}

          {(data.estimatedSizeBytes ?? 0) > 500 * 1024 * 1024 && !wifiOnly && (
            <div className="rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-[11px] text-amber-300">
              Large download ({formatBytes(data.estimatedSizeBytes)}). Enable &ldquo;Wi-Fi only&rdquo; to avoid high cellular data usage.
            </div>
          )}

          <label className="flex cursor-pointer items-center justify-between rounded-lg border border-slate-800 bg-[#0B0F14] px-3 py-2">
            <span className="text-xs text-slate-300">Download on Wi-Fi only</span>
            <input
              type="checkbox"
              checked={wifiOnly}
              onChange={(e) => setWifiOnly(e.target.checked)}
              className="h-4 w-4 accent-emerald-500"
            />
          </label>
        </div>

        <div className="mt-4 grid grid-cols-3 gap-2">
          <button
            type="button"
            onClick={() => handleAction(false)}
            disabled={submitting}
            className="min-h-[44px] rounded-xl border border-slate-700 bg-slate-800/80 text-xs font-semibold text-slate-200 transition hover:bg-slate-700 disabled:opacity-50"
          >
            ADD
          </button>
          <button
            type="button"
            onClick={onClose}
            className="min-h-[44px] rounded-xl border border-slate-800 bg-transparent text-xs font-semibold text-slate-400 transition hover:bg-slate-800"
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
                const cleanBase = sanitizeBaseName(baseName) || 'download';
                const cleanExt = ext.trim().replace(/^\./, '');
                const fullFilename = cleanExt ? `${cleanBase}.${cleanExt}` : cleanBase;
                await onSendToPc({
                  url: data.url,
                  filename: fullFilename,
                  headers: data.headers,
                });
              } catch (err) {
                alert(`Failed to send to paired PC: ${String(err)}`);
              } finally {
                setSubmitting(false);
              }
            }}
            className="mt-2 w-full min-h-[38px] rounded-xl border border-indigo-500/40 bg-indigo-500/10 text-[11px] font-semibold text-indigo-300 transition hover:bg-indigo-500/20 disabled:opacity-50"
          >
            {submitting ? 'Sending...' : 'Send to Paired PC'}
          </button>
        )}
      </div>
    </div>
  );
}
