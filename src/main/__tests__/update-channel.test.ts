// @vitest-environment node
import { AppUpdater } from "electron-updater/out/AppUpdater";
import { describe, expect, it } from "vitest";
import { applyUpdateChannel } from "../update-channel";

type FakeUpdater = {
  _channel: string | null;
  allowDowngrade: boolean;
  allowPrerelease: boolean;
  channel: string | null;
};

// Borrows electron-updater's real `channel` accessor so the test sees its quirks:
// it throws on null once set and flips allowDowngrade on with every write.
function createUpdater(): FakeUpdater {
  const updater = { _channel: null, allowDowngrade: false, allowPrerelease: false } as FakeUpdater;
  const descriptor = Object.getOwnPropertyDescriptor(AppUpdater.prototype, "channel");
  if (!descriptor) throw new Error("electron-updater no longer defines a channel accessor");
  Object.defineProperty(updater, "channel", descriptor);
  return updater;
}

describe("applyUpdateChannel", () => {
  it("leaves the channel unset for stable users who never opted in", () => {
    const updater = createUpdater();
    applyUpdateChannel(updater, false);
    expect(updater.channel).toBeNull();
    expect(updater.allowPrerelease).toBe(false);
    expect(updater.allowDowngrade).toBe(false);
  });

  it("moves opted-in users to the beta channel with prereleases", () => {
    const updater = createUpdater();
    applyUpdateChannel(updater, true);
    expect(updater.channel).toBe("beta");
    expect(updater.allowPrerelease).toBe(true);
    expect(updater.allowDowngrade).toBe(false);
  });

  it("returns to the stable channel when beta is turned off again", () => {
    const updater = createUpdater();
    applyUpdateChannel(updater, true);
    expect(() => applyUpdateChannel(updater, false)).not.toThrow();
    expect(updater.channel).toBe("latest");
    expect(updater.allowPrerelease).toBe(false);
    expect(updater.allowDowngrade).toBe(false);
  });

  it("keeps downgrades off across repeated checks", () => {
    const updater = createUpdater();
    for (const beta of [true, true, false, false, true]) {
      applyUpdateChannel(updater, beta);
      expect(updater.allowDowngrade).toBe(false);
    }
  });
});
