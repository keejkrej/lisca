import { StepDetailSchema, TaskDetailSchema, TaskListSchema } from "@lisca/contracts";
import { HostFilePickerPort, TaskCenterPort, type TaskCenterServiceShape } from "@lisca/instrument";
import { ShellServerProbe } from "@lisca/ui/shell";
import { Effect, Layer, Schema } from "effect";

import { FullstackApi } from "./api";

function runHost<A, E extends { readonly reason: string }>(
  effect: Effect.Effect<A, E>,
  signal?: AbortSignal,
): Promise<A> {
  return Effect.runPromise(
    Effect.mapError(effect, (error) => new Error(error.reason)),
    signal === undefined ? undefined : { signal },
  );
}

const hostFilePicker = Layer.effect(
  HostFilePickerPort,
  Effect.gen(function* () {
    const api = yield* FullstackApi;
    return {
      listDirectory: async (path) => {
        const directory = await runHost(api.listDirectory(path));
        return { ...directory, entries: [...directory.entries] };
      },
      userHomeDirectory: async () => null,
      createDirectory: async (parentPath, name) =>
        (await runHost(api.createDirectory(parentPath, name))).path,
      windowsDrives: async () => ({ windows: false, drives: [] }),
    };
  }),
);

function taskCenterService(api: typeof FullstackApi.Service): TaskCenterServiceShape {
  const taskDetail = Schema.decodeUnknownSync(TaskDetailSchema);
  const taskList = Schema.decodeUnknownSync(TaskListSchema);
  const stepDetail = Schema.decodeUnknownSync(StepDetailSchema);
  const gateway: TaskCenterServiceShape["gateway"] = {
    listTasks: (signal) => runHost(api.listTasks(), signal).then(taskList),
    getTask: (id, signal) => runHost(api.task(id), signal).then(taskDetail),
    getStep: (id, signal) => runHost(api.step(id), signal).then(stepDetail),
    cancelTask: (id, signal) => runHost(api.cancelTask(id), signal).then(taskDetail),
    dismissTask: (id, signal) => runHost(api.dismissTask(id), signal).then(taskDetail),
    cancelStep: (id, signal) => runHost(api.cancelStep(id), signal).then(taskDetail),
    retryStep: (id, signal) => runHost(api.retryStep(id), signal).then(taskDetail),
  };
  return {
    gateway,
    subscribe: ({ onSnapshot, onError }) => {
      const controller = new AbortController();
      let timeout: ReturnType<typeof setTimeout> | undefined;
      const poll = async () => {
        try {
          const tasks = await gateway.listTasks(controller.signal);
          if (!controller.signal.aborted) onSnapshot(tasks);
        } catch (error) {
          if (!controller.signal.aborted) onError(error);
        } finally {
          if (!controller.signal.aborted) timeout = setTimeout(() => void poll(), 1_000);
        }
      };
      void poll();
      return () => {
        controller.abort();
        clearTimeout(timeout);
      };
    },
  };
}

export const hostControls = Layer.mergeAll(
  hostFilePicker,
  Layer.effect(TaskCenterPort, FullstackApi.pipe(Effect.map(taskCenterService))),
  Layer.effect(
    ShellServerProbe,
    FullstackApi.pipe(Effect.map((api) => () => runHost(api.listTasks()))),
  ),
);
