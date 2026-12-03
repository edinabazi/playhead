import type {
  NativeDspSettings,
  NativePlaybackApi,
  NativePlaybackEvent,
  NativePlaybackStatus,
} from "../../../../shared/native";

const forwardedEvents = [
  "loadstart",
  "progress",
  "suspend",
  "abort",
  "error",
  "emptied",
  "stalled",
  "loadedmetadata",
  "loadeddata",
  "canplay",
  "canplaythrough",
  "playing",
  "waiting",
  "seeking",
  "seeked",
  "ended",
  "durationchange",
  "timeupdate",
  "play",
  "pause",
  "ratechange",
  "resize",
  "volumechange",
] as const;

const localMediaPrefix = "playhead-media://audio/";
// A 1-second silent 8 kHz mono WAV. Looping it while native audio plays keeps Chromium's media
// session (OS now-playing controls and media keys) attached to this window.
const silentWav = (() => {
  const sampleRate = 8000;
  const bytes = new Uint8Array(44 + sampleRate);
  const view = new DataView(bytes.buffer);
  const text = (offset: number, value: string) =>
    [...value].forEach((character, index) =>
      view.setUint8(offset + index, character.charCodeAt(0)),
    );
  text(0, "RIFF");
  view.setUint32(4, 36 + sampleRate, true);
  text(8, "WAVEfmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, sampleRate, true);
  view.setUint32(28, sampleRate, true);
  view.setUint16(32, 1, true);
  view.setUint16(34, 8, true);
  text(36, "data");
  view.setUint32(40, sampleRate, true);
  bytes.fill(128, 44);
  let binary = "";
  bytes.forEach((byte) => (binary += String.fromCharCode(byte)));
  return `data:audio/wav;base64,${btoa(binary)}`;
})();

export type PlaybackMode = "native" | "web";

type EngineSettings = Omit<NativeDspSettings, "volume" | "muted">;

type NativeState = {
  duration: number;
  position: number;
  positionAt: number;
  advancing: number;
  paused: boolean;
  ended: boolean;
  seeking: boolean;
  readyState: number;
  error: MediaError | null;
};

function freshState(): NativeState {
  return {
    duration: Number.NaN,
    position: 0,
    positionAt: 0,
    advancing: 0,
    paused: true,
    ended: false,
    seeking: false,
    readyState: 0,
    error: null,
  };
}

function mediaError(code: number, message: string): MediaError {
  return {
    code,
    message,
    MEDIA_ERR_ABORTED: 1,
    MEDIA_ERR_NETWORK: 2,
    MEDIA_ERR_DECODE: 3,
    MEDIA_ERR_SRC_NOT_SUPPORTED: 4,
  } as MediaError;
}

export function isLocalMediaUrl(url: string): boolean {
  return url.startsWith(localMediaPrefix);
}

/**
 * Stands in for the player's HTMLMediaElement. Local files play through the Rust engine in the
 * main process; anything else (SoundCloud/HLS, formats the engine cannot decode) plays through a
 * real <audio> element whose events are forwarded unchanged. Wavesurfer and the app see one
 * element either way.
 */
export class HybridMediaElement extends EventTarget {
  readonly web: HTMLAudioElement;
  private modeValue: PlaybackMode = "web";
  private nativeSrc = "";
  private token = 0;
  private state = freshState();
  private lastReportedTime = 0;
  private pendingPlay = false;
  private volumeValue = 1;
  private mutedValue = false;
  private rateValue = 1;
  private defaultRateValue = 1;
  private preservesPitchValue = true;
  private engineSettings: EngineSettings = {
    processingEnabled: false,
    preampDb: 0,
    gainsDb: Array.from({ length: 10 }, () => 0),
    boostGain: 1,
  };
  private peaks: [number, number] = [0, 0];
  private limiterReductionDb = 0;
  private readonly unsupportedUrls = new Set<string>();
  private readonly keepAlive: HTMLAudioElement;
  private readonly modeListeners = new Set<(mode: PlaybackMode) => void>();
  private readonly cleanups: Array<() => void> = [];

  constructor(
    private readonly api: NativePlaybackApi,
    web: HTMLAudioElement = document.createElement("audio"),
  ) {
    super();
    this.web = web;
    for (const type of forwardedEvents) {
      const forward = () => {
        if (this.modeValue === "web") this.dispatchEvent(new Event(type));
      };
      web.addEventListener(type, forward);
      this.cleanups.push(() => web.removeEventListener(type, forward));
    }
    this.keepAlive = document.createElement("audio");
    this.keepAlive.src = silentWav;
    this.keepAlive.loop = true;
    this.cleanups.push(api.onEvent((event) => this.handleEvent(event)));
    this.cleanups.push(api.onStatus((status) => this.handleStatus(status)));
    this.pushDsp();
  }

  get mode(): PlaybackMode {
    return this.modeValue;
  }

  onModeChange(listener: (mode: PlaybackMode) => void): () => void {
    this.modeListeners.add(listener);
    return () => this.modeListeners.delete(listener);
  }

  /** Switches to the <audio> element (for HLS, which must attach to a real element). */
  useWebElement(): HTMLAudioElement {
    this.enterWeb();
    return this.web;
  }

  setEngineSettings(settings: EngineSettings): void {
    this.engineSettings = { ...settings, gainsDb: settings.gainsDb.slice() };
    this.pushDsp();
  }

  /** Peaks since the previous call, as the level meter worklet reports them. */
  takePeaks(target: [number, number]): void {
    target[0] = this.peaks[0];
    target[1] = this.peaks[1];
    this.peaks = [0, 0];
  }

  takeLimiterReduction(): number {
    const reduction = this.limiterReductionDb;
    this.limiterReductionDb = 0;
    return reduction;
  }

  dispose(): void {
    this.cleanups.forEach((cleanup) => cleanup());
    this.cleanups.length = 0;
    if (this.modeValue === "native") this.api.unload();
    this.keepAlive.pause();
    this.keepAlive.removeAttribute("src");
  }

  // HTMLMediaElement surface ------------------------------------------------------------------

  get src(): string {
    return this.modeValue === "native" ? this.nativeSrc : this.web.src;
  }

  set src(value: string) {
    if (isLocalMediaUrl(value) && !this.unsupportedUrls.has(value)) {
      this.startNative(value);
      return;
    }
    this.enterWeb();
    this.web.src = value;
  }

  get currentSrc(): string {
    return this.modeValue === "native" ? this.nativeSrc : this.web.currentSrc;
  }

  getAttribute(name: string): string | null {
    if (name === "src" && this.modeValue === "native") return this.nativeSrc || null;
    return this.web.getAttribute(name);
  }

  hasAttribute(name: string): boolean {
    if (name === "src" && this.modeValue === "native") return Boolean(this.nativeSrc);
    return this.web.hasAttribute(name);
  }

  removeAttribute(name: string): void {
    if (name === "src" && this.modeValue === "native") {
      this.stopNative();
      return;
    }
    this.web.removeAttribute(name);
  }

  load(): void {
    if (this.modeValue === "native") {
      if (this.nativeSrc) this.startNative(this.nativeSrc);
      return;
    }
    this.web.load();
  }

  play(): Promise<void> {
    if (this.modeValue === "web") return this.web.play();
    if (!this.nativeSrc) return Promise.reject(new DOMException("No source", "NotSupportedError"));
    const wasPaused = this.state.paused;
    if (this.state.ended) {
      this.state.ended = false;
      this.setPosition(0);
    }
    this.state.paused = false;
    if (this.state.readyState >= 2) {
      this.api.play();
    } else {
      this.pendingPlay = true;
    }
    this.startKeepAlive();
    if (wasPaused) {
      this.dispatchEvent(new Event("play"));
      if (this.state.readyState >= 2) this.dispatchEvent(new Event("playing"));
    }
    return Promise.resolve();
  }

  pause(): void {
    if (this.modeValue === "web") {
      this.web.pause();
      return;
    }
    this.pendingPlay = false;
    this.keepAlive.pause();
    if (this.state.paused) return;
    this.setPosition(this.currentTime);
    this.state.paused = true;
    this.api.pause();
    this.dispatchEvent(new Event("pause"));
  }

  get paused(): boolean {
    return this.modeValue === "native" ? this.state.paused : this.web.paused;
  }

  get ended(): boolean {
    return this.modeValue === "native" ? this.state.ended : this.web.ended;
  }

  get seeking(): boolean {
    return this.modeValue === "native" ? this.state.seeking : this.web.seeking;
  }

  get readyState(): number {
    return this.modeValue === "native" ? this.state.readyState : this.web.readyState;
  }

  get networkState(): number {
    return this.modeValue === "native" ? (this.nativeSrc ? 1 : 0) : this.web.networkState;
  }

  get error(): MediaError | null {
    return this.modeValue === "native" ? this.state.error : this.web.error;
  }

  get duration(): number {
    return this.modeValue === "native" ? this.state.duration : this.web.duration;
  }

  get buffered(): TimeRanges {
    return this.web.buffered;
  }

  get currentTime(): number {
    if (this.modeValue === "web") return this.web.currentTime;
    const state = this.state;
    let time = state.position;
    if (!state.paused && !state.seeking && state.advancing > 0) {
      time += (state.advancing * (performance.now() - state.positionAt)) / 1000;
      // Status corrections are a few milliseconds; never draw the playhead moving backwards.
      time = Math.max(time, this.lastReportedTime);
    }
    if (Number.isFinite(state.duration) && state.duration > 0)
      time = Math.min(time, state.duration);
    this.lastReportedTime = time;
    return time;
  }

  set currentTime(value: number) {
    if (this.modeValue === "web") {
      this.web.currentTime = value;
      return;
    }
    if (!Number.isFinite(value)) return;
    const duration = this.state.duration;
    const time = Math.max(
      0,
      Number.isFinite(duration) && duration > 0 ? Math.min(value, duration) : value,
    );
    this.state.ended = false;
    this.setPosition(time);
    this.state.seeking = true;
    this.dispatchEvent(new Event("seeking"));
    this.api.seek(time);
  }

  get volume(): number {
    return this.volumeValue;
  }

  set volume(value: number) {
    if (!Number.isFinite(value)) return;
    const volume = Math.min(1, Math.max(0, value));
    this.web.volume = volume;
    if (volume === this.volumeValue) return;
    this.volumeValue = volume;
    this.pushDsp();
    if (this.modeValue === "native") this.dispatchEvent(new Event("volumechange"));
  }

  get muted(): boolean {
    return this.mutedValue;
  }

  set muted(value: boolean) {
    this.web.muted = value;
    if (value === this.mutedValue) return;
    this.mutedValue = value;
    this.pushDsp();
    if (this.modeValue === "native") this.dispatchEvent(new Event("volumechange"));
  }

  get playbackRate(): number {
    return this.rateValue;
  }

  set playbackRate(value: number) {
    if (!Number.isFinite(value) || value <= 0) return;
    this.web.playbackRate = value;
    if (value === this.rateValue) return;
    this.rateValue = value;
    this.pushRate();
    if (this.modeValue === "native") this.dispatchEvent(new Event("ratechange"));
  }

  get defaultPlaybackRate(): number {
    return this.defaultRateValue;
  }

  set defaultPlaybackRate(value: number) {
    if (!Number.isFinite(value) || value <= 0) return;
    this.defaultRateValue = value;
    this.web.defaultPlaybackRate = value;
  }

  get preservesPitch(): boolean {
    return this.preservesPitchValue;
  }

  set preservesPitch(value: boolean) {
    this.web.preservesPitch = value;
    if (value === this.preservesPitchValue) return;
    this.preservesPitchValue = value;
    this.pushRate();
  }

  get crossOrigin(): string | null {
    return this.web.crossOrigin;
  }

  set crossOrigin(value: string | null) {
    this.web.crossOrigin = value;
  }

  canPlayType(type: string): CanPlayTypeResult {
    return this.web.canPlayType(type);
  }

  setSinkId(sinkId: string): Promise<void> {
    return this.web.setSinkId(sinkId);
  }

  remove(): void {
    // The element is owned by the player, not by wavesurfer.
  }

  // Internals ----------------------------------------------------------------------------------

  private setMode(mode: PlaybackMode): void {
    if (mode === this.modeValue) return;
    this.modeValue = mode;
    this.modeListeners.forEach((listener) => listener(mode));
  }

  private enterWeb(): void {
    if (this.modeValue === "native") {
      this.keepAlive.pause();
      this.api.unload();
      this.token += 1;
      this.nativeSrc = "";
      this.state = freshState();
      this.pendingPlay = false;
    }
    this.setMode("web");
  }

  private startNative(url: string): void {
    if (this.modeValue === "web" && (this.web.src || !this.web.paused)) {
      this.web.pause();
      this.web.removeAttribute("src");
      this.web.load();
    }
    const hadSource = Boolean(this.nativeSrc) || this.modeValue === "web";
    this.setMode("native");
    this.token += 1;
    this.nativeSrc = url;
    this.state = freshState();
    this.lastReportedTime = 0;
    this.pendingPlay = false;
    this.keepAlive.pause();
    this.pushRate();
    if (hadSource) this.dispatchEvent(new Event("emptied"));
    this.dispatchEvent(new Event("loadstart"));
    this.api.load(url, this.token, 0);
  }

  private stopNative(): void {
    const hadSource = Boolean(this.nativeSrc);
    this.token += 1;
    this.nativeSrc = "";
    this.state = freshState();
    this.pendingPlay = false;
    this.keepAlive.pause();
    this.api.unload();
    if (hadSource) this.dispatchEvent(new Event("emptied"));
  }

  /** The engine could not open the file: play the same URL through Chromium instead. */
  private fallBackToWeb(): void {
    const url = this.nativeSrc;
    const shouldPlay = !this.state.paused || this.pendingPlay;
    const startAt = this.state.position;
    this.unsupportedUrls.add(url);
    this.enterWeb();
    this.web.src = url;
    this.web.load();
    if (startAt > 0) {
      this.web.addEventListener("loadedmetadata", () => (this.web.currentTime = startAt), {
        once: true,
      });
    }
    if (shouldPlay) void this.web.play().catch(() => undefined);
  }

  private startKeepAlive(): void {
    try {
      void Promise.resolve(this.keepAlive.play()).catch(() => undefined);
    } catch {
      // Without it only the OS now-playing widget is affected, never playback.
    }
  }

  private setPosition(time: number): void {
    this.state.position = time;
    this.state.positionAt = performance.now();
    this.lastReportedTime = time;
  }

  private pushRate(): void {
    this.api.setRate(this.rateValue, this.preservesPitchValue);
  }

  private pushDsp(): void {
    this.api.setDsp({
      ...this.engineSettings,
      volume: this.volumeValue,
      muted: this.mutedValue,
    });
  }

  private handleEvent(event: NativePlaybackEvent): void {
    if (this.modeValue !== "native") return;
    if ("token" in event && event.token !== this.token) return;
    const state = this.state;
    switch (event.type) {
      case "loaded": {
        state.duration = event.duration > 0 ? event.duration : Number.NaN;
        state.readyState = 4;
        this.dispatchEvent(new Event("durationchange"));
        this.dispatchEvent(new Event("loadedmetadata"));
        this.dispatchEvent(new Event("loadeddata"));
        this.dispatchEvent(new Event("canplay"));
        this.dispatchEvent(new Event("canplaythrough"));
        if (this.pendingPlay && !state.paused) {
          this.pendingPlay = false;
          this.api.play();
          this.dispatchEvent(new Event("playing"));
        }
        break;
      }
      case "loadFailed":
        console.info("Native playback cannot open this file; using Chromium.", event.message);
        this.fallBackToWeb();
        break;
      case "seeked":
        state.seeking = false;
        this.setPosition(event.position);
        this.dispatchEvent(new Event("seeked"));
        this.dispatchEvent(new Event("timeupdate"));
        break;
      case "durationChange":
        state.duration = event.duration;
        this.dispatchEvent(new Event("durationchange"));
        break;
      case "ended":
        this.setPosition(Number.isFinite(state.duration) ? state.duration : event.position);
        state.ended = true;
        this.keepAlive.pause();
        this.dispatchEvent(new Event("timeupdate"));
        if (!state.paused) {
          state.paused = true;
          this.dispatchEvent(new Event("pause"));
        }
        this.dispatchEvent(new Event("ended"));
        break;
      case "error":
        state.error = mediaError(3, event.message);
        this.dispatchEvent(new Event("error"));
        break;
      case "outputFailed":
        if (state.readyState < 2) this.fallBackToWeb();
        break;
      default:
        break;
    }
  }

  private handleStatus(status: NativePlaybackStatus): void {
    if (this.modeValue !== "native" || status.token !== this.token) return;
    this.peaks[0] = Math.max(this.peaks[0], status.peakLeft);
    this.peaks[1] = Math.max(this.peaks[1], status.peakRight);
    this.limiterReductionDb = Math.min(this.limiterReductionDb, status.limiterReductionDb);
    const state = this.state;
    if (state.seeking || state.ended) return;
    state.position = status.position;
    state.positionAt = performance.now();
    state.advancing = status.advancing;
    if (state.paused) this.lastReportedTime = status.position;
  }
}
