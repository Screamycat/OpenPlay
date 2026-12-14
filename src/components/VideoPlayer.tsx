import React, { useRef, useEffect, useState } from "react";
import Hls from "hls.js";

let defaultTrailerVolume = 50;
const volumeListeners = new Set<(vol: number) => void>();

export function setDefaultTrailerVolume(vol: number) {
  const clamped = Math.max(0, Math.min(100, Math.round(vol)));
  defaultTrailerVolume = clamped;
  volumeListeners.forEach((cb) => cb(clamped));
}

export function getDefaultTrailerVolume(): number {
  return defaultTrailerVolume;
}

interface VideoPlayerProps {
  src: string;
  poster?: string;
  className?: string;
  autoPlay?: boolean;
  controls?: boolean;
  muted?: boolean;
  loop?: boolean;
  volume?: number;
}

export const VideoPlayer: React.FC<VideoPlayerProps> = ({
  src,
  poster,
  className = "w-full h-full object-cover",
  autoPlay = true,
  controls = true,
  muted = true,
  loop = true,
  volume,
}) => {
  const videoRef = useRef<HTMLVideoElement>(null);
  const [globalVol, setGlobalVol] = useState<number>(defaultTrailerVolume);

  useEffect(() => {
    const listener = (v: number) => setGlobalVol(v);
    volumeListeners.add(listener);
    setGlobalVol(defaultTrailerVolume);
    return () => {
      volumeListeners.delete(listener);
    };
  }, []);

  const effectiveVolume = Math.max(0, Math.min(100, volume ?? globalVol)) / 100;

  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    video.volume = effectiveVolume;
  }, [effectiveVolume, src]);

  useEffect(() => {
    const video = videoRef.current;
    if (!video || !src) return;

    // Explicitly set DOM muted & volume properties so browsers allow autoplay and respect default volume
    video.muted = muted;
    video.defaultMuted = muted;
    video.volume = effectiveVolume;

    const applyVolumeOnLoad = () => {
      if (videoRef.current) {
        videoRef.current.volume = effectiveVolume;
      }
    };
    video.addEventListener("loadedmetadata", applyVolumeOnLoad);

    let hls: Hls | null = null;
    const isHls = src.includes(".m3u8") || src.includes("hls_264");

    if (isHls && Hls.isSupported()) {
      hls = new Hls({
        enableWorker: true,
        lowLatencyMode: true,
      });
      hls.loadSource(src);
      hls.attachMedia(video);
      hls.on(Hls.Events.MANIFEST_PARSED, () => {
        video.volume = effectiveVolume;
        if (autoPlay) {
          video.play().catch(() => {});
        }
      });
    } else if (isHls && video.canPlayType("application/vnd.apple.mpegurl")) {
      video.src = src;
      if (autoPlay) {
        video.play().catch(() => {});
      }
    } else {
      video.src = src;
      if (autoPlay) {
        video.play().catch(() => {});
      }
    }

    return () => {
      video.removeEventListener("loadedmetadata", applyVolumeOnLoad);
      if (hls) {
        hls.destroy();
      }
    };
  }, [src, autoPlay, muted]);

  return (
    <video
      ref={videoRef}
      poster={poster}
      controls={controls}
      autoPlay={autoPlay}
      muted={muted}
      loop={loop}
      playsInline
      className={className}
    />
  );
};
