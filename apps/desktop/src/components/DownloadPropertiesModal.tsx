import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { DownloadProgress } from '../../../../packages/shared-types';

interface FileChecksums {
  md5: string;
  sha256: string;
  sizeBytes: number;
}

interface DownloadPropertiesModalProps {
  item: DownloadProgress | null;
  onClose: () => void;
  onCopy: (text: string) => void;
  onOpenFile: (item: DownloadProgress) => void;
  onToggleWifiOnly: (id: string, wifiOnly: boolean) => void;
  formatBytes: (b?: number) => string;
  isLight?: boolean;
}

function formatDuration(secs?: number): string {
  if (!secs || secs <= 0) return '-';
  const total = Math.round(secs);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (h > 0) return `${h}h ${m}m ${s}s`;
  if (m > 0) return `${m}m ${s}s`;
  return `${s}s`;
}

export function DownloadPropertiesModal({
  item,
  onClose,
  onCopy,
  onOpenFile,
  onToggleWifiOnly,
  formatBytes,
  isLight = false,
}: DownloadPropertiesModalProps) {
  const [checksums, setChecksums] = useState<FileChecksums | null>(null);
  const [hashing, setHashing] = useState(false);
  const [hashErr, setHashErr] = useState<string | null>(null);

  useEffect(() => {
    setChecksums(null);
    setHashErr(null);
    setHashing(false);
  }, [item?.id]);

  if (!item) return null;

  const computeChecksums = async () => {
    const targetId = item.id;
    const targetPath = item.destination;
    setHashing(true);
    setHashErr(null);
    try {
      const res = await invoke<FileChecksums>('compute_file_checksums', {
        path: targetPath,
      });
      if (item.id === targetId && item.destination === targetPath) {
        setChecksums(res);
      }
    } catch (e) {
      if (item.id === targetId) {
        setHashErr(String(e));
      }
    } finally {
      if (item.id === targetId) {
        setHashing(false);
      }
    }
  };

  const addedLabel = item.dateAdded
    ? new Date(Number(item.dateAdded) * 1000).toLocaleString()
    : '-';

  return (
    <div
      className="fixed inset-0 z-50 flex items-end justify-center bg-black/70 backdrop-blur-sm sm:items-center sm:p-4"
      onClick={onClose}
    >
      <div
        className={`max-h-[88vh] w-full max-w-lg overflow-y-auto rounded-t-2xl border p-4 pb-[max(1rem,env(safe-area-inset-bottom))] shadow-2xl sm:rounded-2xl sm:p-5 ${
          isLight
            ? 'border-slate-200 bg-white text-slate-900'
            : 'border-[#1E292B] bg-[#12181A] text-neutral-100'
        }`}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="mx-auto mb-3 h-1 w-10 rounded-full bg-[#1E292B] sm:hidden" />

        <div className="mb-3 flex items-start justify-between gap-3">
          <div className="min-w-0">
            <h3 className={`break-words text-sm font-semibold ${isLight ? 'text-slate-900' : 'text-white'}`}>{item.filename}</h3>
            <div className="mt-1 flex flex-wrap items-center gap-1.5 text-[11px]">
              <span className="rounded-full bg-emerald-500/15 px-2 py-0.5 font-semibold text-emerald-400">
                {item.mediaType || item.category.toUpperCase()}
              </span>
              <span className="rounded-full bg-[#1E292B] px-2 py-0.5 text-slate-300">
                {item.status === 'failed' && item.error ? `${item.error.slice(0, 30)}${item.error.length > 30 ? '…' : ''}` : item.status.toUpperCase()}
              </span>
              <span className="rounded-full bg-[#1E292B] px-2 py-0.5 text-slate-300">
                Resume: {item.canResume === false ? 'No' : 'Yes'}
              </span>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg px-2.5 py-1 text-xs text-slate-400 hover:bg-[#1E292B] hover:text-white"
          >
            Close
          </button>
        </div>

        <div className="space-y-2 text-xs">
          <div className="grid grid-cols-2 gap-2">
            <div className="rounded-xl border border-[#1E292B] bg-[#0B0F10] p-2.5 tabular-nums">
              <div className="text-[10px] text-slate-500">Downloaded / Total</div>
              <div className="mt-0.5 font-medium text-slate-200">
                {formatBytes(item.downloadedBytes)} /{' '}
                {item.totalBytes ? formatBytes(item.totalBytes) : 'Unknown'}
              </div>
            </div>
            <div className="rounded-xl border border-[#1E292B] bg-[#0B0F10] p-2.5 tabular-nums">
              <div className="text-[10px] text-slate-500">Speed</div>
              <div className="mt-0.5 font-medium text-emerald-400">
                {item.status === 'completed'
                  ? '0 B/s'
                  : `${formatBytes(item.speedBytesPerSecond)}/s`}
              </div>
            </div>
            {item.partsTotal ? (
              <div className="rounded-xl border border-[#1E292B] bg-[#0B0F10] p-2.5 tabular-nums">
                <div className="text-[10px] text-slate-500">Segments</div>
                <div className="mt-0.5 font-medium text-slate-200">
                  Part {item.partsDone ?? 0} of {item.partsTotal}
                </div>
              </div>
            ) : null}
            {(item.durationSecs || item.resolution) ? (
              <div className="rounded-xl border border-[#1E292B] bg-[#0B0F10] p-2.5 tabular-nums">
                <div className="text-[10px] text-slate-500">Media Info</div>
                <div className="mt-0.5 font-medium text-slate-200">
                  {[item.resolution, formatDuration(item.durationSecs)]
                    .filter((x) => x && x !== '-')
                    .join(' · ') || '-'}
                </div>
              </div>
            ) : null}
          </div>

          <div className="rounded-xl border border-[#1E292B] bg-[#0B0F10] p-2.5">
            <div className="flex items-center justify-between">
              <span className="text-[10px] text-slate-500">Save Path</span>
              <button
                type="button"
                onClick={() => onCopy(item.destination)}
                className="text-[11px] text-emerald-400 hover:underline"
              >
                Copy Path
              </button>
            </div>
            <div className="mt-0.5 break-all font-mono text-[11px] text-slate-300">
              {item.destination}
            </div>
          </div>

          <div className="rounded-xl border border-[#1E292B] bg-[#0B0F10] p-2.5">
            <div className="flex items-center justify-between">
              <span className="text-[10px] text-slate-500">Download URL</span>
              <button
                type="button"
                onClick={() => onCopy(item.url)}
                className="text-[11px] text-emerald-400 hover:underline"
              >
                Copy URL
              </button>
            </div>
            <div className="mt-0.5 break-all font-mono text-[11px] text-slate-400">
              {item.url}
            </div>
          </div>

          {item.sourcePage && (
            <div className="rounded-xl border border-[#1E292B] bg-[#0B0F10] p-2.5">
              <div className="text-[10px] text-slate-500">Source Page</div>
              <div className="mt-0.5 break-all text-[11px] text-slate-300">
                {item.sourcePage}
              </div>
            </div>
          )}

          <div className="flex items-center justify-between rounded-lg border border-[#1E292B] bg-[#0B0F10] px-3 py-2">
            <span className="text-[11px] text-slate-400">Added: {addedLabel}</span>
            <label className="flex cursor-pointer items-center gap-2 text-[11px] text-slate-300">
              Wi-Fi only
              <input
                type="checkbox"
                checked={!!item.wifiOnly}
                onChange={(e) => onToggleWifiOnly(item.id, e.target.checked)}
                className="h-3.5 w-3.5 accent-emerald-500"
              />
            </label>
          </div>

          {item.status === 'completed' && (
            <div className="rounded-xl border border-[#1E292B] bg-[#0B0F10] p-2.5">
              <div className="flex items-center justify-between">
                <span className="text-[11px] font-medium text-slate-300">File Checksums</span>
                <button
                  type="button"
                  onClick={computeChecksums}
                  disabled={hashing}
                  className="rounded-md bg-[#1E292B] px-2.5 py-1 text-[11px] font-medium text-emerald-400 hover:bg-[#1E292B] disabled:opacity-50"
                >
                  {hashing ? 'Computing...' : checksums ? 'Recompute MD5 / SHA-256' : 'Verify MD5 / SHA-256'}
                </button>
              </div>
              {hashErr && <div className="mt-1.5 text-[11px] text-rose-400">{hashErr}</div>}
              {checksums && (
                <div className="mt-2 space-y-1 font-mono text-[10px] text-slate-300">
                  <div className="flex items-center justify-between gap-2">
                    <span className="truncate">MD5: {checksums.md5}</span>
                    <button
                      type="button"
                      onClick={() => onCopy(checksums.md5)}
                      className="shrink-0 text-emerald-400"
                    >
                      Copy
                    </button>
                  </div>
                  <div className="flex items-center justify-between gap-2">
                    <span className="truncate">SHA256: {checksums.sha256}</span>
                    <button
                      type="button"
                      onClick={() => onCopy(checksums.sha256)}
                      className="shrink-0 text-emerald-400"
                    >
                      Copy
                    </button>
                  </div>
                </div>
              )}
            </div>
          )}
        </div>

        <div className="mt-4 flex gap-2">
          {item.status === 'completed' && (
            <button
              type="button"
              onClick={() => onOpenFile(item)}
              className="min-h-[44px] flex-1 rounded-xl bg-emerald-500 text-xs font-semibold text-slate-950 hover:bg-emerald-400"
            >
              {item.category === 'video' || item.category === 'audio' ? 'Play' : 'Open'}
            </button>
          )}
          <button
            type="button"
            onClick={onClose}
            className="min-h-[44px] flex-1 rounded-xl border border-slate-700 bg-[#1E292B]/80 text-xs font-semibold text-slate-200 hover:bg-[#1E292B]"
          >
            Done
          </button>
        </div>
      </div>
    </div>
  );
}
