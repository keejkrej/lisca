import { UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import {
  formatPositionChip,
  parseLabelPositionList,
  type PositionCatalog,
} from "@lisca/client/app/position-index";
import {
  commitDisplayPositionDraft,
  formatIndexChip,
  formatStoredPositions,
  mergePositionRanges,
  storedPositionRanges,
  type StoredPositionRange,
} from "@lisca/client/app/sample-positions";
import { Button } from "@lisca/ui/button";
import { Field, FieldLabel } from "@lisca/ui/field";
import { Input } from "@lisca/ui/input";
import { Schema } from "effect";

const CatalogSchema = Schema.NullOr(
  Schema.Struct({
    kind: Schema.Literals(["folder", "nd2", "czi"]),
    ids: Schema.Array(Schema.Number),
    labels: Schema.Array(Schema.String),
  }),
);

export const SampleRowEvents = UiSchema.TaggedEnum({
  ChangedName: { id: Schema.String, value: Schema.String },
  ChangedPositions: { id: Schema.String, positions: Schema.String },
  ChangedSegmentation: { id: Schema.String, value: Schema.String },
  ChangedSignal: { id: Schema.String, value: Schema.String },
  Removed: { id: Schema.String },
});
export type SampleRowEvent = typeof SampleRowEvents.Type;

const SampleRowMessage = UiSchema.TaggedEnum({
  ChangedName: { value: Schema.String },
  ChangedDraft: { value: Schema.String },
  CommittedDraft: {},
  RemovedRange: { start: Schema.Number, end: Schema.Number },
  RemovedLastRange: {},
  ChangedSegmentation: { value: Schema.String },
  ChangedSignal: { value: Schema.String },
  Removed: {},
});

export interface SampleRowProps {
  readonly id: string;
  readonly name: string;
  readonly positions: string;
  readonly segmentation: string;
  readonly signal: string;
  readonly catalog: PositionCatalog | null;
  readonly sourceError: string | null;
}

const chipLabel = (range: StoredPositionRange, catalog: PositionCatalog | null): string =>
  catalog === null ? formatIndexChip(range) : formatPositionChip(range, catalog);

/** The editor's one row. It owns only the in-progress position text. */
const SampleRowComponent = Html.component({
  name: "MetadataSampleRow",
  props: Schema.Struct({
    id: Schema.String,
    name: Schema.String,
    positions: Schema.String,
    segmentation: Schema.String,
    signal: Schema.String,
    catalog: CatalogSchema,
    sourceError: Schema.NullOr(Schema.String),
  }),
  model: Schema.Struct({
    draft: Schema.String,
    invalid: Schema.Boolean,
  }),
  message: SampleRowMessage,
  events: SampleRowEvents,
}).make({
  init: () => ({ draft: "", invalid: false }),
  update: {
    ChangedName: ($, { value }) => $.emit(SampleRowEvents.ChangedName({ id: $.props.id, value })),
    ChangedDraft: ($, { value }) => $.evolve({ draft: value, invalid: false }),
    CommittedDraft: ($) => {
      const catalog = $.props.catalog as PositionCatalog | null;
      const draft = $.model.draft;
      if (draft.trim() === "") return $.evolve({ invalid: false });
      if (catalog === null) {
        const next = commitDisplayPositionDraft($.props.positions, draft, true);
        if (next.invalid) return $.evolve({ invalid: true });
        if (next.draft.trim() !== "") return $.evolve({ invalid: true });
        return next.positions === $.props.positions
          ? $.evolve({ draft: "", invalid: false })
          : $.evolve({ draft: "", invalid: false }).emit(
              SampleRowEvents.ChangedPositions({
                id: $.props.id,
                positions: next.positions,
              }),
            );
      }
      const parsed = parseLabelPositionList(draft, catalog);
      if (parsed.invalid.length > 0) return $.evolve({ invalid: true });
      const positions = formatStoredPositions(
        mergePositionRanges([...storedPositionRanges($.props.positions), ...parsed.ranges]),
      );
      return $.evolve({ draft: "", invalid: false }).emit(
        SampleRowEvents.ChangedPositions({ id: $.props.id, positions }),
      );
    },
    RemovedRange: ($, { start, end }) => {
      const ranges = storedPositionRanges($.props.positions);
      const remaining = ranges.filter((range) => range.start !== start || range.end !== end);
      return $.emit(
        SampleRowEvents.ChangedPositions({
          id: $.props.id,
          positions: formatStoredPositions(remaining),
        }),
      );
    },
    RemovedLastRange: ($) => {
      if ($.model.draft !== "") return $.model;
      const ranges = storedPositionRanges($.props.positions);
      if (ranges.length === 0) return $.model;
      return $.emit(
        SampleRowEvents.ChangedPositions({
          id: $.props.id,
          positions: formatStoredPositions(ranges.slice(0, -1)),
        }),
      );
    },
    ChangedSegmentation: ($, { value }) =>
      $.emit(SampleRowEvents.ChangedSegmentation({ id: $.props.id, value })),
    ChangedSignal: ($, { value }) =>
      $.emit(SampleRowEvents.ChangedSignal({ id: $.props.id, value })),
    Removed: ($) => $.emit(SampleRowEvents.Removed({ id: $.props.id })),
  },
  view: (h, model) => {
    const catalog = h.props.catalog as PositionCatalog | null;
    const ranges = storedPositionRanges(h.props.positions);
    const chips = ranges.map((range) =>
      Button(h, {
        variant: "secondary",
        size: "xs",
        ariaLabel: `Remove ${chipLabel(range, catalog)}`,
        onPress: SampleRowMessage.RemovedRange({ start: range.start, end: range.end }),
      })
        .key(`position-${range.start}-${range.end}`)
        .children(chipLabel(range, catalog)),
    );
    return h.div
      .class("flex flex-col gap-3 rounded-md border border-border p-3")
      .attr("data-testid", "sample-row")
      .children(
        h.div.class("flex items-end gap-3").children(
          Field(h, { class: "w-full gap-1" }).children(
            FieldLabel(h, { for: `${h.props.id}-name` }).children("Name"),
            Input(h, {
              id: `${h.props.id}-name`,
              name: `sample-name-${h.props.id}`,
              ariaLabel: "Name",
              value: h.props.name,
              onInput: (value) => SampleRowMessage.ChangedName({ value }),
            }),
          ),
          Button(h, {
            variant: "ghost",
            size: "sm",
            ariaLabel: "Remove sample",
            onPress: SampleRowMessage.Removed(),
          }).children("Remove"),
        ),
        Field(h, { class: "w-full gap-1" }).children(
          FieldLabel(h, { for: `${h.props.id}-positions` }).children("Positions"),
          h.div.class("flex flex-wrap items-center gap-1").children(chips),
          Input(h, {
            id: `${h.props.id}-positions`,
            name: `sample-positions-${h.props.id}`,
            ariaLabel: "Positions",
            value: model.draft,
            placeholder: catalog === null ? "1-5, 21-25" : "Source labels",
            onInput: (value) => SampleRowMessage.ChangedDraft({ value }),
          })
            .attr("autocomplete", "off")
            .attr("aria-invalid", model.invalid ? "true" : undefined)
            .on("blur", SampleRowMessage.CommittedDraft())
            .on("keydown", ({ key }) =>
              key === "Enter"
                ? SampleRowMessage.CommittedDraft()
                : key === "Backspace"
                  ? SampleRowMessage.RemovedLastRange()
                  : undefined,
            ),
        ),
        h.div.class("grid grid-cols-2 gap-3").children(
          Field(h, { class: "gap-1" }).children(
            FieldLabel(h, { for: `${h.props.id}-segmentation` }).children("Segmentation channel"),
            Input(h, {
              id: `${h.props.id}-segmentation`,
              name: `sample-segmentation-${h.props.id}`,
              ariaLabel: "Segmentation channel",
              value: h.props.segmentation,
              placeholder: "Use assay",
              onInput: (value) => SampleRowMessage.ChangedSegmentation({ value }),
            }),
          ),
          Field(h, { class: "gap-1" }).children(
            FieldLabel(h, { for: `${h.props.id}-signal` }).children("Signal channel"),
            Input(h, {
              id: `${h.props.id}-signal`,
              name: `sample-signal-${h.props.id}`,
              ariaLabel: "Signal channel",
              value: h.props.signal,
              placeholder: "Use assay",
              onInput: (value) => SampleRowMessage.ChangedSignal({ value }),
            }),
          ),
        ),
        model.invalid
          ? h.p
              .attr("role", "alert")
              .class("text-destructive")
              .children("Positions must match the source labels. Separate ranges with a comma.")
          : h.props.sourceError !== null
            ? h.p.attr("role", "alert").class("text-destructive").children(h.props.sourceError)
            : undefined,
      );
  },
});

export function MetadataSampleRow<M>(
  h: Html.H<M>,
  options: {
    readonly key: string;
    readonly props: SampleRowProps;
    readonly onEmit: {
      readonly ChangedName: (event: {
        readonly id: string;
        readonly value: string;
      }) => M | undefined;
      readonly ChangedPositions: (event: {
        readonly id: string;
        readonly positions: string;
      }) => M | undefined;
      readonly ChangedSegmentation: (event: {
        readonly id: string;
        readonly value: string;
      }) => M | undefined;
      readonly ChangedSignal: (event: {
        readonly id: string;
        readonly value: string;
      }) => M | undefined;
      readonly Removed: (event: { readonly id: string }) => M | undefined;
    };
  },
) {
  return SampleRowComponent(h, {
    key: options.key,
    props: options.props,
    onEmit: options.onEmit,
  });
}
