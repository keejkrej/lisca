import { applySmartSegmentMask, maskMaxValue } from "@lisca/utils";

export type SmartMaskCommit =
  | {
      readonly ok: true;
      readonly mask: Uint8Array;
      readonly history: ReadonlyArray<Uint8Array>;
    }
  | { readonly ok: false; readonly notice: string };

export type SmartMaskInput = {
  readonly currentMask: Uint8Array;
  readonly history: ReadonlyArray<Uint8Array>;
  readonly labels: ReadonlyArray<{ readonly id: string }>;
  readonly activeLabelId: string | null;
  readonly width: number;
  readonly height: number;
  readonly binary: Uint8Array;
};

/**
 * Commit a raw 0/1 Smart-segment kernel result to the active annotation class.
 *
 * The result never replaces the whole multi-class mask. The active class is
 * cleared and repainted from the prediction; other classes and untouched pixels
 * are preserved, and the previous mask is pushed onto the undo history.
 */
export function commitSmartMask(input: SmartMaskInput): SmartMaskCommit {
  const pixels = input.width * input.height;
  if (
    !Number.isInteger(input.width) ||
    !Number.isInteger(input.height) ||
    input.width <= 0 ||
    input.height <= 0 ||
    input.binary.length !== pixels
  ) {
    return { ok: false, notice: "Smart mask pixels are invalid." };
  }
  const activeIndex =
    input.activeLabelId === null
      ? -1
      : input.labels.findIndex((label) => label.id === input.activeLabelId);
  if (activeIndex < 0) {
    return { ok: false, notice: "Select a label before Smart segment." };
  }
  // Iterate, do not spread: a 1e6-pixel ROI overflows the argument limit.
  if (maskMaxValue(input.binary) > 1) {
    return { ok: false, notice: "Smart mask classes are invalid." };
  }
  const base = input.currentMask.length === pixels ? input.currentMask : new Uint8Array(pixels);
  const mask = applySmartSegmentMask(base, input.binary, activeIndex + 1);
  const history = [...input.history, base].slice(-20);
  return { ok: true, mask, history };
}
