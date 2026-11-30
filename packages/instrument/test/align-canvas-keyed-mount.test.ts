import { UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import type { AlignGridState } from "@lisca/contracts";
import type { FrameResult } from "@lisca/utils";
import { Schema } from "effect";
import { afterEach, describe, expect, it } from "vite-plus/test";

import { AlignCanvas } from "../src/align/align-canvas";
import { LabelCreationDialog } from "../src/annotate/label-creation-dialog";
import { cleanupMounted, clickElement, flushMicrotasks, mountTest } from "./render-helper";

afterEach(cleanupMounted);

const SAMPLE_GRID: AlignGridState = {
  enabled: true,
  shape: "square",
  tx: 10,
  ty: 10,
  rotation: 0,
  spacingA: 40,
  spacingB: 40,
  patternWidth: 20,
  patternHeight: 20,
  opacity: 0.7,
};

const SAMPLE_FRAME: FrameResult = {
  width: 64,
  height: 64,
  pixels: new Uint8Array(64 * 64),
  pixelType: "uint8",
  contrastDomain: { min: 0, max: 255 },
  suggestedContrast: { min: 0, max: 255 },
  appliedContrast: { min: 0, max: 255 },
};

describe("Instrument Effect UI bugfix regressions", () => {
  it("keeps the mounted stage and canvas elements intact when AlignCanvas transitions from emptyText to loaded frame", async () => {
    const Msg = UiSchema.TaggedEnum({ LoadFrame: {} });
    const Host = Html.component({
      name: "AlignCanvasTransitionHost",
      model: Schema.Struct({ loaded: Schema.Boolean }),
      message: Msg,
    }).make({
      init: () => ({ loaded: false }),
      update: { LoadFrame: ($) => $.evolve({ loaded: true }) },
      view: (h, model) =>
        h.div.children(
          h.button
            .attr("type", "button")
            .attr("data-testid", "load-frame")
            .on("click", Msg.LoadFrame())
            .children("Load"),
          AlignCanvas(h, {
            frame: model.loaded ? SAMPLE_FRAME : null,
            grid: SAMPLE_GRID,
            emptyText: "Pick a source to start",
          }),
        ),
    });

    const view = await mountTest(Host, {});
    await flushMicrotasks();

    const initialStage = view.container.querySelector("[data-align-canvas-stage]");
    const initialFrameCanvas = view.container.querySelector('canvas[data-layer="frame"]');
    const initialOverlayCanvas = view.container.querySelector('canvas[data-layer="overlay"]');
    expect(initialStage).not.toBeNull();
    expect(initialFrameCanvas).not.toBeNull();
    expect(initialOverlayCanvas).not.toBeNull();

    clickElement(view.container.querySelector('[data-testid="load-frame"]')!);
    await flushMicrotasks();

    expect(view.container.querySelector("[data-align-canvas-stage]")).toBe(initialStage);
    expect(view.container.querySelector('canvas[data-layer="frame"]')).toBe(initialFrameCanvas);
    expect(view.container.querySelector('canvas[data-layer="overlay"]')).toBe(initialOverlayCanvas);
  });

  it("disables Save in LabelCreationDialog when workspacePath is null", async () => {
    const Msg = UiSchema.TaggedEnum({ Ignored: {} });
    const Host = Html.component({
      name: "LabelDialogNullWorkspaceHost",
      model: Schema.Struct({}),
      message: Msg,
    }).make({
      init: () => ({}),
      update: { Ignored: ($) => $.model },
      view: (h) =>
        LabelCreationDialog(h, {
          open: true,
          error: null,
          labels: [],
          workspacePath: null,
          onOpenChange: () => Msg.Ignored(),
          onSave: () => Msg.Ignored(),
        }),
    });

    await mountTest(Host, {});
    await flushMicrotasks();

    const saveButton = [...document.querySelectorAll("button")].find((button) =>
      button.textContent?.includes("Save"),
    );
    expect(saveButton).toBeTruthy();
    expect(saveButton?.disabled).toBe(true);
  });
});
