import type { AppAssayJson } from "@lisca/contracts/assay";
import { runClientEffect } from "@lisca/client/runtime";

import { appClient } from "../api/app-port";

export async function assayJsonExists(saveTo: string): Promise<boolean> {
  try {
    const list = await runClientEffect(appClient.listDirectory(saveTo));
    return list.entries.some((entry) => !entry.isDirectory && entry.name === "assay.json");
  } catch {
    return false;
  }
}

export async function writeAppAssayJson(saveTo: string, assayJson: AppAssayJson): Promise<void> {
  await runClientEffect(appClient.saveAssayJson(saveTo, JSON.stringify(assayJson, null, 2)));
}
