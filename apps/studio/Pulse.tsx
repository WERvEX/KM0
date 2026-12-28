import { memo, useEffect, useState } from "react";

// Three layers share a curve but move independently. Only transforms animate.
export const Pulse = memo(function Pulse() {
  return (
    <svg className="pulse-art" viewBox="0 0 640 160" aria-hidden="true">
      <defs>
        <linearGradient id="current" x1="0" x2="1">
          <stop stopColor="#29cdc8" stopOpacity="0" />
          <stop offset=".24" stopColor="#13bcb3" />
          <stop offset=".52" stopColor="#3570ff" />
          <stop offset=".77" stopColor="#9361fa" />
          <stop offset="1" stopColor="#bb84fa" stopOpacity="0" />
        </linearGradient>
      </defs>
      {[0, 1, 2].map((layer) => (
        <g key={layer} fill="none" stroke="url(#current)" strokeWidth="1.35">
          {Array.from({ length: 18 }, (_, i) => {
            const k = i / 17;
            const a = layer === 0 ? 1 : layer === 1 ? -0.76 : 0.6;
            const d = 40 * layer + 52 * k;
            return (
              <path
                key={d}
                opacity={0.18 + 0.58 * k}
                d={`M0 87 C 105 87 130 ${80 - 40 * a} ${198 + d * 0.5} 80 S ${291 + d} ${80 + 157 * a * (0.5 + k * 0.5)} ${327 + d * 0.48} 80 S ${396 + d * 0.6} ${80 - 131 * a} ${461 + d * 0.35} 80 S 575 83 640 80`}
              />
            );
          })}
        </g>
      ))}
    </svg>
  );
});

export function Elapsed() {
  const [start] = useState(Date.now);
  const [seconds, set] = useState(0);
  useEffect(() => {
    const timer = window.setInterval(() => set(Math.floor((Date.now() - start) / 1000)), 1000);
    return () => window.clearInterval(timer);
  }, [start]);
  return (
    <time>
      {String(Math.floor(seconds / 60)).padStart(2, "0")}:{String(seconds % 60).padStart(2, "0")}
    </time>
  );
}
