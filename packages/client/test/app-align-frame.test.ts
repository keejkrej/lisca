import type { FrameRequest, WorkspaceScan } from "@lisca/contracts";
import { beforeEach, describe, expect, it } from "vite-plus/test";

import {
  clearAppAlignFrameMemory,
  lockedAppSelection,
  recallAppAlignChannel,
  recallAppAlignFrame,
  recallAppAlignZ,
  rememberAppAlignChannel,
  rememberAppAlignFrame,
  rememberAppAlignZ,
  appAlignFrameDefault,
  appAlignFrameMemoryKey,
  appAlignPositionNav,
} from "../src/app/source";

const scan: WorkspaceScan = {
  positions: [61, 62, 63, 64],
  channels: [0, 1],
  times: [10, 20, 30],
  zSlices: [0, 1],
};

const current: FrameRequest = { pos: 61, channel: 2, time: 0, z: 4 };

describe("app align frame", () => {
  beforeEach(() => clearAppAlignFrameMemory());

  it("uses the first frame for killing and the last frame for transfection", () => {
    expect(appAlignFrameDefault("killing-death-reporter")).toBe("first");
    expect(appAlignFrameDefault("killing-engagement")).toBe("first");
    expect(appAlignFrameDefault("lnp-binding")).toBe("first");
    expect(appAlignFrameDefault("transfection")).toBe("last");
    expect(appAlignFrameDefault(null)).toBe("last");

    expect(lockedAppSelection(scan, current, scan.positions, { frameDefault: "first" })).toEqual({
      pos: 61,
      channel: 0,
      time: 10,
      z: 0,
    });
    expect(lockedAppSelection(scan, current, scan.positions, { frameDefault: "last" })).toEqual({
      pos: 61,
      channel: 0,
      time: 30,
      z: 0,
    });
  });

  it("keeps a remembered frame, including frame 0 on a last-frame assay", () => {
    const transfection: WorkspaceScan = { ...scan, times: [0, 10, 20] };
    expect(
      lockedAppSelection(transfection, current, transfection.positions, {
        frameDefault: "last",
        rememberedTime: 0,
      }),
    ).toEqual({ pos: 61, channel: 0, time: 0, z: 0 });
  });

  it("falls back to the assay default when the remembered frame is not in the scan", () => {
    expect(
      lockedAppSelection(scan, current, scan.positions, {
        frameDefault: "first",
        rememberedTime: 99,
      }).time,
    ).toBe(10);
  });

  it("clamps the position into the assay list before recalling its frame", () => {
    expect(
      lockedAppSelection(scan, { ...current, pos: 1 }, [61, 62], {
        frameDefault: "last",
        rememberedTime: 20,
      }),
    ).toEqual({ pos: 61, channel: 0, time: 20, z: 0 });
  });

  it("resets channel to 0 on a new position and keeps a chosen channel there", () => {
    expect(
      lockedAppSelection(scan, { ...current, pos: 62, channel: 1 }, scan.positions, {
        frameDefault: "last",
      }),
    ).toEqual({ pos: 62, channel: 0, time: 30, z: 0 });

    expect(
      lockedAppSelection(scan, { ...current, channel: 1 }, scan.positions, {
        frameDefault: "last",
        rememberedChannel: 1,
      }),
    ).toEqual({ pos: 61, channel: 1, time: 30, z: 0 });

    expect(
      lockedAppSelection(scan, current, scan.positions, {
        frameDefault: "last",
        rememberedChannel: 99,
      }).channel,
    ).toBe(0);
  });

  it("remembers a frame per position and per assay", () => {
    const killing = appAlignFrameMemoryKey({
      workspacePath: "/data/run",
      source: { kind: "nd2", path: "/data/run.nd2" },
      assayId: "killing-death-reporter",
    });
    const transfection = appAlignFrameMemoryKey({
      workspacePath: "/data/run",
      source: { kind: "nd2", path: "/data/run.nd2" },
      assayId: "transfection",
    });
    rememberAppAlignFrame(killing, 61, 20);
    expect(recallAppAlignFrame(killing, 61)).toBe(20);
    expect(recallAppAlignFrame(killing, 62)).toBeUndefined();
    expect(recallAppAlignFrame(transfection, 61)).toBeUndefined();
    rememberAppAlignChannel(killing, 61, 1);
    expect(recallAppAlignChannel(killing, 61)).toBe(1);
    expect(recallAppAlignChannel(killing, 62)).toBeUndefined();
    expect(recallAppAlignChannel(transfection, 61)).toBeUndefined();
    rememberAppAlignZ(killing, 61, 1);
    expect(recallAppAlignZ(killing, 61)).toBe(1);
    expect(recallAppAlignZ(killing, 62)).toBeUndefined();
    const z61 = recallAppAlignZ(killing, 61);
    const z62 = recallAppAlignZ(killing, 62);
    expect(
      lockedAppSelection(scan, current, scan.positions, {
        frameDefault: "first",
        ...(z61 !== undefined ? { rememberedZ: z61 } : {}),
      }).z,
    ).toBe(1);
    expect(
      lockedAppSelection(scan, { ...current, pos: 62 }, scan.positions, {
        frameDefault: "first",
        ...(z62 !== undefined ? { rememberedZ: z62 } : {}),
      }).z,
    ).toBe(0);
  });

  it("enables Next on the first position and Back on the last", () => {
    expect(appAlignPositionNav([61, 62, 63, 64], 61)).toEqual({
      canGoBack: false,
      canGoNext: true,
    });
    expect(appAlignPositionNav([61, 62, 63, 64], 63)).toEqual({
      canGoBack: true,
      canGoNext: true,
    });
    expect(appAlignPositionNav([61, 62, 63, 64], 64)).toEqual({
      canGoBack: true,
      canGoNext: false,
    });
    expect(appAlignPositionNav([61, 62, 63, 64], 0)).toEqual({
      canGoBack: false,
      canGoNext: false,
    });
  });
});
