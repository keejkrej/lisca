import { Subscription } from "@effect/ui";
import { Effect, Queue, Stream } from "effect";

import type { AppTaskScope } from "./app-task-scope";

let openScope: AppTaskScope | null = null;
let requestedAt = 0;
const listeners = new Set<(scope: AppTaskScope | null) => void>();

function notify(): void {
  for (const listener of listeners) {
    listener(openScope);
  }
}

/**
 * Route changes and the dialog's first focus pass both dismiss a modal that
 * opens in the same turn. Hold the request across that window so Annotate and
 * Analysis can show the dialog the handoff asked for.
 */
export const APP_TASK_CENTER_OPEN_HOLD_MS = 600;

export function openAppTaskCenter(scope: AppTaskScope): void {
  requestedAt = Date.now();
  openScope = scope;
  notify();
}

export function appTaskCenterOpenScope(): AppTaskScope | null {
  return openScope;
}

export function appTaskCenterRequestedAt(): number {
  return requestedAt;
}

export function appTaskCenterOpenIsHeld(openedAt: number, now: number): boolean {
  return openedAt > 0 && now - openedAt < APP_TASK_CENTER_OPEN_HOLD_MS;
}

export function clearAppTaskCenterOpen(): void {
  openScope = null;
  requestedAt = 0;
  notify();
}

export function subscribeAppTaskCenterOpen(
  listener: (scope: AppTaskScope | null) => void,
): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function appTaskCenterOpenSubscription<M>(
  key: string,
  toMessage: (scope: AppTaskScope | null) => M,
) {
  return Subscription.make(key, "task-center-open", () =>
    Stream.callback<M>((queue) => {
      const stop = subscribeAppTaskCenterOpen((scope) => {
        Queue.offerUnsafe(queue, toMessage(scope));
      });
      return Effect.addFinalizer(() => Effect.sync(stop));
    }),
  );
}
