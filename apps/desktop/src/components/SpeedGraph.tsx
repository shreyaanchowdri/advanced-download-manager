import { memo, useEffect, useId, useRef, useState } from 'react';

interface SpeedGraphProps {
  currentSpeedBps: number;
  samples?: number[];
  formatBytes: (bytes?: number) => string;
}

const MAX_SAMPLES = 60;
let persistedSamples: number[] = Array(MAX_SAMPLES).fill(0);

export const SpeedGraph = memo(function SpeedGraph({
  currentSpeedBps,
  samples: externalSamples,
  formatBytes,
}: SpeedGraphProps) {
  const gradId = useId();
  const [localSamples, setLocalSamples] = useState<number[]>(() => [...persistedSamples]);
  const latestSpeedRef = useRef(currentSpeedBps);
  latestSpeedRef.current = currentSpeedBps;

  useEffect(() => {
    if (externalSamples) return;
    const id = setInterval(() => {
      persistedSamples = [...persistedSamples.slice(1), latestSpeedRef.current];
      setLocalSamples(persistedSamples);
    }, 1000);
    return () => clearInterval(id);
  }, [externalSamples]);

  const samples = externalSamples && externalSamples.length > 0 ? externalSamples : localSamples;
  const max = Math.max(64 * 1024, ...samples);
  const peak = Math.max(0, ...samples);
  const avg = samples.reduce((a, b) => a + b, 0) / samples.length;

  const width = 720;
  const height = 140;
  const padY = 8;

  const coords = samples.map((val, idx) => {
    const x = (idx / Math.max(1, samples.length - 1)) * width;
    const y = height - padY - (val / max) * (height - padY * 2);
    return { x, y };
  });

  const linePoints = coords.map((p) => `${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(' ');
  const areaPoints = `0,${height} ${linePoints} ${width},${height}`;

  return (
    <div className="flex h-full flex-col gap-2">
      <div className="flex flex-wrap items-center justify-between gap-3 text-xs text-neutral-400">
        <div className="flex items-center gap-4">
          <span className="flex items-center gap-1.5 font-medium text-emerald-400">
            <span className="h-2 w-2 rounded-full bg-emerald-400" />
            Download: {formatBytes(currentSpeedBps)}/s
          </span>
          <span>Peak: {formatBytes(peak)}/s</span>
          <span>Avg (60s): {formatBytes(avg)}/s</span>
        </div>
        <span className="text-[11px] text-neutral-500">Window: 60 seconds • Scale: {formatBytes(max)}/s</span>
      </div>

      <div className="relative flex-1 overflow-hidden rounded-lg border border-neutral-800 bg-neutral-950/90">
        <svg
          viewBox={`0 0 ${width} ${height}`}
          preserveAspectRatio="none"
          className="h-full w-full"
        >
          <defs>
            <linearGradient id={gradId} x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor="#10b981" stopOpacity="0.35" />
              <stop offset="100%" stopColor="#10b981" stopOpacity="0.02" />
            </linearGradient>
          </defs>
          {[0.25, 0.5, 0.75].map((ratio) => (
            <line
              key={ratio}
              x1="0"
              y1={(height * ratio).toFixed(1)}
              x2={width}
              y2={(height * ratio).toFixed(1)}
              stroke="var(--adm-border, #1E292B)"
              strokeDasharray="3 3"
              strokeWidth="1"
            />
          ))}
          {[0.2, 0.4, 0.6, 0.8].map((ratio) => (
            <line
              key={ratio}
              x1={(width * ratio).toFixed(1)}
              y1="0"
              x2={(width * ratio).toFixed(1)}
              y2={height}
              stroke="var(--adm-border, #1E292B)"
              strokeDasharray="3 3"
              strokeWidth="1"
            />
          ))}
          <polygon fill={`url(#${gradId})`} points={areaPoints} />
          <polyline
            fill="none"
            stroke="#10b981"
            strokeWidth="2"
            strokeLinejoin="round"
            points={linePoints}
          />
        </svg>
      </div>
    </div>
  );
});
