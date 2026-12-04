import path from "node:path";
import { describe, expect, it } from "vite-plus/test";

import { FIXTURE_ASSAYS, FIXTURE_STAGES } from "../packages/fixtures/src/materialize.ts";
import { defaultMockOut, parseMockArgs, MOCK_ASSAYS, MOCK_STAGES } from "./dev-mock.ts";

const repoRoot = path.resolve(import.meta.dirname, "..");

describe("LiSCA browser mock args", () => {
  it("defaults to an analyzed transfection workspace that is replaced each run", () => {
    const parsed = parseMockArgs([], repoRoot);
    expect(parsed).toEqual({
      ok: true,
      assay: "transfection",
      stage: "analyzed",
      out: defaultMockOut(repoRoot),
      force: true,
    });
  });

  it("leaves a custom directory alone unless --force is set", () => {
    expect(parseMockArgs(["--out", "custom-ws"], repoRoot)).toMatchObject({
      ok: true,
      out: path.resolve("custom-ws"),
      force: false,
    });
    expect(parseMockArgs(["--out", "custom-ws", "--force"], repoRoot)).toMatchObject({
      force: true,
    });
  });

  it("accepts the other shipping assay and an earlier workspace stage", () => {
    expect(
      parseMockArgs(["--assay", "killing-death-reporter", "--stage", "cropped"], repoRoot),
    ).toMatchObject({ ok: true, assay: "killing-death-reporter", stage: "cropped" });
  });

  it("rejects the source stage because it has no assay.json", () => {
    const parsed = parseMockArgs(["--stage", "source"], repoRoot);
    expect(parsed.ok).toBe(false);
    if (!parsed.ok) expect(parsed.error).toMatch(/not a workspace/);
  });

  it("rejects an unknown assay", () => {
    const parsed = parseMockArgs(["--assay", "landing"], repoRoot);
    expect(parsed.ok).toBe(false);
  });

  it("materializes into .mock by default", () => {
    expect(defaultMockOut(repoRoot)).toBe(path.resolve(repoRoot, ".mock"));
  });

  it("stays aligned with the fixture generator", () => {
    expect([...MOCK_ASSAYS]).toEqual([...FIXTURE_ASSAYS]);
    expect(["source", ...MOCK_STAGES]).toEqual([...FIXTURE_STAGES]);
  });

  it("opens the fixture on the shared mock fullstack port", async () => {
    const { FULLSTACK_PORTS, fullstackUrl } = await import("./dev.ts");
    expect(FULLSTACK_PORTS.mock).toBe(18777);
    expect(fullstackUrl(FULLSTACK_PORTS.mock, defaultMockOut(repoRoot))).toContain(
      "http://127.0.0.1:18777/assay?workspace=",
    );
  });
});
