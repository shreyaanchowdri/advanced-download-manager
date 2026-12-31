import { useEffect, useState } from 'react';
import { Icon } from '../App';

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
  onClose?: () => void;
  destinationFolder?: string;
  onChangeFolder?: () => void;
}

function PendingTransferModal({
  show,
  sessionId,
  senderName,
  fileCount,
  totalSize,
  onAccept,
  onDecline,
  onClose,
  destinationFolder,
  onChangeFolder,
}: PendingTransferModalProps) {
  const [isResponding, setIsResponding] = useState(false);

  useEffect(() => {
    if (!sessionId) return;
    // Auto-decline after a short timeout if not addressed
    const timer = setTimeout(() => {
      if (!isResponding) {
        onDecline().catch(() => {});
      }
    }, 120000);
    return () => clearTimeout(timer);
  }, [sessionId, onDecline, isResponding]);

  const handleAccept = async () => {
    if (isResponding) return;
    setIsResponding(true);
    try {
      await onAccept();
    } finally {
      // Modal will be closed by parent after onAccept resolves
    }
  };

  const handleDecline = async () => {
    if (isResponding) return;
    setIsResponding(true);
    try {
      await onDecline();
    } finally {
      // Modal will be closed by parent after onDecline resolves
    }
  };

  const handleBackdropClick = () => {
    if (!isResponding) {
      onClose?.();
    }
  };

  if (!show || !sessionId) return null;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/80 backdrop-blur-sm"
      onClick={handleBackdropClick}
    >
      <div
        className="fixed z-50 bg-[#12181A] rounded-2xl border border-[#1E292B] w-full max-w-md m-4 shadow-2xl max-h-[90vh] overflow-y-auto"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-6 py-5">
          <div className="flex items-center gap-3 mb-4">
            <div className="h-10 w-10 rounded-lg border border-emerald-500/30 bg-emerald-500/10 flex items-center justify-center">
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

          {destinationFolder && (
            <div className="mb-4 rounded-lg border border-[#1E292B] bg-[#0B0F10] p-3">
              <div className="flex items-center justify-between gap-2 mb-1.5">
                <span className="text-[10px] font-semibold uppercase tracking-wide text-neutral-500">
                  Destination Folder
                </span>
                {onChangeFolder && (
                  <button
                    type="button"
                    onClick={onChangeFolder}
                    className="flex min-h-[32px] items-center gap-1.5 rounded-lg border border-sky-500/30 bg-sky-500/10 px-2.5 py-1 text-[11px] font-medium text-sky-300 hover:bg-sky-500/20 active:scale-95"
                  >
                    <Icon name="folder" className="h-3.5 w-3.5" /> Change
                  </button>
                )}
              </div>
              <div className="break-all text-[11px] text-neutral-200 font-mono">
                {destinationFolder}
              </div>
            </div>
          )}

          <div className="mt-6 flex items-center justify-end gap-3">
            <button
              type="button"
              onClick={handleDecline}
              disabled={isResponding}
              className="min-h-[44px] min-w-[120px] flex-1 items-center justify-center rounded-xl border border-rose-500/30 bg-rose-500/10 px-4 py-2 text-[12px] font-semibold text-rose-300 transition hover:bg-rose-500/20 disabled:opacity-50 active:scale-95"
            >
              DECLINE
            </button>
            <button
              type="button"
              onClick={handleAccept}
              disabled={isResponding}
              className="min-h-[44px] min-w-[120px] flex-1 items-center justify-center rounded-xl bg-emerald-500 px-4 py-2 text-[12px] font-semibold text-slate-950 transition hover:bg-emerald-400 disabled:opacity-50 active:scale-95"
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