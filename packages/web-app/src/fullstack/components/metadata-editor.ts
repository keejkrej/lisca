import { Command, Component, Router, Subscription, View } from "@effect/ui";
import { Html } from "@effect/ui/html";
import {
  assayUsesBindingDetect,
  assayUsesSkipSegment,
  BINDING_DEFAULT_BOX_SIZE,
  BINDING_DEFAULT_MIN_GRADIENT,
} from "@lisca/client/app-assay-json";
import { collectAssayPositions } from "@lisca/client/app/sample-positions";
import {
  formatResolvedPreview,
  POSITION_INDEX_VERSION,
  resolveStoredFileIds,
} from "@lisca/client/app/position-index";
import {
  FolderSourceParseModal,
  HostFilePickerDialog,
  PathPickerField,
  SourcePickerField,
} from "@lisca/instrument";
import { ModalScrim, PanelSection, RailControlStack } from "@lisca/ui/patterns";
import { FieldHelpButton } from "@lisca/ui/shell";
import {
  Button,
  Field,
  FieldLabel,
  Input,
  InputGroup,
  InputGroupAddon,
  InputGroupInput,
  InputGroupText,
  Select,
} from "@lisca/ui/primitives";
import { Effect, Option, Queue, Schema, Stream } from "effect";
import { AsyncResult } from "effect/reactivity";

import { SaveAssay } from "../commands";
import {
  ASSAY_TYPE,
  emptyMetadataForm,
  formFromDocument,
  formToJson,
  formWithAssayId,
  formWithDataSourcePath,
  invalidPiIntensityThreshold,
  positionCatalogFromInspection,
  samplePositionIndices,
  sourceDescriptorFromForm,
  validateForm,
} from "../metadata";
import { MetadataMessage, PickerModeSchema } from "../messages";
import { ReadSourceInspection } from "../queries";
import { FullstackRoute, SelectableAssay } from "../routes";
import {
  AssayDocumentSchema,
  MetadataFormSchema,
  type MetadataForm,
  type SourceInspection,
} from "../types";
import { guardUnsavedEdits } from "../unsaved-edits";
import { ProductShell } from "./product-shell";
import { MetadataSampleRow } from "./sample-row";

const EditorModel = Schema.Struct({
  form: MetadataFormSchema,
  savedJson: Schema.String,
  savedWorkspacePath: Schema.String,
  status: Schema.Literals(["idle", "saving", "saved", "error"]),
  notice: Schema.String,
  errors: Schema.Array(Schema.String),
  picker: Schema.NullOr(PickerModeSchema),
  folderPath: Schema.NullOr(Schema.String),
  intervalMenuOpen: Schema.Boolean,
  overwrite: Schema.NullOr(Schema.Struct({ workspacePath: Schema.String, json: Schema.String })),
  leaveRoute: Schema.NullOr(FullstackRoute),
  leaveApproved: Schema.Boolean,
  continueToAlign: Schema.Boolean,
  nextSample: Schema.Number,
});

const fieldClass = "w-full gap-2";
const labelClass = "text-sm font-medium leading-[18px]";
const inputClass = "h-8 w-full px-3 text-[13px]";
const hintClass = "text-[13px] leading-[18px] text-muted-foreground";
const intervalUnits = [
  { value: "second", label: "Second" },
  { value: "minute", label: "Minute" },
  { value: "hour", label: "Hour" },
];

const pickerTitles = {
  workspace: "Workspace output folder",
  folder: "Image folder",
  nd2_file: "ND2 file",
  czi_file: "CZI file",
} as const;

const withSample = (
  form: MetadataForm,
  id: string,
  patch: (sample: MetadataForm["samples"][number]) => MetadataForm["samples"][number],
): MetadataForm => ({
  ...form,
  samples: form.samples.map((sample) => (sample.id === id ? patch(sample) : sample)),
});

const inspectedCatalog = (result: AsyncResult.AsyncResult<SourceInspection, unknown>) =>
  AsyncResult.isSuccess(result) ? positionCatalogFromInspection(result.value) : null;

