// Types shared by the main process, preload and renderer for the Rust core (native/).

export type NativeAnalysisRequest = {
  peaks?: boolean;
  bpm?: boolean;
  key?: boolean;
  loudness?: boolean;
  /** Library duration, used when the container does not state one. */
  fallbackDuration?: number;
};

export type NativeAnalysisResult = {
  duration: number;
  sampleRate: number;
  channels: number;
  /** One normalised peak per waveform bucket (20 per second, at most 24 000). */
  peaks?: Float32Array | null;
  tempo?: number | null;
  bpm?: number | null;
  key?: { tonic: number; mode: "major" | "minor"; camelot: string; name: string } | null;
  loudnessDb?: number | null;
};

export type NativeDspSettings = {
  processingEnabled: boolean;
  preampDb: number;
  gainsDb: number[];
  boostGain: number;
  volume: number;
  muted: boolean;
};

export type NativePlaybackStatus = {
  token: number;
  playing: boolean;
  position: number;
  duration: number;
  advancing: number;
  buffering: boolean;
  ended: boolean;
  peakLeft: number;
  peakRight: number;
  limiterReductionDb: number;
  sampleRate: number;
};

export type NativePlaybackEvent =
  | { type: "loaded"; token: number; duration: number; sampleRate: number; channels: number }
  | { type: "loadFailed"; token: number; code: string; message: string }
  | { type: "seeked"; token: number; position: number }
  | { type: "durationChange"; token: number; duration: number }
  | { type: "ended"; token: number; position: number }
  | { type: "error"; token: number; code: string; message: string }
  | { type: "output"; device: string; sampleRate: number; channels: number }
  | { type: "outputFailed"; message: string };

export type NativePlaybackApi = {
  /** `url` is a playhead-media:// URL for a local file. */
  load: (url: string, token: number, position: number) => void;
  play: () => void;
  pause: () => void;
  seek: (seconds: number) => void;
  setRate: (rate: number, preservePitch: boolean) => void;
  unload: () => void;
  setDsp: (settings: NativeDspSettings) => void;
  onEvent: (callback: (event: NativePlaybackEvent) => void) => () => void;
  onStatus: (callback: (status: NativePlaybackStatus) => void) => () => void;
};
