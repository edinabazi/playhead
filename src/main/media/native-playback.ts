import type { WebContents } from "electron";
import { electron } from "../electron";
import { loadNativeModule, type NativePlayer } from "../native/native";
import type { NativeDspSettings, NativePlaybackEvent } from "../../shared/native";

const { app, ipcMain } = electron;

const playingStatusIntervalMs = 33;
const idleStatusIntervalMs = 250;

let player: NativePlayer | null = null;
let owner: WebContents | null = null;
let statusTimer: ReturnType<typeof setTimeout> | null = null;
let loadedToken = 0;

function decodeMediaUrl(url: string): string | null {
  try {
    const parsed = new URL(url);
    if (parsed.protocol !== "playhead-media:" || parsed.host !== "audio") return null;
    return Buffer.from(parsed.pathname.slice(1), "base64url").toString("utf8");
  } catch {
    return null;
  }
}

function send(channel: string, payload: unknown): void {
  if (owner && !owner.isDestroyed()) owner.send(channel, payload);
}

function ensurePlayer(): NativePlayer | null {
  if (player) return player;
  const native = loadNativeModule();
  if (!native) return null;
  try {
    player = new native.NativePlayer();
  } catch (error) {
    console.warn("Native playback unavailable; using Chromium playback.", error);
    return null;
  }
  player.setEventListener((json) => {
    let event: NativePlaybackEvent;
    try {
      event = JSON.parse(json) as NativePlaybackEvent;
    } catch {
      return;
    }
    if (event.type === "outputFailed") console.warn("Native audio output failed", event.message);
    send("native-playback:event", event);
    scheduleStatus(0);
  });
  return player;
}

/** Pushes status to the renderer: often while playing, slowly while paused, not at all unloaded. */
function scheduleStatus(delay: number): void {
  if (statusTimer) clearTimeout(statusTimer);
  statusTimer = setTimeout(pushStatus, delay);
}

function pushStatus(): void {
  statusTimer = null;
  if (!player || loadedToken === 0) return;
  const status = player.status();
  send("native-playback:status", status);
  scheduleStatus(status.playing ? playingStatusIntervalMs : idleStatusIntervalMs);
}

export function isNativePlaybackAvailable(): boolean {
  return ensurePlayer() !== null;
}

export function registerNativePlaybackIpc(): void {
  ipcMain.on("native-playback:available", (event) => {
    event.returnValue = isNativePlaybackAvailable();
  });
  ipcMain.on("native-playback:load", (event, url: string, token: number, position: number) => {
    const target = ensurePlayer();
    if (!target) return;
    owner = event.sender;
    const path = decodeMediaUrl(url);
    if (!path) {
      send("native-playback:event", {
        type: "loadFailed",
        token,
        code: "EUNSUPPORTED",
        message: "Not a local media URL",
      } satisfies NativePlaybackEvent);
      return;
    }
    loadedToken = token;
    target.load(path, token, position);
    scheduleStatus(0);
  });
  ipcMain.on("native-playback:play", () => {
    player?.play();
    scheduleStatus(0);
  });
  ipcMain.on("native-playback:pause", () => {
    player?.pause();
    scheduleStatus(0);
  });
  ipcMain.on("native-playback:seek", (_event, seconds: number) => {
    player?.seek(seconds);
    scheduleStatus(0);
  });
  ipcMain.on("native-playback:set-rate", (_event, rate: number, preservePitch: boolean) => {
    player?.setRate(rate, preservePitch);
  });
  ipcMain.on("native-playback:unload", () => {
    loadedToken = 0;
    player?.unload();
  });
  ipcMain.on("native-playback:set-dsp", (_event, settings: NativeDspSettings) => {
    // Settings can arrive before the first load; creating the player early is cheap.
    ensurePlayer()?.setDsp(settings);
  });

  app.on("will-quit", () => {
    if (statusTimer) clearTimeout(statusTimer);
    player?.setEventListener(null);
    player?.dispose();
    player = null;
  });
}
