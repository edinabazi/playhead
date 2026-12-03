import { PlaybackAudioEngine, type ChannelLevels, type EqualizerGains } from "./audio-engine";
import type { HybridMediaElement } from "../player/native-media-element";

/** What the player needs from an audio engine; both engines below provide it. */
export type AudioEngine = Pick<
  PlaybackAudioEngine,
  | "isActive"
  | "activate"
  | "setProcessingEnabled"
  | "setBoostGain"
  | "setEqualizer"
  | "setMeteringEnabled"
  | "readLevels"
  | "getLimiterReduction"
  | "resume"
  | "dispose"
>;

/**
 * Applies EQ, boost, limiter and metering to whichever path is playing: the native engine for
 * local files, or the Web Audio graph around the <audio> element for everything else. Settings
 * go to both so a switch between tracks keeps the sound identical.
 */
export class HybridAudioEngine implements AudioEngine {
  private readonly web: PlaybackAudioEngine;
  private active = false;
  private processingEnabled = true;
  private boostGain = 1;
  private equalizer: EqualizerGains = { preampDb: 0, gainsDb: Array.from({ length: 10 }, () => 0) };
  private meteringEnabled = false;
  private readonly stopListening: () => void;

  constructor(private readonly media: HybridMediaElement) {
    this.web = new PlaybackAudioEngine(media.web);
    this.stopListening = media.onModeChange((mode) => {
      if (mode !== "web") return;
      // Build the Web Audio graph only once a track actually needs it, as before.
      if (this.active) this.web.activate();
      if (this.meteringEnabled) void this.web.setMeteringEnabled(true);
    });
    this.pushNative();
  }

  isActive(): boolean {
    if (!this.active) return false;
    return this.media.mode === "native" || this.web.isActive();
  }

  activate(): void {
    this.active = true;
    if (this.media.mode === "web") this.web.activate();
    this.pushNative();
  }

  setProcessingEnabled(enabled: boolean): void {
    this.processingEnabled = enabled;
    this.web.setProcessingEnabled(enabled);
    this.pushNative();
  }

  setBoostGain(gain: number): void {
    this.boostGain = Number.isFinite(gain) ? Math.max(0, gain) : 1;
    this.web.setBoostGain(gain);
    this.pushNative();
  }

  setEqualizer(equalizer: EqualizerGains): void {
    this.equalizer = { preampDb: equalizer.preampDb, gainsDb: equalizer.gainsDb.slice() };
    this.web.setEqualizer(equalizer);
    this.pushNative();
  }

  async setMeteringEnabled(enabled: boolean): Promise<void> {
    this.meteringEnabled = enabled;
    if (enabled) {
      this.active = true;
      this.pushNative();
    }
    if (this.media.mode === "web" || !enabled) await this.web.setMeteringEnabled(enabled);
  }

  readLevels(target: ChannelLevels): boolean {
    if (this.media.mode === "web") return this.web.readLevels(target);
    if (!this.meteringEnabled) return false;
    this.media.takePeaks(target.peak);
    return true;
  }

  getLimiterReduction(): number {
    if (this.media.mode === "web") return this.web.getLimiterReduction();
    const reduction = this.media.takeLimiterReduction();
    return this.active && this.processingEnabled ? reduction : 0;
  }

  resume(): Promise<void> {
    return this.web.resume();
  }

  dispose(): void {
    this.stopListening();
    this.web.dispose();
  }

  private pushNative(): void {
    this.media.setEngineSettings({
      processingEnabled: this.active && this.processingEnabled,
      preampDb: this.equalizer.preampDb,
      gainsDb: this.equalizer.gainsDb,
      boostGain: this.boostGain,
    });
  }
}
