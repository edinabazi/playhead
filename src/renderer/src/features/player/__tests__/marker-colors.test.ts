import { describe, expect, it } from "vitest";
import type { MarkerColor } from "../../../../../shared/library";
import { markerColors, markerColorValue } from "../marker-colors";

describe("markerColorValue", () => {
  it("uses the chosen colour and falls back to yellow", () => {
    expect(markerColorValue("blue")).toBe(markerColors.find((c) => c.id === "blue")?.value);
    // Markers saved before colours existed have none.
    expect(markerColorValue(undefined)).toBe("#ffff00");
    expect(markerColorValue("teal" as MarkerColor)).toBe("#ffff00");
  });
});
