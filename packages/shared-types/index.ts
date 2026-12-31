export type DownloadStatus =
  | "queued"
  | "connecting"
  | "downloading"
  | "paused"
  | "completed"
  | "failed"
  | "cancelled";

export type DownloadPriority = "low" | "normal" | "high";

export type DownloadCategory = "video" | "audio" | "documents" | "archives" | "other";

export interface DownloadRequest {
  url: string;
  filename?: string;
  destination?: string;
  connections?: number;
  priority?: DownloadPriority;
  headers?: Record<string, string>;
  wifiOnly?: boolean;
  sourcePage?: string;
}

export interface DownloadProgress {
  id: string;
  url: string;
  filename: string;
  destination: string;
  downloadedBytes: number;
  totalBytes?: number;
  speedBytesPerSecond: number;
  etaSeconds?: number;
  percentage?: number;
  connections: number;
  priority: DownloadPriority;
  category: DownloadCategory;
  status: DownloadStatus;
  error?: string;
  mediaType?: string;
  partsDone?: number;
  partsTotal?: number;
  durationSecs?: number;
  resolution?: string;
  sourcePage?: string;
  dateAdded?: string;
  wifiOnly?: boolean;
  canResume?: boolean;
}

export interface TorrentProgress {
  id: number;
  name: string;
  infoHash: string;
  downloadedBytes: number;
  totalBytes: number;
  speedBytesPerSecond: number;
  uploadSpeedBytesPerSecond?: number;
  peersConnected?: number;
  peersSeen?: number;
  peersLive?: number;
  seeders?: number;
  percentage: number;
  status: string;
  error?: string;
  elapsedSeconds?: number;
  metadataBytesReceived?: number;
  metadataBytesTotal?: number;
}

export interface TorrentFileInfo {
  index: number;
  name: string;
  length: number;
  downloadedBytes?: number;
  included: boolean;
}

export interface TorrentDetails {
  id: number;
  name: string;
  infoHash: string;
  source?: string | null;
  outputFolder: string;
  status: string;
  error?: string | null;
  finished: boolean;
  percentage: number;
  downloadedBytes: number;
  totalBytes: number;
  uploadedBytes: number;
  speedBytesPerSecond: number;
  uploadSpeedBytesPerSecond: number;
  peersLive: number;
  peersSeen: number;
  peersQueued: number;
  peersConnecting: number;
  seeders?: number;
  fileCount: number;
  files: TorrentFileInfo[];
  trackers: string[];
  elapsedSeconds?: number;
  metadataBytesReceived?: number;
  metadataBytesTotal?: number;
}

export interface AppSettings {
  defaultDestination: string;
  maxConcurrentDownloads: number;
  defaultConnections: number;
  globalSpeedLimitBps: number;
  proxyUrl?: string;
  backgroundDownloadsEnabled?: boolean;
  liveProgressNotifications?: boolean;
  completionNotifications?: boolean;
  wifiOnly?: boolean;
  speedPreset?: 'turbo' | 'balanced' | 'saver';
  transferDestination?: string;
}
