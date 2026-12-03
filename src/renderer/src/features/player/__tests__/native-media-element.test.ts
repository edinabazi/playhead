import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  NativePlaybackApi,
  NativePlaybackEvent,
  NativePlaybackStatus,
} from "../../../../../shared/native";
import { HybridMediaElement } from "../native-media-element";

const localUrl = "playhead-media://audio/L211c2ljL2EubXAz";

function fakeApi() {
  let emit: (event: NativePlaybackEvent) => void = () => {};
  let status: (status: NativePlaybackStatus) => void = () => {};
  const api = {
    load: vi.fn(),
    play: vi.fn(),
    pause: vi.fn(),
    seek: vi.fn(),
    setRate: vi.fn(),
    unload: vi.fn(),
    setDsp: vi.fn(),
    onEvent: (callback: (event: NativePlaybackEvent) => void) => {
      emit = callback;
      return () => {};
    },
    onStatus: (callback: (value: NativePlaybackStatus) => void) => {
      status = callback;
      return () => {};
    },
  } satisfies NativePlaybackApi;
  return {
    api,
    emit: (event: NativePlaybackEvent) => emit(event),
    status: (value: Partial<NativePlaybackStatus> & { token: number }) =>
      status({
        playing: true,
        position: 0,
        duration: 100,
        advancing: 1,
        buffering: false,
        ended: false,
        peakLeft: 0,
        peakRight: 0,
        limiterReductionDb: 0,
        sampleRate: 48_000,
        ...value,
      }),
  };
}

function fakeWebElement() {
  const element = document.createElement("audio");
  vi.spyOn(element, "play").mockResolvedValue(undefined);
  vi.spyOn(element, "pause").mockImplementation(() => {});
  vi.spyOn(element, "load").mockImplementation(() => {});
  return element;
}

function record(media: HybridMediaElement, types: string[]): string[] {
  const seen: string[] = [];
  for (const type of types) media.addEventListener(type, () => seen.push(type));
  return seen;
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe("HybridMediaElement", () => {
  it("plays local files natively and reports media element events", async () => {
    const { api, emit } = fakeApi();
    const media = new HybridMediaElement(api, fakeWebElement());
    const events = record(media, ["loadstart", "loadedmetadata", "canplay", "play", "playing"]);

    media.src = localUrl;
    expect(media.mode).toBe("native");
    expect(api.load).toHaveBeenCalledWith(localUrl, 1, 0);
    expect(media.readyState).toBe(0);

    await media.play();
    expect(api.play).not.toHaveBeenCalled();
    emit({ type: "loaded", token: 1, duration: 100, sampleRate: 44_100, channels: 2 });

    expect(media.duration).toBe(100);
    expect(media.readyState).toBe(4);
    expect(api.play).toHaveBeenCalledTimes(1);
    expect(media.paused).toBe(false);
    expect(events).toEqual(["loadstart", "play", "loadedmetadata", "canplay", "playing"]);
  });

  it("extrapolates the playhead between status updates and never moves it backwards", () => {
    const { api, emit, status } = fakeApi();
    const media = new HybridMediaElement(api, fakeWebElement());
    let now = 1000;
    vi.spyOn(performance, "now").mockImplementation(() => now);
    media.src = localUrl;
    emit({ type: "loaded", token: 1, duration: 100, sampleRate: 44_100, channels: 2 });
    void media.play();

    status({ token: 1, position: 10 });
    now += 500;
    expect(media.currentTime).toBeCloseTo(10.5);
    status({ token: 1, position: 10.48 });
    expect(media.currentTime).toBeCloseTo(10.5);
    now += 100;
    expect(media.currentTime).toBeCloseTo(10.58);
  });

  it("ignores events and status from a previous source", () => {
    const { api, emit, status } = fakeApi();
    const media = new HybridMediaElement(api, fakeWebElement());
    media.src = localUrl;
    media.src = `${localUrl}Mg`;
    emit({ type: "loaded", token: 1, duration: 50, sampleRate: 44_100, channels: 2 });
    status({ token: 1, position: 40 });

    expect(media.readyState).toBe(0);
    expect(media.currentTime).toBe(0);
  });

  it("seeks natively and confirms with seeked", () => {
    const { api, emit } = fakeApi();
    const media = new HybridMediaElement(api, fakeWebElement());
    const events = record(media, ["seeking", "seeked"]);
    media.src = localUrl;
    emit({ type: "loaded", token: 1, duration: 100, sampleRate: 44_100, channels: 2 });

    media.currentTime = 42;
    expect(media.seeking).toBe(true);
    expect(api.seek).toHaveBeenCalledWith(42);
    emit({ type: "seeked", token: 1, position: 42 });

    expect(media.seeking).toBe(false);
    expect(media.currentTime).toBe(42);
    expect(events).toEqual(["seeking", "seeked"]);
  });

  it("ends like a media element", () => {
    const { api, emit } = fakeApi();
    const media = new HybridMediaElement(api, fakeWebElement());
    const events = record(media, ["pause", "ended"]);
    media.src = localUrl;
    emit({ type: "loaded", token: 1, duration: 100, sampleRate: 44_100, channels: 2 });
    void media.play();

    emit({ type: "ended", token: 1, position: 100 });

    expect(media.ended).toBe(true);
    expect(media.paused).toBe(true);
    expect(media.currentTime).toBe(100);
    expect(events).toEqual(["pause", "ended"]);
  });

  it("falls back to the <audio> element when the engine cannot open the file", () => {
    const { api, emit } = fakeApi();
    const web = fakeWebElement();
    const media = new HybridMediaElement(api, web);
    media.src = localUrl;
    void media.play();

    emit({ type: "loadFailed", token: 1, code: "EUNSUPPORTED", message: "opus" });

    expect(media.mode).toBe("web");
    expect(web.src).toBe(localUrl);
    expect(web.play).toHaveBeenCalled();
    expect(api.unload).toHaveBeenCalled();

    // The same file goes straight to the <audio> element next time.
    media.src = localUrl;
    expect(media.mode).toBe("web");
    expect(api.load).toHaveBeenCalledTimes(1);
  });

  it("forwards <audio> events in web mode and sends volume to both paths", () => {
    const { api } = fakeApi();
    const web = fakeWebElement();
    const media = new HybridMediaElement(api, web);
    const events = record(media, ["timeupdate"]);
    media.src = "https://example.com/stream.mp3";
    web.dispatchEvent(new Event("timeupdate"));
    media.volume = 0.5;

    expect(media.mode).toBe("web");
    expect(events).toEqual(["timeupdate"]);
    expect(web.volume).toBe(0.5);
    expect(api.setDsp).toHaveBeenLastCalledWith(expect.objectContaining({ volume: 0.5 }));
  });
});
