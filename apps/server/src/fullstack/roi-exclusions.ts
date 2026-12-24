import { lstat, mkdir, open, readFile, rename, rm } from "node:fs/promises";
import { dirname, join } from "node:path";
import { isDeepStrictEqual } from "node:util";
import { Schema } from "effect";

import { ExcludedRoisDocumentSchema, type ExcludedRoisDocument } from "./shared";

const readRegularFile = async (path: string): Promise<string | undefined> => {
  try {
    if (!(await lstat(dirname(path))).isDirectory() || !(await lstat(path)).isFile())
      throw new Error("Expected a regular workspace file.");
    return await readFile(path, "utf8");
  } catch (cause) {
    if ((cause as NodeJS.ErrnoException).code === "ENOENT") return undefined;
    throw cause;
  }
};

const published = Schema.fromJsonString(
  Schema.Struct({
    samples: Schema.Record(Schema.String, Schema.Array(Schema.Number.check(Schema.isUint32()))),
    sample_names: Schema.optional(Schema.Record(Schema.String, Schema.String)),
  }),
);

export const publishedOwnership = async (workspace: string) => {
  try {
    const text = await readRegularFile(join(workspace, ".lisca-analysis-results.json"));
    return text === undefined ? undefined : Schema.decodeUnknownSync(published)(text);
  } catch {
    throw new Error("Could not verify sample positions from .lisca-analysis-results.json.");
  }
};

export const assayJsonForOwnership = (workspace: string) =>
  readRegularFile(join(workspace, "assay.json"));

export const readExclusions = async (workspace: string): Promise<ExcludedRoisDocument> => {
  const text = await readRegularFile(join(workspace, "analysis", "excluded-rois.json")).catch(
    () => {
      throw new Error("Could not read analysis/excluded-rois.json.");
    },
  );
  if (text === undefined) return { version: 1, excluded: [] };
  try {
    return Schema.decodeUnknownSync(Schema.fromJsonString(ExcludedRoisDocumentSchema))(text);
  } catch {
    throw new Error(
      "Invalid analysis/excluded-rois.json. Repair the file before editing exclusions.",
    );
  }
};

// The staging file also serializes independent hosts. Compare the displayed
// snapshot while we own it, then publish by rename so readers see a whole file.
export const saveExclusions = async (
  workspace: string,
  document: ExcludedRoisDocument,
  expected: ExcludedRoisDocument,
) => {
  const dir = join(workspace, "analysis");
  await mkdir(dir, { recursive: true });
  if (!(await lstat(dir)).isDirectory()) throw new Error("Expected an analysis directory.");
  const staged = join(dir, ".excluded-rois.pending");
  const file = await open(staged, "wx").catch((cause) => {
    if ((cause as NodeJS.ErrnoException).code === "EEXIST")
      throw new Error(
        "An exclusion save is pending. Reload and retry. If this persists, check analysis/.excluded-rois.pending.",
      );
    throw cause;
  });
  try {
    try {
      if (!isDeepStrictEqual(await readExclusions(workspace), expected))
        throw new Error("Exclusions changed in another window. Reload and try again.");
      await file.writeFile(JSON.stringify(document, null, 2) + "\n");
    } finally {
      await file.close();
    }
    await rename(staged, join(dir, "excluded-rois.json"));
  } catch (cause) {
    await rm(staged, { force: true });
    throw cause;
  }
};