export const MetadataEditorNoDeps = Html.component({
  name: "MetadataEditor",
  props: Schema.Struct({
    workspacePath: Schema.String,
    document: AssayDocumentSchema,
    draftAssay: Schema.optional(SelectableAssay),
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
  init: ({ props }) => {
    const form =
      props.document.summary === null
        ? formWithAssayId(
            emptyMetadataForm(props.workspacePath),
            props.draftAssay ?? "transfection",
          )
        : formFromDocument(props.document);
    return {
      form,
      savedJson: formToJson(form),
      savedWorkspacePath: props.workspacePath,
      status: "idle",
      notice: "",
      errors: [],
      picker: null,
      folderPath: null,
      intervalMenuOpen: false,
      overwrite: null,
      leaveRoute: null,
      leaveApproved: false,
      continueToAlign: false,
      nextSample: form.samples.length,
    };
  },
  update: {
    ChangedName: ($, { value }) => $.evolve({ form: { ...$.model.form, name: value } }),
    ChangedInterval: ($, { value }) => {
      const interval = value.trim() === "" ? Number.NaN : Number(value);
      return $.evolve({
        form: { ...$.model.form, intervalValue: Number.isFinite(interval) ? interval : null },
      });
    },
    ChangedIntervalUnit: ($, { value }) =>
      value === "second" || value === "minute" || value === "hour"
        ? $.evolve({ form: { ...$.model.form, intervalUnit: value }, intervalMenuOpen: false })
        : $.model,
    IntervalMenuChanged: ($, { open }) => $.evolve({ intervalMenuOpen: open }),
    ChangedSegmentationChannel: ($, { value }) =>
      $.evolve({ form: { ...$.model.form, segmentationChannel: value } }),
    ChangedSignalChannel: ($, { value }) =>
      $.evolve({ form: { ...$.model.form, signalChannel: value } }),
    ChangedSkipSegment: ($, { checked }) =>
      $.evolve({
        form: {
          ...$.model.form,
          analysis: { ...$.model.form.analysis, skipSegment: checked },
        },
      }),
    ChangedMinGradient: ($, { value }) => {
      const minGradient = value.trim() === "" ? BINDING_DEFAULT_MIN_GRADIENT : Number(value);
      return Number.isFinite(minGradient) && minGradient >= 0
        ? $.evolve({
            form: { ...$.model.form, analysis: { ...$.model.form.analysis, minGradient } },
          })
        : $.model;
    },
    ChangedBoxSize: ($, { value }) => {
      const boxSize = value.trim() === "" ? BINDING_DEFAULT_BOX_SIZE : Number(value);
      return Number.isInteger(boxSize) && boxSize >= 3 && boxSize % 2 === 1
        ? $.evolve({
            form: { ...$.model.form, analysis: { ...$.model.form.analysis, boxSize } },
          })
        : $.model;
    },
    ChangedPiIntensityThreshold: ($, { value }) =>
      $.evolve({ form: { ...$.model.form, piIntensityThreshold: value } }),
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
    RemovedSample: ($, { id }) =>
      $.model.form.samples.length <= 1
        ? $.model
        : $.evolve({
            form: {
              ...$.model.form,
              samples: $.model.form.samples.filter((sample) => sample.id !== id),
            },
          }),
    ChangedSampleName: ($, { id, value }) =>
      $.evolve({ form: withSample($.model.form, id, (sample) => ({ ...sample, name: value })) }),
    ChangedSamplePositions: ($, { id, positions }) => {
      const form = $.model.form;
      if (form.positionIndexVersion === POSITION_INDEX_VERSION)
        return $.evolve({ form: withSample(form, id, (sample) => ({ ...sample, positions })) });
      const catalog = inspectedCatalog($.queries.source);
      if (form.positionIndexVersion !== null || catalog === null) return $.model;
      // Other rows still use the legacy encoding until the whole document is saved.
      const selected = resolveStoredFileIds(positions, POSITION_INDEX_VERSION, catalog);
      if (!selected.ok) return $.model;
      const stored = catalog.kind === "folder" ? selected.ids.join(",") : positions;
      return $.evolve({
        form: withSample(form, id, (sample) => ({ ...sample, positions: stored })),
      });
    },
    ChangedSampleSegmentation: ($, { id, value }) =>
      $.evolve({
        form: withSample($.model.form, id, (sample) => ({ ...sample, segmentation: value })),
      }),
    ChangedSampleSignal: ($, { id, value }) =>
      $.evolve({ form: withSample($.model.form, id, (sample) => ({ ...sample, signal: value })) }),
    OpenedPicker: ($, { mode }) => $.evolve({ picker: mode }),
    ClosedPicker: ($) => $.evolve({ picker: null }),
    PickedDirectory: ($, { path }) =>
      $.model.picker === "workspace"
        ? $.evolve({ picker: null, form: { ...$.model.form, workspacePath: path } })
        : $.evolve({ picker: null, folderPath: path }),
    PickedSourceFile: ($, { path }) =>
      $.evolve({ picker: null, form: formWithDataSourcePath($.model.form, path) }),
    ClosedFolderTemplate: ($) => $.evolve({ folderPath: null }),
    ConfirmedFolderTemplate: ($, { path, subfolderTemplate, filenameTemplate }) =>
      $.evolve({
        folderPath: null,
        form: {
          ...$.model.form,
          dataPath: path,
          dataSourceKind: "folder",
          folderTemplate: { subfolder: subfolderTemplate, filename: filenameTemplate },
        },
      }),
    RequestedSave: ($) => {
      if ($.model.status === "saving") return $.model;
      const original = $.model.form;
      const catalog = inspectedCatalog($.queries.source);
      const errors: string[] = [];
      const samples = original.samples.map((sample, index) => {
        const projected = samplePositionIndices(
          sample.positions,
          original.positionIndexVersion,
          catalog,
        );
        if (projected.error !== null) errors.push(`Sample ${index + 1}: ${projected.error}`);
        return { ...sample, positions: projected.positions };
      });
      const form = { ...original, positionIndexVersion: POSITION_INDEX_VERSION, samples };
      errors.push(...validateForm(form));
      if (errors.length > 0) {
        return $.evolve({
          continueToAlign: false,
          status: "error",
          notice: "Metadata needs attention.",
          errors,
        });
      }

      return $.evolve({
        form,
        continueToAlign: false,
        status: "saving",
        notice: "Saving assay.json…",
        errors: [],
      }).run(
        SaveAssay.make({
          workspacePath: form.workspacePath,
          json: formToJson(form),
          checkDestination: form.workspacePath !== $.model.savedWorkspacePath,
        }),
      );
    },
    ContinueToAlignRequested: ($) => {
      if ($.model.status === "saving") return $.model;
      const dirty =
        invalidPiIntensityThreshold($.model.form) ||
        formToJson($.model.form) !== $.model.savedJson ||
        $.model.savedWorkspacePath.trim().length === 0;
      if (!dirty) {
        return $.run(
          Router.push(
            FullstackRoute,
            FullstackRoute.Align({ search: { workspace: $.model.savedWorkspacePath } }),
          ).pipe(Command.asNoop),
        );
      }
      const original = $.model.form;
      const catalog = inspectedCatalog($.queries.source);
      const errors: string[] = [];
      const samples = original.samples.map((sample, index) => {
        const projected = samplePositionIndices(
          sample.positions,
          original.positionIndexVersion,
          catalog,
        );
        if (projected.error !== null) errors.push(`Sample ${index + 1}: ${projected.error}`);
        return { ...sample, positions: projected.positions };
      });
      const form = { ...original, positionIndexVersion: POSITION_INDEX_VERSION, samples };
      errors.push(...validateForm(form));
      if (errors.length > 0) {
        return $.evolve({
          continueToAlign: false,
          status: "error",
          notice: "Metadata needs attention.",
          errors,
        });
      }

      return $.evolve({
        form,
        continueToAlign: true,
        status: "saving",
        notice: "Saving assay.json…",
        errors: [],
      }).run(
        SaveAssay.make({
          workspacePath: form.workspacePath,
          json: formToJson(form),
          checkDestination: form.workspacePath !== $.model.savedWorkspacePath,
        }),
      );
    },
    OverwriteRequired: ($, { workspacePath, json }) =>
      $.evolve({ status: "idle", notice: "", overwrite: { workspacePath, json } }),
    ConfirmedOverwrite: ($) => {
      const overwrite = $.model.overwrite;
      return overwrite === null
        ? $.model
        : $.evolve({ overwrite: null, status: "saving", notice: "Saving assay.json…" }).run(
            SaveAssay.make({ ...overwrite, checkDestination: false }),
          );
    },
    CancelledOverwrite: ($) => $.evolve({ overwrite: null, continueToAlign: false }),
    SavedAssay: ($, { document: { path, json } }) => {
      const dirty = invalidPiIntensityThreshold($.model.form) || formToJson($.model.form) !== json;
      const shouldContinueToAlign = $.model.continueToAlign;
      const update = $.evolve({
        status: "saved",
        notice: dirty ? "Saved assay.json. There are newer unsaved edits." : "Saved assay.json.",
        savedJson: json,
        savedWorkspacePath: path,
        continueToAlign: false,
        errors: [],
      });

      if (dirty) return update;
      if (shouldContinueToAlign) {
        return update.run(
          Router.push(FullstackRoute, FullstackRoute.Align({ search: { workspace: path } })).pipe(
            Command.asNoop,
          ),
        );
      }
      const leaveRoute = $.model.leaveRoute;
      if (
        leaveRoute !== null &&
        leaveRoute._tag !== "NotFound" &&
        leaveRoute._tag !== "Onboarding"
      ) {
        return update.evolve({ leaveRoute: null }).run(
          Router.push(FullstackRoute, {
            ...leaveRoute,
            search: { ...leaveRoute.search, workspace: path },
          }).pipe(Command.asNoop),
        );
      }

      return path === $.props.workspacePath
        ? update
        : update.run(
            Router.replace(
              FullstackRoute,
              FullstackRoute.Metadata({ search: { workspace: path } }),
            ).pipe(Command.asNoop),
          );
    },
    FailedSave: ($, { reason }) =>
      $.evolve({ status: "error", notice: reason, errors: [], continueToAlign: false }),
    LeaveRequested: ($, { route }) =>
      !invalidPiIntensityThreshold($.model.form) &&
      formToJson($.model.form) === $.model.savedJson &&
      $.model.status !== "saving"
        ? $.run(Router.push(FullstackRoute, route).pipe(Command.asNoop))
        : $.evolve({ leaveRoute: route }),
    LeaveCancelled: ($) => $.evolve({ leaveRoute: null }),
    LeaveWithoutSaving: ($) =>
      $.model.leaveRoute === null || $.model.status === "saving"
        ? $.model
        : $.evolve({ leaveRoute: null, leaveApproved: true }).run(
            Router.push(FullstackRoute, $.model.leaveRoute).pipe(
              Command.map(() => MetadataMessage.LeaveFinished()),
            ),
          ),
    LeaveFinished: ($) => $.evolve({ leaveApproved: false }),
  },
  subscriptions: ({ model }) => [
    ...(!model.leaveApproved &&
    (invalidPiIntensityThreshold(model.form) || formToJson(model.form) !== model.savedJson)
      ? guardUnsavedEdits("metadata")
      : []),
    Subscription.make(
      "metadata-save-shortcut",
      Stream.callback<typeof MetadataMessage.Type>((queue) => {
        if (typeof window === "undefined") return Effect.void;
        const save = (event: KeyboardEvent) => {
          if (
            (event.metaKey || event.ctrlKey) &&
            !event.altKey &&
            !event.shiftKey &&
            !event.repeat &&
            !event.isComposing &&
            event.key.toLowerCase() === "s"
          ) {
            event.preventDefault();
            Queue.offerUnsafe(queue, MetadataMessage.RequestedSave());
          }
        };
        window.addEventListener("keydown", save);
        return Effect.addFinalizer(() =>
          Effect.sync(() => window.removeEventListener("keydown", save)),
        );
      }),
    ),
  ],
  view: (h, model) => {
    const form = model.form;
    const catalog = inspectedCatalog(h.queries.source);
    const sourceError = AsyncResult.match(h.queries.source, {
      onInitial: () => null,
      onFailure: (failure) =>
        Option.match(AsyncResult.error(failure), {
          onNone: () => "The source could not be inspected.",
          onSome: (error) => error.reason,
        }),
      onSuccess: () => null,
    });
    const samples = form.samples.map((sample) => {
      const projected = samplePositionIndices(sample.positions, form.positionIndexVersion, catalog);
      return {
        ...sample,
        positions: projected.positions,
        sourceError: projected.error ?? sourceError,
      };
    });
    const resolved =
      catalog === null
        ? `${form.samples.length} sample rows.`
        : formatResolvedPreview(collectAssayPositions({ samples }), catalog);
    const inputLabel = (label: string, id: string, helpFieldId?: string) =>
      helpFieldId === undefined
        ? FieldLabel(h, { class: labelClass, for: id }).children(label)
        : h.div.class("flex items-center gap-1").children(
            FieldLabel(h, { class: labelClass, for: id }).children(label),
            FieldHelpButton(h, {
              key: `help-${helpFieldId}`,
              props: { topic: "metadata", fieldId: helpFieldId, label },
            }),
          );
    const workspacePath = model.savedWorkspacePath || undefined;
    const skipSegment = form.analysis?.skipSegment ?? false;
    const dirty =
      invalidPiIntensityThreshold(form) ||
      formToJson(form) !== model.savedJson ||
      model.savedWorkspacePath.trim().length === 0;
    const continueLabel = dirty ? "Save & Continue to Align" : "Next: Align";

    return h.div.class("contents").children(
      ProductShell(h, {
        active: "metadata",
        workspacePath,
        onNavigate: (route) => MetadataMessage.LeaveRequested({ route }),
        contentClass: "max-w-[52rem] items-center gap-10 px-4 py-6 md:px-12 md:py-10",
        right: PanelSection(h, {
          key: "metadata-actions",
          appearance: "rail",
          title: "Action",
          children: RailControlStack(h).children(
            Button(h, {
              ariaLabel: "Save assay.json",
              class: "relative w-full justify-center",
              disabled: model.status === "saving" || !form.workspacePath.trim(),
              size: "sm",
              type: "button",
              variant: dirty ? "default" : "outline",
              onPress: MetadataMessage.RequestedSave(),
            }).children(model.status === "saving" ? "Saving…" : "Save"),
            Button(h, {
              ariaLabel: continueLabel,
              class: "relative w-full justify-center",
              disabled: model.status === "saving" || !form.workspacePath.trim(),
              size: "sm",
              type: "button",
              variant: dirty ? "outline" : "default",
              onPress: MetadataMessage.ContinueToAlignRequested(),
            }).children(continueLabel),
            model.notice
              ? h.p
                  .class(model.status === "error" ? "text-destructive" : "text-muted-foreground")
                  .attr("role", model.status === "error" ? "alert" : "status")
                  .children(model.notice)
              : undefined,
            model.errors.length
              ? h.ul
                  .class("list-disc space-y-1 pl-4 text-destructive")
                  .children(model.errors.map((error) => h.li.children(error)))
              : undefined,
          ),
        }),
        children: h.div
          .class("flex w-full max-w-[640px] min-w-0 flex-col gap-10")
          .attr("data-testid", "metadata-editor")
          .children(
            h.section
              .class("flex w-full min-w-0 flex-col gap-7")
              .attr("data-testid", "metadata-fields")
              .children(
                h.div
                  .class("flex flex-col gap-2")
                  .children(
                    h.h1
                      .class("text-2xl font-semibold leading-8 tracking-[-0.02em]")
                      .children("Info"),
                    h.p
                      .class(hintClass)
                      .children(
                        "Name the assay, choose its image source, and pick the output folder where LiSCA writes alignment, crops, and results (the workspace).",
                      ),
                  ),
                Field(h, { class: fieldClass }).children(
                  inputLabel("Name", "app-name"),
                  Input(h, {
                    class: inputClass,
                    id: "app-name",
                    name: "assay-name",
                    ariaLabel: "Name",
                    value: form.name,
                    onInput: (value) => MetadataMessage.ChangedName({ value }),
                  }).attr("autocomplete", "off"),
                ),
                SourcePickerField(h, {
                  key: "metadata-source",
                  id: "app-source",
                  label: "Source",
                  placeholder: "",
                  value: form.dataPath,
                  onOpenCzi: MetadataMessage.OpenedPicker({ mode: "czi_file" }),
                  onOpenFolder: MetadataMessage.OpenedPicker({ mode: "folder" }),
                  onOpenNd2: MetadataMessage.OpenedPicker({ mode: "nd2_file" }),
                }),
                h.div.class("flex w-full min-w-0 flex-col gap-2").children(
                  PathPickerField(h, {
                    id: "app-workspace",
                    label: "Output folder",
                    placeholder: "",
                    value: form.workspacePath,
                    onOpen: MetadataMessage.OpenedPicker({ mode: "workspace" }),
                  }),
                  h.p
                    .class(hintClass)
                    .children(
                      "LiSCA writes assay.json, alignment, ROI crops, and analysis into this folder. It is the workspace for this run.",
                    ),
                ),
                Field(h, { class: fieldClass }).children(
                  inputLabel("Interval", "app-interval"),
                  InputGroup(h).children(
                    InputGroupInput(h, {
                      class: "h-8 px-3 font-mono text-[13px]",
                      id: "app-interval",
                      name: "timelapse-interval",
                      type: "number",
                      value: form.intervalValue === null ? "" : String(form.intervalValue),
                      onInput: (value) => MetadataMessage.ChangedInterval({ value }),
                    })
                      .attr("autocomplete", "off")
                      .attr("min", "0")
                      .attr("step", "any"),
                    InputGroupAddon(h, { align: "inline-end", class: "pr-1" }).children(
                      Select<MetadataMessage>(h, {
                        key: "interval-unit",
                        ariaLabel: "Interval unit",
                        triggerClass:
                          "h-7 border-0 bg-transparent px-2 text-[13px] shadow-none focus-visible:ring-0 dark:bg-transparent",
                        triggerSize: "sm",
                        placement: "bottom-end",
                        sameWidth: false,
                        open: model.intervalMenuOpen,
                        value: form.intervalUnit,
                        items: intervalUnits,
                        renderValue: (selected) => View.text(selected?.label ?? ""),
                        onOpenChange: (open) => MetadataMessage.IntervalMenuChanged({ open }),
                        onChange: (value) =>
                          value === null
                            ? undefined
                            : MetadataMessage.ChangedIntervalUnit({ value }),
                      }),
                    ),
                  ),
                ),
                assayUsesBindingDetect(form.assayId)
                  ? [
                      Field(h, { class: fieldClass }).children(
                        inputLabel("Spot threshold", "app-min-gradient"),
                        Input(h, {
                          class: inputClass,
                          id: "app-min-gradient",
                          name: "min-gradient",
                          type: "number",
                          value: String(form.analysis?.minGradient ?? BINDING_DEFAULT_MIN_GRADIENT),
                          onInput: (value) => MetadataMessage.ChangedMinGradient({ value }),
                        }).attr("min", "0"),
                      ),
                      Field(h, { class: fieldClass }).children(
                        inputLabel("Detection box", "app-box-size"),
                        InputGroup(h).children(
                          InputGroupInput(h, {
                            class: "h-8 px-3 font-mono text-[13px]",
                            id: "app-box-size",
                            name: "box-size",
                            type: "number",
                            value: String(form.analysis?.boxSize ?? BINDING_DEFAULT_BOX_SIZE),
                            onInput: (value) => MetadataMessage.ChangedBoxSize({ value }),
                          })
                            .attr("min", "3")
                            .attr("step", "2"),
                          InputGroupAddon(h, { align: "inline-end" }).children(
                            InputGroupText(h, { class: "text-[13px]" }).children("px"),
                          ),
                        ),
                      ),
                    ]
                  : undefined,
                form.assayId === ASSAY_TYPE.KILLING_DEATH_REPORTER
                  ? Field(h, { class: fieldClass }).children(
                      inputLabel(
                        "PI intensity threshold",
                        "app-pi-intensity-threshold",
                        "pi-threshold",
                      ),
                      Input(h, {
                        class: inputClass,
                        id: "app-pi-intensity-threshold",
                        name: "pi-intensity-threshold",
                        value: form.piIntensityThreshold,
                        onInput: (value) => MetadataMessage.ChangedPiIntensityThreshold({ value }),
                      }).attr("inputmode", "decimal"),
                      h.p.class(hintClass).children("Optional. Use corrected fluorescence units."),
                    )
                  : undefined,
                assayUsesSkipSegment(form.assayId)
                  ? Field(h, { class: fieldClass }).children(
                      h.label
                        .class(
                          "flex cursor-pointer items-start gap-3 border border-border bg-card px-4 py-3",
                        )
                        .attr("for", "app-skip-segment")
                        .children(
                          h.input
                            .id("app-skip-segment")
                            .attr("name", "skip-segmentation")
                            .attr("type", "checkbox")
                            .class("mt-0.5 size-4 shrink-0")
                            .checked(skipSegment)
                            .on("change", ({ checked }) =>
                              MetadataMessage.ChangedSkipSegment({ checked }),
                            ),
                          h.span.class("flex min-w-0 flex-1 flex-col gap-1").children(
                            h.span
                              .class(
                                "flex items-center gap-1 text-[13px] font-medium leading-[18px] text-foreground",
                              )
                              .children(
                                "Skip segmentation",
                                FieldHelpButton(h, {
                                  key: "help-skip-segmentation",
                                  props: {
                                    topic: "metadata",
                                    fieldId: "skip-segmentation",
                                    label: "Skip segmentation",
                                  },
                                }),
                              ),
                            h.span
                              .class(hintClass)
                              .children(
                                skipSegment
                                  ? "Sums the whole crop and takes background as the 10th percentile. Use when the cell mask is unreliable."
                                  : "Masks cells from phase contrast, sums fluorescence inside the mask, and takes background as the median outside.",
                              ),
                            h.span
                              .class(hintClass)
                              .children(
                                "Double cells aren't split—exclude them in Align. Contrast on Align and Annotate is display-only.",
                              ),
                          ),
                        ),
                    )
                  : undefined,
              ),
            h.section
              .class("flex w-full min-w-0 flex-col gap-4")
              .attr("data-testid", "metadata-samples")
              .children(
                h.div
                  .class("flex flex-col gap-2")
                  .children(
                    h.h2
                      .class("text-2xl font-semibold leading-8 tracking-[-0.02em]")
                      .children("Samples"),
                    h.p
                      .class(hintClass)
                      .children(
                        "Each card is one sample: a unique name and the positions it covers. Set the segmentation and signal channels for this workspace and override them in a sample if needed.",
                      ),
                    h.p
                      .class(hintClass)
                      .attr("data-testid", "resolved-positions")
                      .children(resolved),
                    sourceError === null
                      ? undefined
                      : h.p.class("text-destructive").attr("role", "alert").children(sourceError),
                  ),
                h.div.class("grid grid-cols-2 gap-3").children(
                  Field(h, { class: fieldClass }).children(
                    inputLabel("Segmentation channel", "app-segmentation", "segmentation-channel"),
                    Input(h, {
                      class: inputClass,
                      id: "app-segmentation",
                      name: "segmentation-channel",
                      ariaLabel: "Segmentation channel",
                      value: form.segmentationChannel,
                      onInput: (value) => MetadataMessage.ChangedSegmentationChannel({ value }),
                    }),
                  ),
                  Field(h, { class: fieldClass }).children(
                    inputLabel("Signal channel", "app-signal", "signal-channel"),
                    Input(h, {
                      class: inputClass,
                      id: "app-signal",
                      name: "signal-channel",
                      ariaLabel: "Signal channel",
                      value: form.signalChannel,
                      onInput: (value) => MetadataMessage.ChangedSignalChannel({ value }),
                    }),
                  ),
                ),
                samples.map((sample, index) =>
                  MetadataSampleRow(h, {
                    key: sample.id,
                    props: {
                      ...sample,
                      index,
                      catalog,
                      positionsDisabled:
                        form.positionIndexVersion !== POSITION_INDEX_VERSION &&
                        (form.positionIndexVersion !== null || catalog === null),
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
                h.div.class("flex flex-wrap items-center justify-between gap-3 pt-2").children(
                  Button(h, {
                    variant: "outline",
                    size: "sm",
                    ariaLabel: "Add sample",
                    onPress: MetadataMessage.AddedSample(),
                  }).children("Add sample"),
                  Button(h, {
                    variant: "default",
                    size: "sm",
                    ariaLabel: continueLabel,
                    disabled: model.status === "saving" || !form.workspacePath.trim(),
                    onPress: MetadataMessage.ContinueToAlignRequested(),
                  }).children(continueLabel),
                ),
              ),
          ),
      }),
      HostFilePickerDialog<MetadataMessage>(h, {
        key: "metadata-file-picker",
        mode: model.picker ?? "workspace",
        open: model.picker !== null,
        title: model.picker === null ? "" : pickerTitles[model.picker],
        onOpenChange: () => MetadataMessage.ClosedPicker(),
        onPickDirectory: (path) => MetadataMessage.PickedDirectory({ path }),
        onPickFile: (path) => MetadataMessage.PickedSourceFile({ path }),
      }),
      FolderSourceParseModal<MetadataMessage>(h, {
        key: "metadata-folder-template",
        path: model.folderPath,
        onClose: MetadataMessage.ClosedFolderTemplate(),
        onConfirm: (folder) => MetadataMessage.ConfirmedFolderTemplate(folder),
      }),
      model.leaveRoute === null || model.overwrite !== null
        ? undefined
        : ModalScrim<MetadataMessage>(h, {
            key: "metadata-leave",
            ariaLabel: "Unsaved Metadata changes",
            onDismiss: () => MetadataMessage.LeaveCancelled(),
            children: [
              h.h2.class("text-lg font-semibold").children("Unsaved Metadata changes"),
              h.p.class(hintClass).children("Save your changes before leaving Metadata?"),
              model.status === "error"
                ? h.p.class("text-destructive").attr("role", "alert").children(model.notice)
                : undefined,
              model.errors.length
                ? h.ul
                    .class("list-disc space-y-1 pl-4 text-destructive")
                    .children(model.errors.map((error) => h.li.children(error)))
                : undefined,
              h.div.class("flex justify-end gap-2").children(
                Button(h, {
                  variant: "ghost",
                  size: "sm",
                  onPress: MetadataMessage.LeaveCancelled(),
                }).children("Cancel"),
                Button(h, {
                  disabled: model.status === "saving",
                  variant: "outline",
                  size: "sm",
                  onPress: MetadataMessage.LeaveWithoutSaving(),
                }).children("Skip Save"),
                Button(h, {
                  disabled: model.status === "saving",
                  size: "sm",
                  onPress: MetadataMessage.RequestedSave(),
                }).children("Save"),
              ),
            ],
          }),
      model.overwrite === null
        ? undefined
        : ModalScrim(h, {
            key: "metadata-overwrite",
            ariaLabel: "Replace assay.json?",
            onDismiss: () => MetadataMessage.CancelledOverwrite(),
            children: [
              h.h2.class("text-lg font-semibold").children("Replace assay.json?"),
              h.p.class(hintClass).children(model.overwrite.workspacePath),
              h.div.class("flex justify-end gap-2").children(
                Button(h, {
                  variant: "outline",
                  size: "sm",
                  onPress: MetadataMessage.CancelledOverwrite(),
                }).children("Cancel"),
                Button(h, {
                  size: "sm",
                  onPress: MetadataMessage.ConfirmedOverwrite(),
                }).children("Replace"),
              ),
            ],
          }),
    );
  },
});

export const MetadataEditor = MetadataEditorNoDeps.pipe(
  Component.provide([ReadSourceInspection.layer, SaveAssay.layer]),
);
