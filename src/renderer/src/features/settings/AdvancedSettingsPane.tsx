import { Switch } from "@/components/ui/switch";
import type { IconComponent } from "@/lib/icon-context";
import type {
  GeneralSettings,
  LibrarySettings,
  TelemetrySettings,
} from "../../../../shared/library";
import { SettingsFooter } from "./SettingsControls";
import type { AdvancedSettingsAction } from "./SettingsDialog";

type AdvancedAction = {
  id: AdvancedSettingsAction;
  title: string;
  description: string;
  icon: IconComponent;
};

export function AdvancedSettingsPane({
  actions,
  generalSettings,
  librarySettings,
  telemetrySettings,
  changed,
  pendingAction,
  loaderIcon: LoaderIcon,
  chevronRightIcon: ChevronRightIcon,
  onGeneralSettingsChange,
  onLibrarySettingsChange,
  onTelemetryChange,
  onReset,
  onSave,
  onRunAction,
}: {
  actions: AdvancedAction[];
  generalSettings: GeneralSettings;
  librarySettings: LibrarySettings;
  telemetrySettings: TelemetrySettings;
  changed: boolean;
  pendingAction: AdvancedSettingsAction | null;
  loaderIcon: IconComponent;
  chevronRightIcon: IconComponent;
  onGeneralSettingsChange: (settings: GeneralSettings) => void;
  onLibrarySettingsChange: (settings: LibrarySettings) => void;
  onTelemetryChange: (settings: TelemetrySettings) => void;
  onReset: () => void;
  onSave: () => void;
  onRunAction: (action: AdvancedSettingsAction) => void;
}) {
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="thin-scrollbar min-h-0 flex-1 space-y-3 overflow-y-auto pb-20 pr-1">
        {actions.map((action) => {
          const ActionIcon = action.icon;
          const isPending = pendingAction === action.id;

          return (
            <button
              key={action.id}
              type="button"
              className="group flex w-full items-center justify-between gap-4 rounded-[22px] border border-white/10 bg-white/[0.035] p-4 text-left transition hover:bg-white/[0.065]"
              disabled={Boolean(pendingAction)}
              onClick={() => onRunAction(action.id)}
            >
              <span className="flex min-w-0 items-start gap-3">
                <span className="grid size-9 shrink-0 place-items-center rounded-[14px] bg-white/10 text-muted-foreground">
                  <ActionIcon size={17} strokeWidth={1.8} />
                </span>
                <span className="min-w-0 flex-1">
                  <span className="block text-[14px] font-semibold leading-5 text-foreground">
                    {action.title}
                  </span>
                  <span className="mt-1 block max-w-[460px] text-[12px] font-medium leading-4 text-muted-foreground">
                    {action.description}
                  </span>
                </span>
              </span>
              <span className="grid size-8 shrink-0 place-items-center rounded-full text-muted-foreground transition group-hover:text-foreground">
                {isPending ? (
                  <LoaderIcon size={16} strokeWidth={1.8} className="animate-spin" />
                ) : (
                  <ChevronRightIcon size={17} strokeWidth={1.8} />
                )}
              </span>
            </button>
          );
        })}

        <div className="rounded-[22px] border border-white/10 bg-white/[0.035] p-4">
          <div className="flex items-center justify-between gap-4">
            <div>
              <h4 className="text-[14px] font-semibold leading-5 text-foreground">
                Receive beta updates
              </h4>
              <p className="mt-1 max-w-[460px] text-[12px] font-medium leading-4 text-muted-foreground">
                Opt in to Playhead 1.0 beta builds (the new native Rust rewrite). macOS is tested;
                Windows and Linux beta builds haven&apos;t been tested yet. Spot something off?{" "}
                <a
                  className="text-foreground underline underline-offset-2"
                  href="https://github.com/edinabazi/playhead/issues/new?template=beta-bug.yml"
                  target="_blank"
                  rel="noreferrer"
                >
                  Report it on GitHub
                </a>
                .
              </p>
            </div>
            <Switch
              checked={generalSettings.betaUpdates}
              onCheckedChange={(betaUpdates) =>
                onGeneralSettingsChange({ ...generalSettings, betaUpdates })
              }
            />
          </div>
        </div>

        <div className="rounded-[22px] border border-white/10 bg-white/[0.035] p-4">
          <div className="flex items-center justify-between gap-4">
            <div>
              <h4 className="text-[14px] font-semibold leading-5 text-foreground">
                Rescan on launch
              </h4>
              <p className="mt-1 max-w-[460px] text-[12px] font-medium leading-4 text-muted-foreground">
                Refresh watched folders each time Playhead opens.
              </p>
            </div>
            <Switch
              checked={librarySettings.rescanOnLaunch}
              onCheckedChange={(rescanOnLaunch) =>
                onLibrarySettingsChange({ ...librarySettings, rescanOnLaunch })
              }
            />
          </div>
        </div>

        <div className="rounded-[22px] border border-white/10 bg-white/[0.035] p-4">
          <div className="flex items-center justify-between gap-4">
            <div>
              <h4 className="text-[14px] font-semibold leading-5 text-foreground">
                Share anonymous usage
              </h4>
              <p className="mt-1 max-w-[460px] text-[12px] font-medium leading-4 text-muted-foreground">
                Send anonymous product events like app opens and feature use. Turn this off at any
                time. Playhead never sends file paths, track names, artists, albums, artwork, or
                library contents.
              </p>
            </div>
            <Switch
              checked={telemetrySettings.enabled}
              onCheckedChange={(enabled) => onTelemetryChange({ ...telemetrySettings, enabled })}
            />
          </div>
        </div>
      </div>

      <SettingsFooter
        status={
          changed
            ? "Changes will apply after saving."
            : "Advanced settings are up to date."
        }
        changed={changed}
        onReset={onReset}
        onSave={onSave}
      />
    </div>
  );
}
