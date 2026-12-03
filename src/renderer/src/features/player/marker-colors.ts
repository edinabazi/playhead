import type { MarkerColor } from "../../../../shared/library";

// Close to the hot cue colours DJs know from rekordbox and Serato.
export const markerColors: Array<{ id: MarkerColor; label: string; value: string }> = [
  { id: "yellow", label: "Yellow", value: "#ffff00" },
  { id: "orange", label: "Orange", value: "#ff9a1f" },
  { id: "red", label: "Red", value: "#ff4545" },
  { id: "pink", label: "Pink", value: "#ff5fc4" },
  { id: "purple", label: "Purple", value: "#a874ff" },
  { id: "blue", label: "Blue", value: "#3d8bff" },
  { id: "cyan", label: "Cyan", value: "#2fe0e0" },
  { id: "green", label: "Green", value: "#45e070" },
];

export function markerColorValue(color: MarkerColor | undefined): string {
  return markerColors.find((item) => item.id === color)?.value ?? markerColors[0].value;
}
