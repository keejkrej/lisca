import { Subscription } from "@effect/ui";
import { Effect, Queue, Stream } from "effect";
import { Atom, AtomRegistry } from "effect/reactivity";

import {
  createInitialAppWizardState,
  readAppSession,
  appWizardAtom,
} from "@lisca/client/atoms/app-ui";

function createAppRegistry(): AtomRegistry.AtomRegistry {
  const registry = AtomRegistry.make();
  const wizardSession = readAppSession();
  registry.set(appWizardAtom, wizardSession ?? createInitialAppWizardState());
  return registry;
}

export let appRegistry: AtomRegistry.AtomRegistry = createAppRegistry();

/** Resets the shared atom registry (for tests). */
export function resetAppRegistry(): AtomRegistry.AtomRegistry {
  appRegistry.dispose();
  appRegistry = createAppRegistry();
  return appRegistry;
}

/** Updates a writable atom on the shared registry. */
export function setAppAtom<R, W>(atom: Atom.Writable<R, W>, update: W | ((current: R) => W)): void {
  const current = appRegistry.get(atom);
  const next = typeof update === "function" ? (update as (current: R) => W)(current) : update;
  appRegistry.set(atom, next);
}

/** Effect UI subscription that emits `message` whenever any of `atoms` changes. */
export function appAtomsSubscription<M>(key: string, atoms: readonly Atom.Atom<any>[], message: M) {
  return Subscription.make(key, atoms.length, () =>
    Stream.callback<M>((queue) => {
      const unsubscribes = atoms.map((atom) =>
        appRegistry.subscribe(atom, () => {
          Queue.offerUnsafe(queue, message);
        }),
      );
      return Effect.addFinalizer(() =>
        Effect.sync(() => {
          for (const unsub of unsubscribes) unsub();
        }),
      );
    }),
  );
}
