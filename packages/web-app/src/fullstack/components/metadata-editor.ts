import { Component, Subscription } from "@effect/ui";
import { Html } from "@effect/ui/html";
import {
  ASSAY_CHOICE_LABEL,
  assayUsesBindingDetect,
  assayUsesSkipSegment,
  BINDING_DEFAULT_BOX_SIZE,
  BINDING_DEFAULT_MIN_GRADIENT,
} from "@lisca/client/app-assay-json";
import {
  ASSAY_TYPE,
  ENABLED_APP_ASSAY_IDS,
  type AppAssayId,
} from "@lisca/client/app/assay-document";
import { collectAssayPositions } from "@lisca/client/app/sample-positions";
import { formatResolvedPreview } from "@lisca/client/app/position-index";
import { Button } from "@lisca/ui/button";
import { Field, FieldLabel } from "@lisca/ui/field";
import { Input } from "@lisca/ui/input";
import { Option, Schema, Stream } from "effect";
import { AsyncResult } from "effect/reactivity";

import { CreateHostDirectory, ListHostDirectory, SaveAssay } from "../commands";
import {
  emptyMetadataForm,
  formFromDocument,
  formToJson,
  formWithAssayId,
  formWithDataSourcePath,
  parentPathOf,
  positionCatalogFromInspection,
  sourceDescriptorFromForm,
  validateForm,
} from "../metadata";
import { MetadataMessage, PickerModeSchema } from "../messages";
import { ReadSourceInspection } from "../queries";
import {
  AssayDocumentSchema,
  HostEntrySchema,
  MetadataFormSchema,
  type HostEntry,
  type MetadataForm,
} from "../types";
import { MetadataSampleRow } from "./sample-row";

const PickerStateSchema = Schema.NullOr(
  Schema.Struct({
    mode: PickerModeSchema,
    path: Schema.NullOr(Schema.String),
    parent: Schema.NullOr(Schema.String),
    entries: Schema.Array(HostEntrySchema),
    loading: Schema.Boolean,
    error: Schema.NullOr(Schema.String),
    newFolderName: Schema.String,
  }),
);

const EditorModel = Schema.Struct({
  form: MetadataFormSchema,
  savedJson: Schema.String,
  status: Schema.Literals(["idle", "saving", "saved", "error"]),
  notice: Schema.String,
  errors: Schema.Array(Schema.String),
  picker: PickerStateSchema,
  watchCount: Schema.Number,
  nextSample: Schema.Number,
});

type EditorModel = typeof EditorModel.Type;

const initialForm = (
  workspacePath: string,
  document: typeof AssayDocumentSchema.Type,
): MetadataForm =>
  document.summary === null ? emptyMetadataForm(workspacePath) : formFromDocument(document);

const initialNotice = (document: typeof AssayDocumentSchema.Type): string => {
  if (document.json.trim() === "") {
    return "No assay.json in this workspace yet. Fill in Metadata and save to create it.";
  }
  if (!document.valid) {
    return "assay.json could not be read completely. Fix the file before editing it here.";
  }
  return "";
};

const setField = (form: MetadataForm, patch: Partial<MetadataForm>): MetadataForm => ({
  ...form,
  ...patch,
});

const updateAnalysis = (
  form: MetadataForm,
  patch: {
    readonly skipSegment?: boolean;
    readonly minGradient?: number;
    readonly boxSize?: number;
  },
): MetadataForm => ({
  ...form,
  analysis: { ...(form.analysis ?? {}), ...patch },
});

const withSample = (
  form: MetadataForm,
  id: string,
  patch: (sample: MetadataForm["samples"][number]) => MetadataForm["samples"][number],
): MetadataForm => ({
  ...form,
  samples: form.samples.map((sample) => (sample.id === id ? patch(sample) : sample)),
});

const asAssayId = (value: string): AppAssayId | null =>
  (ENABLED_APP_ASSAY_IDS as ReadonlyArray<string>).includes(value) ? (value as AppAssayId) : null;

