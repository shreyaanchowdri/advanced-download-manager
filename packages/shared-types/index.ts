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
  percentage: number;
  status: string;
  error?: string;
}

export interface TorrentFileInfo {
  index: number;
  name: string;
  length: number;
  included: boolean;
}

export interface AppSettings {
  defaultDestination: string;
  maxConcurrentDownloads: number;
  defaultConnections: number;
  globalSpeedLimitBps: number;
  proxyUrl?: string;
}
