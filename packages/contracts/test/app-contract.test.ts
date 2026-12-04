import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import * as Result from "effect/Result";
import { describe, expect, it } from "vite-plus/test";

import { decodeJsonEither } from "../src/decode";
import { AppIdSchema } from "../src/schema/index";

const here = dirname(fileURLToPath(import.meta.url));
const openapi = JSON.parse(readFileSync(join(here, "..", "openapi.json"), "utf8")) as {
  paths: Record<string, Record<string, { operationId?: string }>>;
};

describe("single-app contract", () => {
  it("accepts only the lisca app id", () => {
    expect(Result.isSuccess(decodeJsonEither(AppIdSchema, "lisca"))).toBe(true);
    expect(Result.isFailure(decodeJsonEither(AppIdSchema, "studio"))).toBe(true);
    expect(Result.isFailure(decodeJsonEither(AppIdSchema, "aligner"))).toBe(true);
    expect(Result.isFailure(decodeJsonEither(AppIdSchema, "annotator"))).toBe(true);
  });

  it("serves the analysis and label-free routes under /app", () => {
    const operations = Object.values(openapi.paths)
      .flatMap((path) => Object.values(path))
      .map((operation) => operation.operationId)
      .filter((operationId): operationId is string => typeof operationId === "string");

    expect(Object.keys(openapi.paths).filter((path) => path.startsWith("/studio"))).toEqual([]);
    expect(operations.filter((operationId) => operationId.startsWith("studio."))).toEqual([]);
    expect(operations).toContain("app.startAnalysis");
    expect(openapi.paths["/app/label-free/health"]).toBeDefined();
  });
});
