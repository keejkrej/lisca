import type { Html } from "@effect/ui/html";
import { VariationExcludeDialog, type VariationExcludePreviewState } from "@lisca/instrument";

export type AppAlignVariationExcludeDialogOptions<M> = {
  readonly state: VariationExcludePreviewState;
  readonly onApply: M;
  readonly onCancel: M;
  readonly onThresholdChange: (threshold: number) => M | undefined;
};

export function AppAlignVariationExcludeDialog<M>(
  h: Html.H<M>,
  options: AppAlignVariationExcludeDialogOptions<M>,
) {
  return VariationExcludeDialog(h, {
    key: "app-align-variation-exclude",
    state: options.state,
    onApply: options.onApply,
    onCancel: options.onCancel,
    onThresholdChange: options.onThresholdChange,
  });
}
