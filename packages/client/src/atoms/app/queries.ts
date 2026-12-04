import type { RoiWorkspaceScan, WorkspaceScan } from "@lisca/contracts";

import type { AppDataPort } from "../../ports/types";
import { createAnnotateQueryAtoms, type AnnotateQueryAtoms } from "../annotate-queries";
import type { AppRuntime } from "../runtime";
import { createSourceQueryAtoms, type SourceQueryAtoms } from "../source-queries";

export type AppQueryAtoms = SourceQueryAtoms & AnnotateQueryAtoms;

export function createAppQueryAtoms(runtime: AppRuntime, port: AppDataPort): AppQueryAtoms {
  return {
    ...createSourceQueryAtoms(runtime, port),
    ...createAnnotateQueryAtoms(runtime, port),
  };
}

export type { WorkspaceScan, RoiWorkspaceScan };
