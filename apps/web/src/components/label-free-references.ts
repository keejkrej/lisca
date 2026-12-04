import { runClientEffect } from "@lisca/client/runtime";
import type { LabelFreeClient } from "@lisca/instrument";

import { appClient, toErrorMessage } from "../api/app-port";

export const appLabelFreeClient: LabelFreeClient = {
  health: () => runClientEffect(appClient.labelFreeHealth()),
  saveKey: (apiKey, provider) => runClientEffect(appClient.saveLabelFreeKey(apiKey, provider)),
  listReferences: (workspacePath) =>
    runClientEffect(appClient.listLabelFreeReferences(workspacePath)),
  buildReferences: (workspacePath, name) =>
    runClientEffect(appClient.buildLabelFreeReferences(workspacePath, name)),
  classify: (workspacePath, name, limit) =>
    runClientEffect(appClient.classifyLabelFree(workspacePath, name, limit)),
  formatError: toErrorMessage,
};
