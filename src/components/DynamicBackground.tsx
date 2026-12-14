import React, { useState, useEffect } from "react";
import { isVideoSrc } from "../utils/image";
import { isAndroidPlatform } from "../utils/ipc";

interface DynamicBackgroundProps {
  src?: string | null;
  blur?: number;
  opacity?: number;
}

interface BgLayer {
  src: string;
  isVideo: boolean;
  ready: boolean;
}

export const DynamicBackground: React.FC<DynamicBackgroundProps> = ({
  src: targetSrc,
  blur = 28,
  opacity = 0.75,
}) => {
  // Key-preserving 2-layer crossfade stack: every layer keeps a stable `key={layer.src}` so
  // promoting the incoming layer to base NEVER unmounts or re-decodes an active <video> or <img>.
  const [layers, setLayers] = useState<BgLayer[]>(() =>
    targetSrc
      ? [{ src: targetSrc, isVideo: isVideoSrc(targetSrc), ready: true }]
      : []
  );

  useEffect(() => {
    const next = targetSrc || null;
    if (!next) {
      setLayers([]);
      return;
    }

    const nextIsVideo = isVideoSrc(next);
    setLayers((prev) => {
      const top = prev[prev.length - 1];
      if (top && top.src === next) return prev;
      if (prev.length === 0) {
        return [{ src: next, isVideo: nextIsVideo, ready: !nextIsVideo }];
      }
      const settledBase = [...prev].reverse().find((l) => l.ready) || prev[0];
      if (settledBase.src === next) {
        return [{ ...settledBase, ready: true }];
      }
      return [settledBase, { src: next, isVideo: nextIsVideo, ready: false }];
    });
  }, [targetSrc]);

  const topLayer = layers.length > 1 ? layers[layers.length - 1] : null;
  const topSrc = topLayer?.src ?? null;
  const topReady = Boolean(topLayer?.ready);

  useEffect(() => {
    if (!topSrc || !topReady) return;
    const timer = window.setTimeout(() => {
      setLayers((prev) => {
        if (prev.length <= 1) return prev;
        const latest = prev[prev.length - 1];
        if (latest.src !== topSrc || !latest.ready) return prev;
        return [latest];
      });
    }, 380);
    return () => window.clearTimeout(timer);
  }, [topSrc, topReady]);

  const markReady = (srcUrl: string) => {
    setLayers((prev) => {
      if (!prev.some((l) => l.src === srcUrl && !l.ready)) return prev;
      return prev.map((l) => (l.src === srcUrl ? { ...l, ready: true } : l));
    });
  };

  const onAndroid = isAndroidPlatform();
  const effectiveBlur = onAndroid ? Math.min(blur, 12) : blur;

  return (
    <div
      className="absolute inset-0 pointer-events-none overflow-hidden z-0 bg-[#07080c]"
      style={{ contain: "strict" }}
    >
      {layers.map((layer, idx) => {
        const isIncoming = idx > 0;
        return (
          <div
            key={layer.src}
            className={`absolute inset-0 transition-opacity duration-350 ease-out ${
              !isIncoming || layer.ready ? "opacity-100" : "opacity-0"
            }`}
            style={{ zIndex: idx, willChange: isIncoming ? "opacity" : undefined }}
          >
            {layer.isVideo ? (
              <video
                ref={(el) => {
                  if (el) {
                    el.defaultMuted = true;
                    el.muted = true;
                    // On Android, start playback briefly so Chromium decodes & paints frame 0
                    // (avoiding a blank black surface), then freeze on frame 0 in onTimeUpdate/onPlaying.
                    if ((!onAndroid || el.dataset.frameFrozen !== "1") && el.paused) {
                      el.play().catch(() => {});
                    }
                  }
                }}
                src={layer.src}
                autoPlay
                preload="auto"
                loop={!onAndroid}
                muted
                playsInline
                onLoadedData={(e) => {
                  markReady(layer.src);
                  if (onAndroid && e.currentTarget.readyState >= 2 && e.currentTarget.currentTime > 0) {
                    e.currentTarget.dataset.frameFrozen = "1";
                    e.currentTarget.pause();
                  }
                }}
                onPlaying={(e) => {
                  markReady(layer.src);
                  if (onAndroid && e.currentTarget.dataset.frameFrozen !== "1") {
                    const vid = e.currentTarget;
                    window.requestAnimationFrame(() => {
                      vid.dataset.frameFrozen = "1";
                      vid.pause();
                    });
                  }
                }}
                onTimeUpdate={(e) => {
                  if (onAndroid && e.currentTarget.currentTime > 0.02 && e.currentTarget.dataset.frameFrozen !== "1") {
                    e.currentTarget.dataset.frameFrozen = "1";
                    e.currentTarget.pause();
                    markReady(layer.src);
                  }
                }}
                onError={() => markReady(layer.src)}
                className="w-full h-full object-cover scale-110"
                style={{ filter: effectiveBlur > 0 ? `blur(${effectiveBlur}px)` : undefined, opacity }}
              />
            ) : (
              <img
                src={layer.src}
                alt=""
                decoding="async"
                onLoad={() => markReady(layer.src)}
                onError={() => markReady(layer.src)}
                className="w-full h-full object-cover scale-110"
                style={{ filter: effectiveBlur > 0 ? `blur(${effectiveBlur}px)` : undefined, opacity }}
              />
            )}
          </div>
        );
      })}

      {/* Darkening Overlay for Readability */}
      <div className="absolute inset-0 z-20 bg-gradient-to-b from-black/60 via-black/40 to-black/80" />
    </div>
  );
};
