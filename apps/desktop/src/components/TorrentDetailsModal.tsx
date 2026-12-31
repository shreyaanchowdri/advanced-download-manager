import { useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { TorrentDetails } from '../../../../packages/shared-types';

type InspectorTab = 'details' | 'status' | 'files' | 'trackers';

interface TorrentDetailsModalProps {
  details: TorrentDetails | null;
  loading: boolean;
  onClose: () => void;
  onRefresh: () => Promise<void> | void;
  onError: (msg: string) => void;
  formatBytes: (bytes: number) => string;
  formatEta: (seconds?: number) => string;
  statusBadgeClass: (status: string) => string;
  isLight?: boolean;
}

function formatElapsed(seconds?: number): string {
  const total = Math.max(0, Math.floor(seconds ?? 0));
  if (total < 60) return `${total}s`;
  const m = Math.floor(total / 60);
  const s = total % 60;
  if (m < 60) return `${m}m ${s}s`;
  const h = Math.floor(m / 60);
  return `${h}h ${m % 60}m`;
}

function getTrackerScheme(url: string): string {
  const idx = url.indexOf('://');
  if (idx <= 0) return 'TRACKER';
  return url.slice(0, idx).toUpperCase();
}

function schemeBadgeClass(scheme: string): string {
  switch (scheme) {
    case 'UDP':
      return 'bg-purple-500/15 text-purple-300 border-purple-500/30';
    case 'HTTPS':
      return 'bg-emerald-500/15 text-emerald-300 border-emerald-500/30';
    case 'HTTP':
      return 'bg-cyan-500/15 text-cyan-300 border-cyan-500/30';
    default:
      return 'bg-neutral-700/40 text-neutral-300 border-neutral-700';
  }
}

export function TorrentDetailsModal({
  details,
  loading,
  onClose,
  onRefresh,
  onError,
  formatBytes,
  formatEta,
  statusBadgeClass,
  isLight = false,
}: TorrentDetailsModalProps) {
  const [tab, setTab] = useState<InspectorTab>('details');
  const [copiedField, setCopiedField] = useState<'hash' | 'magnet' | null>(null);
  const [selectedSet, setSelectedSet] = useState<Set<number>>(new Set());
  const [selectionDirty, setSelectionDirty] = useState(false);
  const [savingFiles, setSavingFiles] = useState(false);

  const torrentId = details?.id ?? null;
  const fileCount = details?.files.length ?? 0;

  // Reset local state when switching to a different torrent
  useEffect(() => {
    setTab('details');
    setCopiedField(null);
    setSelectionDirty(false);
  }, [torrentId]);

  // Sync file checkboxes from backend unless the user is actively editing them
  useEffect(() => {
    if (!details || selectionDirty) return;
    setSelectedSet(
      new Set(details.files.filter((f) => f.included).map((f) => f.index))
    );
  }, [details, fileCount, selectionDirty]);

  const magnetLink = useMemo(() => {
    if (!details) return '';
    if (details.source && details.source.startsWith('magnet:?')) {
      return details.source;
    }
    if (details.infoHash) {
      return `magnet:?xt=urn:btih:${details.infoHash}`;
    }
    return '';
  }, [details]);

  if (!details && !loading) return null;

  const copyText = async (text: string, field: 'hash' | 'magnet') => {
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      setCopiedField(field);
      window.setTimeout(() => setCopiedField(null), 1800);
    } catch (e) {
      onError(String(e));
    }
  };

  const pct = details ? Math.max(0, Math.min(100, details.percentage)) : 0;
  const etaSeconds =
    details &&
    details.speedBytesPerSecond > 0 &&
    details.totalBytes > details.downloadedBytes
      ? Math.round(
          (details.totalBytes - details.downloadedBytes) /
            details.speedBytesPerSecond
        )
      : null;

  const showShareRatio =
    !!details && details.uploadedBytes > 0 && details.downloadedBytes > 0;
  const shareRatio = showShareRatio
    ? (details!.uploadedBytes / details!.downloadedBytes).toFixed(2)
    : null;

  const handleApplyFiles = async () => {
    if (!details) return;
    setSavingFiles(true);
    try {
      await invoke('set_torrent_selected_files', {
        id: details.id,
        indices: Array.from(selectedSet),
      });
      setSelectionDirty(false);
      await onRefresh();
    } catch (e) {
      onError(String(e));
    } finally {
      setSavingFiles(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-end justify-center bg-black/75 backdrop-blur-sm md:items-center md:p-4"
      onClick={onClose}
    >
      <div
        className={`flex max-h-[88vh] w-full flex-col rounded-t-2xl border shadow-2xl md:max-w-2xl md:rounded-2xl ${
          isLight
            ? 'border-slate-200 bg-white text-slate-900'
            : 'border-neutral-800 bg-neutral-900 text-neutral-100'
        }`}
        onClick={(e) => e.stopPropagation()}
      >
        {/* Drag handle on mobile */}
        <div className="flex justify-center pt-2.5 md:hidden">
          <div className="h-1 w-10 rounded-full bg-neutral-700" />
        </div>

        {/* Header */}
        <div className="flex items-start justify-between gap-3 border-b border-neutral-800 px-4 py-3">
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-2">
              <span className="rounded bg-purple-500/15 px-1.5 py-0.5 text-[10px] font-semibold uppercase text-purple-300">
                Torrent Inspector
              </span>
              {details && (
                <span
                  className={`rounded border px-1.5 py-0.5 text-[10px] font-semibold uppercase ${statusBadgeClass(
                    details.status
                  )}`}
                >
                  {details.status}
                </span>
              )}
            </div>
            <h2 className={`mt-1.5 truncate text-sm font-semibold ${isLight ? 'text-slate-900' : 'text-neutral-100'}`}>
              {details ? details.name : 'Loading torrent details...'}
            </h2>
          </div>
          <button
            onClick={onClose}
            className="shrink-0 rounded-lg border border-neutral-700 px-2.5 py-1 text-xs text-neutral-300 hover:bg-neutral-800"
          >
            Close
          </button>
        </div>

        {/* Tabs */}
        <div className="flex gap-1 border-b border-neutral-800 px-4 pt-2">
          {(
            [
              ['details', 'Details'],
              ['status', 'Status'],
              ['files', `Files${details ? ` (${details.fileCount})` : ''}`],
              [
                'trackers',
                `Trackers${details ? ` (${details.trackers.length})` : ''}`,
              ],
            ] as [InspectorTab, string][]
          ).map(([key, label]) => (
            <button
              key={key}
              onClick={() => setTab(key)}
              className={`border-b-2 px-3 py-2 text-xs font-medium transition-colors ${
                tab === key
                  ? 'border-emerald-500 text-emerald-400'
                  : 'border-transparent text-neutral-400 hover:text-neutral-200'
              }`}
            >
              {label}
            </button>
          ))}
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto p-4 text-xs">
          {!details ? (
            <div className="py-12 text-center text-neutral-400">
              Loading live torrent details...
            </div>
          ) : (
            <>
              {details.error && (
                <div className="mb-3 rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-300 break-words">
                  {details.error}
                </div>
              )}

              {tab === 'details' && (
                <div className="space-y-3">
                  <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-3">
                    <div className="text-[10px] font-semibold uppercase tracking-wider text-neutral-500">
                      Full Name
                    </div>
                    <div className="mt-1 break-words text-xs font-medium text-neutral-100">
                      {details.name}
                    </div>
                  </div>

                  <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-3">
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-[10px] font-semibold uppercase tracking-wider text-neutral-500">
                        Info Hash
                      </span>
                      <div className="flex gap-1.5">
                        {details.infoHash && (
                          <button
                            onClick={() =>
                              copyText(details.infoHash, 'hash')
                            }
                            className="rounded border border-neutral-700 bg-neutral-900 px-2 py-0.5 text-[11px] font-medium text-neutral-200 hover:bg-neutral-800"
                          >
                            {copiedField === 'hash' ? 'Copied!' : 'Copy Hash'}
                          </button>
                        )}
                        {magnetLink && (
                          <button
                            onClick={() => copyText(magnetLink, 'magnet')}
                            className="rounded border border-purple-500/30 bg-purple-500/10 px-2 py-0.5 text-[11px] font-medium text-purple-300 hover:bg-purple-500/20"
                          >
                            {copiedField === 'magnet'
                              ? 'Copied!'
                              : 'Copy Magnet Link'}
                          </button>
                        )}
                      </div>
                    </div>
                    <div className="mt-1.5 break-all font-mono text-[11px] text-emerald-300/90">
                      {details.infoHash || 'Pending metadata...'}
                    </div>
                  </div>

                  <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-3">
                    <div className="text-[10px] font-semibold uppercase tracking-wider text-neutral-500">
                      Storage Path
                    </div>
                    <div className="mt-1 break-all font-mono text-[11px] text-neutral-300">
                      {details.outputFolder || 'Default download directory'}
                    </div>
                  </div>

                  <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-3">
                    <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-3">
                      <div className="text-[10px] font-semibold uppercase tracking-wider text-neutral-500">
                        Total Size
                      </div>
                      <div className="mt-1 text-sm font-semibold text-neutral-100">
                        {details.totalBytes > 0
                          ? formatBytes(details.totalBytes)
                          : 'Pending'}
                      </div>
                    </div>
                    <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-3">
                      <div className="text-[10px] font-semibold uppercase tracking-wider text-neutral-500">
                        File Count
                      </div>
                      <div className="mt-1 text-sm font-semibold text-neutral-100">
                        {details.fileCount}
                      </div>
                    </div>
                    <div className="col-span-2 rounded-xl border border-neutral-800 bg-neutral-950/60 p-3 sm:col-span-1">
                      <div className="text-[10px] font-semibold uppercase tracking-wider text-neutral-500">
                        Status
                      </div>
                      <div className="mt-1 text-sm font-semibold capitalize text-neutral-100">
                        {details.status}
                      </div>
                    </div>
                  </div>
                </div>
              )}

              {tab === 'status' && (
                <div className="space-y-3">
                  <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-3">
                    <div className="mb-1.5 flex items-center justify-between text-xs">
                      <span className="font-medium text-neutral-300">
                        Progress
                      </span>
                      <span className="font-semibold text-purple-300">
                        {pct.toFixed(1)}%
                      </span>
                    </div>
                    <div className="h-2 overflow-hidden rounded-full bg-neutral-800">
                      <div
                        className="h-full w-full origin-left bg-gradient-to-r from-purple-500 to-emerald-500 transition-transform"
                        style={{ transform: `scaleX(${pct / 100})` }}
                      />
                    </div>
                  </div>

                  <div className="grid grid-cols-2 gap-2.5">
                    <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-3">
                      <div className="text-[10px] uppercase tracking-wider text-neutral-500">
                        Download Speed
                      </div>
                      <div className="mt-1 text-sm font-semibold text-emerald-400">
                        {details.speedBytesPerSecond > 0
                          ? `${formatBytes(details.speedBytesPerSecond)}/s`
                          : '0 B/s'}
                      </div>
                    </div>
                    <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-3">
                      <div className="text-[10px] uppercase tracking-wider text-neutral-500">
                        Upload Speed
                      </div>
                      <div className="mt-1 text-sm font-semibold text-purple-300">
                        {details.uploadSpeedBytesPerSecond > 0
                          ? `${formatBytes(details.uploadSpeedBytesPerSecond)}/s`
                          : '0 B/s'}
                      </div>
                    </div>
                    <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-3">
                      <div className="text-[10px] uppercase tracking-wider text-neutral-500">
                        Downloaded / Total
                      </div>
                      <div className="mt-1 text-xs font-semibold text-neutral-100">
                        {formatBytes(details.downloadedBytes)} /{' '}
                        {details.totalBytes > 0
                          ? formatBytes(details.totalBytes)
                          : 'Unknown'}
                      </div>
                    </div>
                    <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-3">
                      <div className="text-[10px] uppercase tracking-wider text-neutral-500">
                        Uploaded Total
                      </div>
                      <div className="mt-1 text-xs font-semibold text-neutral-100">
                        {formatBytes(details.uploadedBytes)}
                      </div>
                    </div>
                    <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-3">
                      <div className="text-[10px] uppercase tracking-wider text-neutral-500">
                        Peers (Live / Seen)
                      </div>
                      <div className="mt-1 text-xs font-semibold text-neutral-100">
                        {details.peersLive} live · {details.peersSeen} seen
                      </div>
                    </div>
                    <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-3">
                      <div className="text-[10px] uppercase tracking-wider text-neutral-500">
                        Seeders
                      </div>
                      <div className="mt-1 text-xs font-semibold text-neutral-100">
                        {details.seeders ?? 0}
                      </div>
                    </div>
                    <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-3">
                      <div className="text-[10px] uppercase tracking-wider text-neutral-500">
                        Elapsed
                      </div>
                      <div className="mt-1 text-xs font-semibold text-neutral-100">
                        {formatElapsed(details.elapsedSeconds)}
                      </div>
                    </div>
                    <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-3">
                      <div className="text-[10px] uppercase tracking-wider text-neutral-500">
                        Metadata
                      </div>
                      <div className="mt-1 text-xs font-semibold text-neutral-100">
                        {(details.metadataBytesTotal ?? 0) > 0
                          ? `${formatBytes(details.metadataBytesReceived ?? 0)} / ${formatBytes(details.metadataBytesTotal ?? 0)}`
                          : 'Not received yet'}
                      </div>
                    </div>
                    <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-3">
                      <div className="text-[10px] uppercase tracking-wider text-neutral-500">
                        Connecting / Queued
                      </div>
                      <div className="mt-1 text-xs font-semibold text-neutral-100">
                        {details.peersConnecting} connecting ·{' '}
                        {details.peersQueued} queued
                      </div>
                    </div>
                    <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-3">
                      <div className="text-[10px] uppercase tracking-wider text-neutral-500">
                        ETA
                      </div>
                      <div className="mt-1 text-xs font-semibold text-neutral-100">
                        {details.finished ? 'Done' : formatEta(etaSeconds ?? undefined)}
                      </div>
                    </div>
                    {shareRatio !== null && (
                      <div className="rounded-xl border border-neutral-800 bg-neutral-950/60 p-3">
                        <div className="text-[10px] uppercase tracking-wider text-neutral-500">
                          Share Ratio
                        </div>
                        <div className="mt-1 text-xs font-semibold text-neutral-100">
                          {shareRatio}
                        </div>
                      </div>
                    )}
                  </div>
                </div>
              )}

              {tab === 'files' && (
                <div>
                  {details.files.length === 0 ? (
                    <div className="py-10 text-center text-neutral-500">
                      Metadata not ready yet. Files will appear once peers respond.
                    </div>
                  ) : (
                    <>
                      <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2">
                        <div className="flex gap-2">
                          <button
                            onClick={() => {
                              setSelectionDirty(true);
                              setSelectedSet(
                                new Set(details.files.map((f) => f.index))
                              );
                            }}
                            className="rounded border border-neutral-700 px-2.5 py-1 text-[11px] text-neutral-200 hover:bg-neutral-800"
                          >
                            Select All
                          </button>
                          <button
                            onClick={() => {
                              setSelectionDirty(true);
                              setSelectedSet(new Set());
                            }}
                            className="rounded border border-neutral-700 px-2.5 py-1 text-[11px] text-neutral-400 hover:bg-neutral-800"
                          >
                            Deselect All
                          </button>
                        </div>
                        <button
                          disabled={savingFiles}
                          onClick={handleApplyFiles}
                          className="rounded bg-emerald-600 px-3 py-1 text-[11px] font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
                        >
                          {savingFiles ? 'Applying...' : 'Apply Selection'}
                        </button>
                      </div>

                      <div className="space-y-1.5">
                        {details.files.map((f) => {
                          const checked = selectedSet.has(f.index);
                          const dl = f.downloadedBytes ?? 0;
                          const fPct =
                            f.length > 0
                              ? Math.min(100, (dl / f.length) * 100)
                              : 0;
                          return (
                            <label
                              key={f.index}
                              className="block cursor-pointer rounded-lg border border-neutral-800 bg-neutral-950/60 p-2.5 hover:bg-neutral-800/50"
                            >
                              <div className="flex items-start gap-2.5">
                                <input
                                  type="checkbox"
                                  checked={checked}
                                  onChange={(e) => {
                                    setSelectionDirty(true);
                                    const next = new Set(selectedSet);
                                    if (e.target.checked) {
                                      next.add(f.index);
                                    } else {
                                      next.delete(f.index);
                                    }
                                    setSelectedSet(next);
                                  }}
                                  className="mt-0.5 accent-emerald-500"
                                />
                                <div className="min-w-0 flex-1">
                                  <div className="break-words text-xs font-medium text-neutral-200">
                                    {f.name}
                                  </div>
                                  <div className="mt-1 flex items-center justify-between text-[10px] text-neutral-400">
                                    <span>
                                      {formatBytes(dl)} / {formatBytes(f.length)}
                                    </span>
                                    <span>{fPct.toFixed(0)}%</span>
                                  </div>
                                  <div className="mt-1 h-1 overflow-hidden rounded-full bg-neutral-800">
                                    <div
                                      className="h-full w-full origin-left bg-emerald-500"
                                      style={{
                                        transform: `scaleX(${fPct / 100})`,
                                      }}
                                    />
                                  </div>
                                </div>
                              </div>
                            </label>
                          );
                        })}
                      </div>
                    </>
                  )}
                </div>
              )}

              {tab === 'trackers' && (
                <div>
                  {details.trackers.length === 0 ? (
                    <div className="py-10 text-center text-neutral-500">
                      No trackers configured for this torrent yet.
                    </div>
                  ) : (
                    <div className="space-y-1.5">
                      {details.trackers.map((tr) => {
                        const scheme = getTrackerScheme(tr);
                        return (
                          <div
                            key={tr}
                            className="flex items-center gap-2.5 rounded-lg border border-neutral-800 bg-neutral-950/60 px-3 py-2"
                          >
                            <span
                              className={`shrink-0 rounded border px-1.5 py-0.5 text-[10px] font-semibold ${schemeBadgeClass(
                                scheme
                              )}`}
                            >
                              {scheme}
                            </span>
                            <span className="min-w-0 flex-1 break-all font-mono text-[11px] text-neutral-300">
                              {tr}
                            </span>
                          </div>
                        );
                      })}
                    </div>
                  )}
                </div>
              )}
            </>
          )}
        </div>
      </div>
    </div>
  );
}
