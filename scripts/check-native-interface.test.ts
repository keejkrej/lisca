import { describe, expect, it } from "vite-plus/test";

import {
  findNativeInterfaceDrift,
  hasNativeInterfaceDrift,
  readNativeInterface,
} from "./check-native-interface.ts";

const binding = `
export declare function openWorkspace(path: string): Promise<unknown>
export declare function loadFrame(source: unknown, frame: unknown): Promise<unknown>
export declare function interfaceVersion(): number
`;

const core = "pub const INTERFACE_VERSION: u32 = 2;";

describe("native interface invariant", () => {
  it("accepts matching bindings, exports, and a declared version", () => {
    const iface = readNativeInterface(
      binding,
      "export const interfaceVersion = native.interfaceVersion;\nexport const openWorkspace = native.openWorkspace;\nexport const loadFrame = native.loadFrame;\n",
      core,
    );
    expect(findNativeInterfaceDrift(iface)).toEqual({
      missingFromEsm: [],
      staleInEsm: [],
      bindingHasInterfaceVersion: true,
      coreVersion: 2,
    });
    expect(hasNativeInterfaceDrift(findNativeInterfaceDrift(iface))).toBe(false);
  });

  it("fails when a generated binding has no ESM export", () => {
    const iface = readNativeInterface(
      binding,
      "export const interfaceVersion = native.interfaceVersion;\nexport const openWorkspace = native.openWorkspace;\n",
      core,
    );
    const drift = findNativeInterfaceDrift(iface);
    expect(drift.missingFromEsm).toEqual(["loadFrame"]);
    expect(hasNativeInterfaceDrift(drift)).toBe(true);
  });

  it("fails when the loader keeps an export after the binding is removed", () => {
    const iface = readNativeInterface(
      binding,
      "export const interfaceVersion = native.interfaceVersion;\nexport const openWorkspace = native.openWorkspace;\nexport const loadFrame = native.loadFrame;\nexport const legacyMethod = native.legacyMethod;\n",
      core,
    );
    expect(findNativeInterfaceDrift(iface).staleInEsm).toEqual(["legacyMethod"]);
  });

  it("fails when the Rust interface version or declaration disappears", () => {
    const missingDeclaration = readNativeInterface(
      binding.replace("export declare function interfaceVersion(): number", ""),
      "export const interfaceVersion = native.interfaceVersion;\nexport const openWorkspace = native.openWorkspace;\nexport const loadFrame = native.loadFrame;\n",
      core,
    );
    expect(hasNativeInterfaceDrift(findNativeInterfaceDrift(missingDeclaration))).toBe(true);

    const missingVersion = readNativeInterface(
      binding,
      "export const interfaceVersion = native.interfaceVersion;\nexport const openWorkspace = native.openWorkspace;\nexport const loadFrame = native.loadFrame;\n",
      "",
    );
    expect(findNativeInterfaceDrift(missingVersion).coreVersion).toBeNull();
  });
});
