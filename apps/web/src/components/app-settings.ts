import type { Html } from "@effect/ui/html";
import { InferenceSettingsPanel } from "@lisca/instrument";
import { ShellSettingsDialog } from "@lisca/ui/shell";

export type AppSettingsOptions = {
  readonly key?: string | undefined;
};

/** LiSCA settings: updates, label-free inference, and local agent access. */
export function AppSettings<M>(h: Html.H<M>, options?: AppSettingsOptions) {
  return ShellSettingsDialog(h, {
    key: options?.key ?? "app-settings",
    inferenceSlot: InferenceSettingsPanel(h, {
      key: "app-inference-settings",
      props: {},
    }),
    productName: "LiSCA",
    triggerVariant: "outline",
  });
}
