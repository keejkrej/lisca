import { Component, Query } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { Effect, Schema } from "effect";
import { AsyncResult } from "effect/reactivity";

import { FullstackApi } from "../api";
import { InferenceStatusSchema, NativeUnavailable } from "../types";

class ReadInferenceStatus extends Query.Service<ReadInferenceStatus>()(
  "fullstack/ReadInferenceStatus",
  {
    args: {},
    success: InferenceStatusSchema,
    error: NativeUnavailable,
    staleTime: "30 seconds",
  },
) {
  static readonly layer = this.toLayer(Effect.map(FullstackApi, (api) => api.readInferenceStatus));
}

const InferenceStatusNoDeps = Html.component({
  name: "HostedInferenceStatus",
  props: Schema.Struct({}),
  model: Schema.Struct({}),
  message: Schema.Never,
  queries: {
    health: { query: ReadInferenceStatus, args: () => ({}) },
  },
}).make({
  init: () => ({}),
  update: ($) => $.model,
  view: (h) =>
    h.div.class("flex flex-col gap-4").children(
      AsyncResult.match(h.queries.health, {
        onInitial: () =>
          h.p
            .attr("role", "status")
            .class("text-sm text-muted-foreground")
            .children("Checking inference status…"),
        onFailure: () =>
          h.p
            .attr("role", "alert")
            .class("text-sm text-destructive")
            .children("The host did not report its inference status."),
        onSuccess: ({ value }) =>
          h.div
            .class("flex flex-col gap-2 text-sm")
            .children(
              h.p
                .class("text-muted-foreground")
                .children(
                  "Label-free assays embed annotated reference frames and sample time series.",
                ),
              h.dl
                .class("grid grid-cols-[auto_1fr] gap-x-4 gap-y-2")
                .children(
                  h.dt.class("font-medium").children("Provider"),
                  h.dd.children(value.provider === "ollama" ? "Ollama" : "OpenRouter"),
                  h.dt.class("font-medium").children("Model"),
                  h.dd.children(`${value.modelId} (${value.dimensions} dimensions)`),
                  h.dt.class("font-medium").children("Status"),
                  h.dd.children(value.configured ? "Configured" : "Needs configuration"),
                ),
              h.p
                .class("text-muted-foreground")
                .children("The host manages provider configuration."),
            ),
      }),
    ),
});

export const HostedInferenceStatus = InferenceStatusNoDeps.pipe(
  Component.provide(ReadInferenceStatus.layer),
);
