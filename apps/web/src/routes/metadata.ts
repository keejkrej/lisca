import { Html } from "@effect/ui/html";
import { AppShell } from "@lisca/ui/shell";
import { Schema } from "effect";

import { MetadataFields } from "../components/metadata-fields";
import { MetadataSamples } from "../components/metadata-samples";
import { AppLeft } from "../components/app-left";
import { AppMetadataActions } from "../components/app-metadata-actions";
import { AppRightPanel } from "../components/app-right-panel";
import { AppTopBar } from "../components/app-top-bar";

export const MetadataPage = Html.component({
  name: "MetadataPage",
  props: Schema.Struct({}),
  model: Schema.Struct({}),
  message: Schema.Never,
}).make({
  init: () => ({}),
  update: ($) => $.model,
  view: (h) =>
    AppShell(h, {
      key: "metadata-shell",
      left: AppLeft(h),
      leftWidthClass: "w-rail",
      topBar: AppTopBar(h),
      main: AppShell.MainScroll(h, {
        key: "metadata-scroll",
        contentClass: "max-w-[52rem] items-center gap-10 px-4 py-6 md:px-12 md:py-10",
        children: [
          MetadataFields(h, { key: "metadata-fields" }),
          MetadataSamples(h, { key: "metadata-samples" }),
        ],
      }),
      right: AppRightPanel(h, {
        children: AppMetadataActions(h, { key: "metadata-actions" }),
      }),
      rightWidthClass: "w-rail",
    }),
});
