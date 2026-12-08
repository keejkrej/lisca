import type { ContrastWindow } from "@lisca/contracts";

import { defaultContrastDomain, type FrameResult } from "./frame";

export type DerivedContrastUiState = {
  contrastDomain: ContrastWindow;
  contrastMin: number;
  contrastMax: number;
};

export type DerivedContrastControlState = {
  domain: ContrastWindow;
  autoContrast: ContrastWindow;
  suggestedContrast: ContrastWindow;
  value: ContrastWindow;
};

function contrastDomainForFrame(frame: FrameResult | null): ContrastWindow {
  if (!frame) return defaultContrastDomain(undefined);
  return frame.contrastDomain ?? defaultContrastDomain(frame.pixelType);
}

export function deriveAutoContrast(frame: FrameResult | null): ContrastWindow {
  const domain = contrastDomainForFrame(frame);
  return frame?.appliedContrast ?? frame?.suggestedContrast ?? { min: domain.min, max: domain.max };
}

/**
 * Contrast window to request for a frame that is not the one on screen.
 *
 * Unlocked viewers follow each frame's raw intensity domain, so a manual window is
 * dropped on every frame change (`null` = ask the server for the domain). Locking pins
 * the window: the manual one when the user set it, else whatever the outgoing
 * frame was displayed with, which is the window they pressed Lock on.
 */
export function contrastForFrameChange(
  contrast: ContrastWindow | null,
  contrastLocked: boolean,
  currentFrame: FrameResult | null,
): ContrastWindow | null {
  if (!contrastLocked) return null;
  return contrast ?? deriveAutoContrast(currentFrame);
}

const AUTO_CONTRAST_SAMPLE_SIZE = 2048;

/**
 * Compute an opt-in 0.1%–99.9% subsampled display contrast window from raw pixels.
 *
 * Mirrors `crates/lisca/src/image_source/contrast.rs`. Falls back to `domain`
 * when pixels are empty or uniform so degenerate frames keep a valid range.
 */
export function computeAutoContrast(
  pixels: Uint16Array | Uint8Array | null | undefined,
  domain: ContrastWindow,
): ContrastWindow {
  if (!pixels || pixels.length === 0) return domain;
  const sampleLength = Math.min(pixels.length, AUTO_CONTRAST_SAMPLE_SIZE);
  const sample = new Array<number>(sampleLength);
  if (pixels.length <= AUTO_CONTRAST_SAMPLE_SIZE) {
    for (let i = 0; i < pixels.length; i++) sample[i] = pixels[i]!;
  } else {
    const step = pixels.length / AUTO_CONTRAST_SAMPLE_SIZE;
    for (let i = 0; i < AUTO_CONTRAST_SAMPLE_SIZE; i++) {
      sample[i] = pixels[Math.min(pixels.length - 1, Math.floor(i * step))]!;
    }
  }
  sample.sort((a, b) => a - b);
  const last = sample.length - 1;
  const rawMin = sample[Math.floor(0.001 * last)]!;
  const rawMax = sample[Math.floor(0.999 * last)]!;
  if (rawMax <= rawMin) return domain;
  const min = Math.max(domain.min, Math.min(rawMin, domain.max - 1));
  const max = Math.min(domain.max, Math.max(rawMax, min + 1));
  return { min, max };
}

export function deriveContrastUiState(
  frame: FrameResult,
  contrast: ContrastWindow | null,
): DerivedContrastUiState {
  const domain = contrastDomainForFrame(frame);
  const autoContrast = deriveAutoContrast(frame);
  return {
    contrastDomain: domain,
    contrastMin: contrast?.min ?? autoContrast.min,
    contrastMax: contrast?.max ?? autoContrast.max,
  };
}

export function deriveContrastControlState(
  frame: FrameResult | null,
  contrast: ContrastWindow | null,
): DerivedContrastControlState {
  const domain = contrastDomainForFrame(frame);
  const autoContrast = deriveAutoContrast(frame);
  const suggestedContrast = frame?.suggestedContrast ?? autoContrast;
  const value = contrast ?? autoContrast;
  return {
    domain,
    autoContrast,
    suggestedContrast,
    value,
  };
}
