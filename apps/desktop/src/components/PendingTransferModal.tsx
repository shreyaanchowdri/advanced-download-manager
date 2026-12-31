import { useEffect } from 'react';

interface TransferOffer {
  sessionId: string;
  senderName: string;
  files: { relativePath: string; sizeBytes: number }[];
  emptyDirs: string[];
  totalBytes: number;
  mode: string;
  receiverName?: string;
  receiverDefaultDestination?: string;
}

interface PendingTransferModalProps {
  show: boolean;
  sessionId: string | null;
  senderName: string;
  fileCount: number;
  totalSize: string;
  onAccept: (destinationPath?: string) => Promise<void>;
  onDecline: () => Promise<void>;
}

function PendingTransferModal({ show, sessionId, senderName, fileCount, totalSize, onAccept, onDecline }: PendingTransferModalProps) {
  useEffect(() => {
    if (!sessionId) return;
    // Auto-decline after a short timeout if not addressed
    const timer = setTimeout(() => {
      onDecline().catch(() => {});
    }, 120000);
    return () => clearTimeout(timer);
  }, [sessionId]);

  if (!show || !sessionId) return null;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/80 backdrop-blur-sm"
      onClick={() => {}}
    >
      <div
        className="fixed z-50 bg-[#12181A] rounded-2xl border border-[#1E292B] w-full max-w-md m-4 shadow-2xl max-h-[90vh] overflow-y-auto"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-6 py-5">
          <div className="flex items-center gap-3 mb-4">
            <div className="h-10 w-10 rounded-lg border border-emerald-500/30 bg-emerald-500/10">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" className="h-5 w-5 text-emerald-400" aria-hidden="true">
                <circle cx="12" cy="12" r="10"/>
                <path d="M7 10h.01M17 10h.01M12 6v4"/>
              </svg>
            </div>
            <div>
              <h3 className="text-[14px] font-semibold text-neutral-100">
                {senderName} is transferring {fileCount} file{fileCount !== 1 ? 's' : ''}
              </h3>
              <p className="text-[11px] text-neutral-500 mt-1">
                {totalSize}
              </p>
            </div>
          </div>

          <div className="mt-6 space-y-3">
            <button
              type="button"
              onClick={() => onDecline()}
              className="flex-1 rounded-xl border border-rose-500/30 bg-rose-500/10 text-[11px] font-semibold text-rose-300 transition hover:bg-rose-500/20 disabled:opacity-50"
            >
              DECLINE
            </button>
            <button
              type="button"
              onClick={() => onAccept(undefined)}
              className="flex-1 rounded-xl bg-emerald-500 text-[11px] font-semibold text-slate-950 transition hover:bg-emerald-400 disabled:opacity-50"
            >
              ACCEPT
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}

export { PendingTransferModal };