import type { Html } from "@effect/ui/html";
import type { ContrastWindow } from "@lisca/contracts";
import { ContrastControl, RoiFrameNavigation, type RoiFrameSelection } from "@lisca/instrument";

import type { AppAnnotateNavSnapshot } from "../state/app-annotate-page-selectors";

export type AppAnnotateNavOptions<M> = {
  readonly nav: AppAnnotateNavSnapshot;
  readonly standard?: boolean | undefined;
  readonly onSelectionChange: (patch: Partial<RoiFrameSelection>) => M;
  readonly onContrastChange: (
    contrast: ContrastWindow | null,
    meta?: { readonly lock?: boolean },
  ) => M;
  readonly onContrastLockedChange: (locked: boolean) => M;
};

export function AppAnnotateNav<M>(h: Html.H<M>, options: AppAnnotateNavOptions<M>) {
  const { nav, standard } = options;

  return [
    RoiFrameNavigation(h, {
      key: standard ? "annotate-nav-standard" : "annotate-nav-expert",
      standard,
      position: nav.position,
      scan: nav.scan,
      sectionAppearance: "rail",
      selection: nav.selection,
      onSelectionChange: options.onSelectionChange,
    }),
    ContrastControl(h, {
      key: standard ? "annotate-contrast-standard" : "annotate-contrast-expert",
      ariaLabel: "Contrast",
      contrast: nav.contrast,
      contrastLocked: nav.contrastLocked,
      disabled: !nav.frame,
      frame: nav.frame,
      role: "region",
      sectionAppearance: "rail",
      sectionClassName: "min-h-0 shrink-0",
      sectionContentClassName: "flex min-h-0 flex-col",
      onContrastChange: options.onContrastChange,
      onContrastLockedChange: options.onContrastLockedChange,
    }),
  ];
}