const visiblePickerEntries = (
  mode: typeof PickerModeSchema.Type,
  entries: ReadonlyArray<HostEntry>,
): ReadonlyArray<HostEntry> => {
  if (mode === "workspace" || mode === "folder") {
    return entries.filter((entry) => entry.isDirectory);
  }
  const extension = mode === "nd2_file" ? ".nd2" : ".czi";
  return entries.filter(
    (entry) => entry.isDirectory || entry.name.toLowerCase().endsWith(extension),
  );
};

export const MetadataEditorNoDeps = Html.component({
  name: "MetadataEditor",
  props: Schema.Struct({
    workspacePath: Schema.String,
    document: AssayDocumentSchema,
  }),
  model: EditorModel,
  message: MetadataMessage,
  queries: {
    source: {
      query: ReadSourceInspection,
      args: ({ model }) => {
        const source = sourceDescriptorFromForm(model.form);
        return source === undefined
          ? undefined
          : {
              kind: source.kind,
              path: source.path,
              subfolderTemplate: source.subfolderTemplate ?? null,
              filenameTemplate: source.filenameTemplate ?? null,
            };
      },
    },
  },
}).make({
  init: ($) => {
    const form = initialForm($.props.workspacePath, $.props.document);
    return {
      form,
      savedJson: formToJson(form),
      status: "idle",
      notice: initialNotice($.props.document),
      errors: [...$.props.document.errors],
      picker: null,
      watchCount: 0,
      nextSample: form.samples.length,
    };
  },
  update: {
    ChangedName: ($, { value }) => $.evolve({ form: setField($.model.form, { name: value }) }),
    ChangedAssayType: ($, { value }) => {
      const assayId = asAssayId(value);
      if (assayId === null) return $.model;
      return $.evolve({ form: formWithAssayId($.model.form, assayId) });
    },
    ChangedDataSourcePath: ($, { value }) =>
      $.evolve({ form: formWithDataSourcePath($.model.form, value) }),
    ChangedWorkspacePath: ($, { value }) =>
      $.evolve({ form: setField($.model.form, { workspacePath: value }) }),
    ChangedInterval: ($, { value }) => {
      const parsed = value.trim() === "" ? null : Number(value);
      return $.evolve({
        form: setField($.model.form, {
          intervalValue: parsed === null || Number.isNaN(parsed) ? null : parsed,
        }),
      });
    },
    ChangedIntervalUnit: ($, { value }) => {
      if (value !== "second" && value !== "minute" && value !== "hour") return $.model;
      return $.evolve({ form: setField($.model.form, { intervalUnit: value }) });
    },
    ChangedSegmentationChannel: ($, { value }) =>
      $.evolve({ form: setField($.model.form, { segmentationChannel: value }) }),
    ChangedSignalChannel: ($, { value }) =>
      $.evolve({ form: setField($.model.form, { signalChannel: value }) }),
    ChangedSkipSegment: ($, { checked }) =>
      $.evolve({ form: updateAnalysis($.model.form, { skipSegment: checked }) }),
    ChangedMinGradient: ($, { value }) => {
      const parsed = Number(value);
      if (value.trim() === "") {
        return $.evolve({
          form: updateAnalysis($.model.form, { minGradient: BINDING_DEFAULT_MIN_GRADIENT }),
        });
      }
      return Number.isFinite(parsed) && parsed >= 0
        ? $.evolve({ form: updateAnalysis($.model.form, { minGradient: parsed }) })
        : $.model;
    },
    ChangedBoxSize: ($, { value }) => {
      const parsed = Number(value);
      if (value.trim() === "") {
        return $.evolve({
          form: updateAnalysis($.model.form, { boxSize: BINDING_DEFAULT_BOX_SIZE }),
        });
      }
      return Number.isInteger(parsed) && parsed >= 3 && parsed % 2 === 1
        ? $.evolve({ form: updateAnalysis($.model.form, { boxSize: parsed }) })
        : $.model;
    },

    AddedSample: ($) => {
      const id = `sample:${$.model.nextSample}`;
      return $.evolve({
        form: {
          ...$.model.form,
          samples: [
            ...$.model.form.samples,
            { id, name: "", positions: "", segmentation: "", signal: "" },
          ],
        },
        nextSample: $.model.nextSample + 1,
      });
    },
    RemovedSample: ($, { id }) => {
      if ($.model.form.samples.length <= 1) return $.model;
      return $.evolve({
        form: {
          ...$.model.form,
          samples: $.model.form.samples.filter((sample) => sample.id !== id),
        },
      });
    },
    ChangedSampleName: ($, { id, value }) =>
      $.evolve({ form: withSample($.model.form, id, (sample) => ({ ...sample, name: value })) }),
    ChangedSamplePositions: ($, { id, positions }) =>
      $.evolve({
        form: withSample($.model.form, id, (sample) => ({ ...sample, positions })),
      }),
    ChangedSampleSegmentation: ($, { id, value }) =>
      $.evolve({
        form: withSample($.model.form, id, (sample) => ({ ...sample, segmentation: value })),
      }),
    ChangedSampleSignal: ($, { id, value }) =>
      $.evolve({ form: withSample($.model.form, id, (sample) => ({ ...sample, signal: value })) }),

    OpenedPicker: ($, { mode }) => {
      const start =
        mode === "workspace"
          ? $.model.form.workspacePath.trim() === ""
            ? null
            : $.model.form.workspacePath
          : $.model.form.dataPath.trim() === ""
            ? null
            : parentPathOf($.model.form.dataPath);
      return $.evolve({
        picker: {
          mode,
          path: start,
          parent: start === null ? null : parentPathOf(start),
          entries: [],
          loading: true,
          error: null,
          newFolderName: "",
        },
      }).run(ListHostDirectory.make({ path: start }));
    },
    ClosedPicker: ($) => $.evolve({ picker: null }),
    DirectoryRequested: ($, { path }) => {
      const picker = $.model.picker;
      if (picker === null) return $.model;
      return $.evolve({
        picker: { ...picker, path, loading: true, error: null },
      }).run(ListHostDirectory.make({ path }));
    },
    DirectoryListed: ($, { directory }) => {
      const picker = $.model.picker;
      if (picker === null) return $.model;
      return $.evolve({
        picker: {
          ...picker,
          path: directory.path,
          parent: directory.parent,
          entries: directory.entries,
          loading: false,
          error: null,
        },
      });
    },
    DirectoryFailed: ($, { reason }) => {
      const picker = $.model.picker;
      if (picker === null) return $.model;
      return $.evolve({ picker: { ...picker, loading: false, error: reason } });
    },
    PickerEntryClicked: ($, { entry }) => {
      const picker = $.model.picker;
      if (picker === null) return $.model;
      if (entry.isDirectory) {
        return $.evolve({
          picker: { ...picker, path: entry.path, loading: true, error: null },
        }).run(ListHostDirectory.make({ path: entry.path }));
      }
      if (picker.mode === "workspace" || picker.mode === "folder") return $.model;
      return $.evolve({
        form: formWithDataSourcePath($.model.form, entry.path),
        picker: null,
      });
    },
    PickerFolderConfirmed: ($) => {
      const picker = $.model.picker;
      if (picker === null || picker.path === null) return $.model;
      if (picker.mode === "workspace") {
        return $.evolve({
          form: setField($.model.form, { workspacePath: picker.path }),
          picker: null,
        });
      }
      if (picker.mode === "folder") {
        return $.evolve({
          form: formWithDataSourcePath($.model.form, picker.path),
          picker: null,
        });
      }
      return $.evolve({ picker: null });
    },
    ChangedNewFolderName: ($, { value }) => {
      const picker = $.model.picker;
      return picker === null ? $.model : $.evolve({ picker: { ...picker, newFolderName: value } });
    },
    NewFolderRequested: ($) => {
      const picker = $.model.picker;
      if (picker === null || picker.path === null || picker.newFolderName.trim() === "") {
        return $.model;
      }
      return $.evolve({
        picker: { ...picker, loading: true, error: null },
      }).run(
        CreateHostDirectory.make({
          parentPath: picker.path,
          name: picker.newFolderName.trim(),
        }),
      );
    },
    DirectoryCreated: ($, { path }) => {
      const picker = $.model.picker;
      if (picker === null) return $.model;
      return $.evolve({
        picker: { ...picker, path, loading: true, newFolderName: "", error: null },
      }).run(ListHostDirectory.make({ path }));
    },

    RequestedSave: ($) => {
      const form = $.model.form;
      const errors = validateForm(form);
      if (errors.length > 0) {
        return $.evolve({ status: "error", notice: "Metadata needs attention.", errors });
      }
      return $.evolve({ status: "saving", notice: "Saving assay.json…", errors: [] }).run(
        SaveAssay.make({ workspacePath: form.workspacePath, json: formToJson(form) }),
      );
    },
    SavedAssay: ($, { path }) =>
      $.evolve({
        status: "saved",
        notice: `Saved ${path}/assay.json.`,
        savedJson: formToJson($.model.form),
        errors: [],
      }),
    FailedSave: ($, { reason }) => $.evolve({ status: "error", notice: reason, errors: [] }),
    ResetForm: ($) => {
      const form = initialForm($.props.workspacePath, $.props.document);
      return $.evolve({
        form,
        savedJson: formToJson(form),
        status: "idle",
        notice: "Reloaded the saved assay.json.",
        errors: [...$.props.document.errors],
        picker: null,
      });
    },
    WorkspaceWatched: ($) => $.evolve({ watchCount: $.model.watchCount + 1 }),
  },
  // Client-only freshness: the server never runs Subscriptions. A 30 s tick is
  // enough to notice another stage writing the workspace while this page is open.
  subscriptions: () => [
    Subscription.make(
      "metadata-watch",
      Stream.tick("30 seconds").pipe(Stream.map(() => MetadataMessage.WorkspaceWatched())),
    ),
  ],
  view: (h, model) => {
    const source = AsyncResult.match(h.queries.source, {
      onInitial: () => ({ catalog: null, error: null as string | null }),
      onFailure: (failure) => ({
        catalog: null,
        error: Option.match(AsyncResult.error(failure), {
          onNone: () => "The source could not be inspected.",
          onSome: (error) => error.reason,
        }),
      }),
      onSuccess: ({ value }) => ({
        catalog: positionCatalogFromInspection(value),
        error: null,
      }),
    });
    const catalog = source.catalog;
    const resolvedPreview =
      catalog === null
        ? `${model.form.samples.length} sample rows.`
        : formatResolvedPreview(
            collectAssayPositions({ samples: [...model.form.samples] }),
            catalog,
          );
    const dirty = formToJson(model.form) !== model.savedJson;
    const picker = model.picker;
    const entries = picker === null ? [] : visiblePickerEntries(picker.mode, picker.entries);
    const binding = assayUsesBindingDetect(model.form.assayId as AppAssayId | null);
    const skipSegment = assayUsesSkipSegment(model.form.assayId as AppAssayId | null);

    return h.div
      .class("flex w-full max-w-[860px] flex-col gap-6 px-4 py-6 md:px-10 md:py-10")
      .attr("data-testid", "metadata-editor")
      .children(
        h.header
          .class("flex flex-col gap-1")
          .children(
            h.p
              .class("text-xs uppercase tracking-wide text-muted-foreground")
              .children("LiSCA fullstack product"),
            h.h1.class("text-2xl font-semibold").children("Metadata"),
            h.p
              .class("text-sm text-muted-foreground")
              .children(
                "Edit the complete assay.json and save it through the native workspace operation.",
              ),
          ),

        h.section
          .class("flex flex-col gap-4 rounded-lg border border-border bg-paper p-4")
          .attr("data-testid", "metadata-fields")
          .children(
            h.div.class("grid gap-4 md:grid-cols-2").children(
              Field(h, { class: "gap-1" }).children(
                FieldLabel(h, { for: "app-name" }).children("Name"),
                Input(h, {
                  id: "app-name",
                  name: "assay-name",
                  ariaLabel: "Name",
                  value: model.form.name,
                  onInput: (value) => MetadataMessage.ChangedName({ value }),
                }),
              ),
              Field(h, { class: "gap-1" }).children(
                FieldLabel(h, { for: "app-assay-type" }).children("Assay type"),
                h.select
                  .id("app-assay-type")
                  .attr("name", "assay-type")
                  .attr("aria-label", "Assay type")
                  .value(model.form.assayId ?? ASSAY_TYPE.TRANSFECTION)
                  .on("change", ({ value }) => MetadataMessage.ChangedAssayType({ value }))
                  .children(
                    ENABLED_APP_ASSAY_IDS.map((assayId) =>
                      h.option
                        .attr("value", assayId)
                        .selected(model.form.assayId === assayId)
                        .children(ASSAY_CHOICE_LABEL[assayId]),
                    ),
                  ),
              ),
            ),

            Field(h, { class: "gap-1" }).children(
              FieldLabel(h, { for: "app-source" }).children("Source"),
              h.div.class("flex gap-2").children(
                Input(h, {
                  id: "app-source",
                  name: "data-path",
                  ariaLabel: "Source path",
                  value: model.form.dataPath,
                  onInput: (value) => MetadataMessage.ChangedDataSourcePath({ value }),
                }),
                Button(h, {
                  variant: "outline",
                  size: "sm",
                  ariaLabel: "Browse source",
                  onPress: MetadataMessage.OpenedPicker({ mode: "folder" }),
                }).children("Browse"),
              ),
            ),

            Field(h, { class: "gap-1" }).children(
              FieldLabel(h, { for: "app-workspace" }).children("Output folder"),
              h.div.class("flex gap-2").children(
                Input(h, {
                  id: "app-workspace",
                  name: "workspace-path",
                  ariaLabel: "Output folder",
                  value: model.form.workspacePath,
                  onInput: (value) => MetadataMessage.ChangedWorkspacePath({ value }),
                }),
                Button(h, {
                  variant: "outline",
                  size: "sm",
                  ariaLabel: "Browse output folder",
                  onPress: MetadataMessage.OpenedPicker({ mode: "workspace" }),
                }).children("Browse"),
              ),
            ),

            h.div.class("grid gap-4 md:grid-cols-2").children(
              Field(h, { class: "gap-1" }).children(
                FieldLabel(h, { for: "app-interval" }).children("Interval"),
                h.div.class("flex gap-2").children(
                  Input(h, {
                    id: "app-interval",
                    name: "timelapse-interval",
                    type: "number",
                    ariaLabel: "Interval",
                    value:
                      model.form.intervalValue === null ? "" : String(model.form.intervalValue),
                    onInput: (value) => MetadataMessage.ChangedInterval({ value }),
                  }),
                  h.select
                    .attr("name", "interval-unit")
                    .attr("aria-label", "Interval unit")
                    .value(model.form.intervalUnit)
                    .on("change", ({ value }) => MetadataMessage.ChangedIntervalUnit({ value }))
                    .children(
                      h.option
                        .attr("value", "second")
                        .selected(model.form.intervalUnit === "second")
                        .children("Second"),
                      h.option
                        .attr("value", "minute")
                        .selected(model.form.intervalUnit === "minute")
                        .children("Minute"),
                      h.option
                        .attr("value", "hour")
                        .selected(model.form.intervalUnit === "hour")
                        .children("Hour"),
                    ),
                ),
              ),
              h.div.class("grid grid-cols-2 gap-3").children(
                Field(h, { class: "gap-1" }).children(
                  FieldLabel(h, { for: "app-segmentation" }).children("Segmentation channel"),
                  Input(h, {
                    id: "app-segmentation",
                    name: "segmentation-channel",
                    ariaLabel: "Segmentation channel",
                    value: model.form.segmentationChannel,
                    onInput: (value) => MetadataMessage.ChangedSegmentationChannel({ value }),
                  }),
                ),
                Field(h, { class: "gap-1" }).children(
                  FieldLabel(h, { for: "app-signal" }).children("Signal channel"),
                  Input(h, {
                    id: "app-signal",
                    name: "signal-channel",
                    ariaLabel: "Signal channel",
                    value: model.form.signalChannel,
                    onInput: (value) => MetadataMessage.ChangedSignalChannel({ value }),
                  }),
                ),
              ),
            ),

            binding
              ? h.div.class("grid gap-4 md:grid-cols-2").children(
                  Field(h, { class: "gap-1" }).children(
                    FieldLabel(h, { for: "app-min-gradient" }).children("Spot threshold"),
                    Input(h, {
                      id: "app-min-gradient",
                      name: "min-gradient",
                      type: "number",
                      ariaLabel: "Spot threshold",
                      value: String(
                        model.form.analysis?.minGradient ?? BINDING_DEFAULT_MIN_GRADIENT,
                      ),
                      onInput: (value) => MetadataMessage.ChangedMinGradient({ value }),
                    }),
                  ),
                  Field(h, { class: "gap-1" }).children(
                    FieldLabel(h, { for: "app-box-size" }).children("Detection box"),
                    Input(h, {
                      id: "app-box-size",
                      name: "box-size",
                      type: "number",
                      ariaLabel: "Detection box",
                      value: String(model.form.analysis?.boxSize ?? BINDING_DEFAULT_BOX_SIZE),
                      onInput: (value) => MetadataMessage.ChangedBoxSize({ value }),
                    }),
                  ),
                )
              : undefined,

            skipSegment
              ? h.label.class("flex items-center gap-2 text-sm").children(
                  h.input
                    .id("app-skip-segment")
                    .attr("name", "skip-segmentation")
                    .attr("type", "checkbox")
                    .checked(model.form.analysis?.skipSegment ?? false)
                    .on("change", ({ checked }) => MetadataMessage.ChangedSkipSegment({ checked })),
                  h.span.children("Skip segmentation"),
                )
              : undefined,
          ),

        h.section
          .class("flex flex-col gap-4 rounded-lg border border-border bg-paper p-4")
          .attr("data-testid", "metadata-samples")
          .children(
            h.div.class("flex items-start justify-between gap-4").children(
              h.div.children(
                h.h2.class("text-lg font-semibold").children("Samples"),
                h.p
                  .class("text-sm text-muted-foreground")
                  .attr("data-testid", "resolved-positions")
                  .children(resolvedPreview),
                source.error === null
                  ? undefined
                  : h.p
                      .attr("role", "alert")
                      .class("text-sm text-destructive")
                      .children(source.error),
              ),
              Button(h, {
                variant: "outline",
                size: "sm",
                ariaLabel: "Add sample",
                onPress: MetadataMessage.AddedSample(),
              }).children("Add sample"),
            ),
            h.div.class("flex flex-col gap-3").children(
              model.form.samples.map((sample) =>
                MetadataSampleRow(h, {
                  key: sample.id,
                  props: {
                    id: sample.id,
                    name: sample.name,
                    positions: sample.positions,
                    segmentation: sample.segmentation,
                    signal: sample.signal,
                    catalog,
                    sourceError: source.error,
                  },
                  onEmit: {
                    ChangedName: (event) => MetadataMessage.ChangedSampleName(event),
                    ChangedPositions: (event) => MetadataMessage.ChangedSamplePositions(event),
                    ChangedSegmentation: (event) =>
                      MetadataMessage.ChangedSampleSegmentation(event),
                    ChangedSignal: (event) => MetadataMessage.ChangedSampleSignal(event),
                    Removed: (event) => MetadataMessage.RemovedSample(event),
                  },
                }),
              ),
            ),
          ),

        h.section
          .class("flex flex-col gap-3 rounded-lg border border-border bg-paper p-4")
          .attr("data-testid", "metadata-status")
          .children(
            h.div.class("flex flex-wrap items-center gap-2").children(
              Button(h, {
                variant: "default",
                size: "sm",
                ariaLabel: "Save assay.json",
                disabled: model.status === "saving" || !model.form.workspacePath.trim(),
                onPress: MetadataMessage.RequestedSave(),
              }).children(model.status === "saving" ? "Saving…" : "Save assay.json"),
              Button(h, {
                variant: "outline",
                size: "sm",
                ariaLabel: "Reload assay.json",
                onPress: MetadataMessage.ResetForm(),
              }).children("Reload"),
              h.span
                .class("text-sm text-muted-foreground")
                .attr("role", "status")
                .children(
                  model.errors.length > 0
                    ? `${model.errors.length} problems`
                    : model.notice !== ""
                      ? model.notice
                      : dirty
                        ? "Unsaved changes"
                        : "Saved",
                ),
            ),
            model.errors.length === 0
              ? undefined
              : h.ul
                  .class("list-disc pl-5 text-sm text-destructive")
                  .children(model.errors.map((error) => h.li.children(error))),
          ),

        picker === null
          ? undefined
          : h.dialog
              .class("rounded-lg border border-border bg-paper p-4")
              .attr("open", "")
              .attr("data-testid", "host-picker")
              .children(
                h.div.class("flex flex-col gap-3").children(
                  h.div
                    .class("flex items-center justify-between gap-3")
                    .children(
                      h.h2
                        .class("text-base font-semibold")
                        .children(
                          picker.mode === "workspace"
                            ? "Choose output folder"
                            : picker.mode === "folder"
                              ? "Choose image folder"
                              : picker.mode === "nd2_file"
                                ? "Choose ND2 file"
                                : "Choose CZI file",
                        ),
                      h.span.class("text-xs text-muted-foreground").children(picker.path ?? "Home"),
                    ),
                  picker.error === null
                    ? undefined
                    : h.p
                        .attr("role", "alert")
                        .class("text-sm text-destructive")
                        .children(picker.error),
                  h.div.class("flex gap-2").children(
                    Button(h, {
                      variant: "outline",
                      size: "sm",
                      ariaLabel: "Up one folder",
                      disabled: picker.parent === null || picker.loading,
                      onPress: MetadataMessage.DirectoryRequested({ path: picker.parent }),
                    }).children("Up"),
                    picker.mode === "workspace" || picker.mode === "folder"
                      ? Button(h, {
                          variant: "default",
                          size: "sm",
                          ariaLabel: "Use this folder",
                          disabled: picker.path === null || picker.loading,
                          onPress: MetadataMessage.PickerFolderConfirmed(),
                        }).children("Use this folder")
                      : undefined,
                    Button(h, {
                      variant: "ghost",
                      size: "sm",
                      ariaLabel: "Cancel browsing",
                      onPress: MetadataMessage.ClosedPicker(),
                    }).children("Cancel"),
                  ),
                  picker.loading
                    ? h.p.class("text-sm text-muted-foreground").children("Reading folder…")
                    : h.ul.class("flex max-h-72 flex-col gap-1 overflow-auto").children(
                        entries.length === 0
                          ? h.li
                              .class("text-sm text-muted-foreground")
                              .children("No matching entries.")
                          : entries.map((entry) =>
                              h.li.key(entry.path).children(
                                h.button
                                  .attr("type", "button")
                                  .class(
                                    "flex w-full items-center justify-between rounded px-2 py-1 text-left text-sm hover:bg-muted",
                                  )
                                  .on("click", () => MetadataMessage.PickerEntryClicked({ entry }))
                                  .children(
                                    h.span.children(
                                      entry.isDirectory ? `${entry.name}/` : entry.name,
                                    ),
                                    h.span
                                      .class("text-xs text-muted-foreground")
                                      .children(entry.path),
                                  ),
                              ),
                            ),
                      ),
                  h.div.class("flex gap-2").children(
                    Input(h, {
                      name: "new-folder-name",
                      ariaLabel: "New folder name",
                      value: picker.newFolderName,
                      placeholder: "New folder",
                      onInput: (value) => MetadataMessage.ChangedNewFolderName({ value }),
                    }),
                    Button(h, {
                      variant: "outline",
                      size: "sm",
                      ariaLabel: "Create folder",
                      disabled:
                        picker.path === null ||
                        picker.newFolderName.trim() === "" ||
                        picker.loading,
                      onPress: MetadataMessage.NewFolderRequested(),
                    }).children("Create"),
                  ),
                ),
              ),
      );
  },
});

export const MetadataEditor = MetadataEditorNoDeps.pipe(
  Component.provide([
    ReadSourceInspection.layer,
    SaveAssay.layer,
    ListHostDirectory.layer,
    CreateHostDirectory.layer,
  ]),
);
