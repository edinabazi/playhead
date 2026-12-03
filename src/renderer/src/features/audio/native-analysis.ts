import type { LibraryTrack } from "../../../../shared/library";
import type { NativeAnalysisRequest, NativeAnalysisResult } from "../../../../shared/native";

let nextJobId = 1;

function isRemoteTrack(track: LibraryTrack): boolean {
  return track.source === "soundcloud" || Boolean(track.soundcloud);
}

/**
 * Analyses a local or SoundCloud track in the native core (one decode for any mix of peaks, BPM,
 * key and loudness). Resolves to null when the core is unavailable or cannot read the audio, in
 * which case callers use the Web Audio path.
 */
export async function analyzeTrackNatively(
  track: LibraryTrack,
  request: NativeAnalysisRequest,
  signal?: AbortSignal,
): Promise<NativeAnalysisResult | null> {
  const api = window.playhead;
  if (!api) return null;
  const remote = isRemoteTrack(track);
  if (remote) {
    if (!track.soundcloud || !api.analyzeSoundCloudAudio || !track.duration || track.duration > 480)
      return null;
  } else if (!api.analyzeAudioFile) {
    return null;
  }
  signal?.throwIfAborted();
  const jobId = nextJobId++;
  const cancel = () => void api.cancelAudioAnalysis(jobId).catch(() => undefined);
  signal?.addEventListener("abort", cancel, { once: true });
  try {
    const fallbackDuration = track.duration > 0 ? track.duration : undefined;
    const result = remote
      ? await api.analyzeSoundCloudAudio(
          track.soundcloud!.id,
          track.duration,
          track.soundcloud!.transcodings,
          track.soundcloud!.trackAuthorization,
          { ...request, fallbackDuration },
          jobId,
        )
      : await api.analyzeAudioFile(track.path, { ...request, fallbackDuration }, jobId);
    signal?.throwIfAborted();
    return result;
  } catch (error) {
    if (signal?.aborted || (error instanceof Error && error.name === "AbortError")) {
      throw new DOMException("Analysis aborted", "AbortError");
    }
    console.warn("Native audio analysis failed; using Web Audio.", { path: track.path, error });
    return null;
  } finally {
    signal?.removeEventListener("abort", cancel);
  }
}

/** Waveform cache peaks in the shape the renderer stores: one channel of normalised values. */
export function nativePeaksToWaveform(peaks: Float32Array): number[][] {
  return [Array.from(peaks)];
}
