import type { AppUpdater } from "electron-updater";

type ChannelUpdater = Pick<AppUpdater, "allowDowngrade" | "allowPrerelease" | "channel">;

/**
 * Points electron-updater at the stable or beta feed.
 *
 * electron-updater's `channel` setter rejects `null` once a channel has been set
 * (ERR_UPDATER_INVALID_CHANNEL) and turns `allowDowngrade` on with every write.
 * Opting out therefore goes back to "latest" rather than null, and downgrades are
 * switched off again afterwards so stable users are never "updated" to an older
 * release.
 */
export function applyUpdateChannel(updater: ChannelUpdater, beta: boolean): void {
  updater.allowPrerelease = beta;
  if (beta) {
    updater.channel = "beta";
  } else if (updater.channel != null) {
    updater.channel = "latest";
  }
  updater.allowDowngrade = false;
}
