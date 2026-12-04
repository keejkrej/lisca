import { Atom } from "effect/reactivity";
import { liscaSessionStorage, readStorageJson, writeStorageJson } from "@lisca/utils";

const EXPERT_MODE_KEY = "lisca-expert-mode";

export const appExpertModeAtom = Atom.make<boolean>(
  readStorageJson<boolean>(liscaSessionStorage(), EXPERT_MODE_KEY) ?? false,
).pipe(Atom.keepAlive);

export function setAppExpertMode(value: boolean): void {
  writeStorageJson(liscaSessionStorage(), EXPERT_MODE_KEY, value);
}
