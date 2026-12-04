import { toFetchErrorMessage } from "@lisca/client/errors";
import { createAppPort } from "@lisca/client/ports/app";
import { toHostFilePickerOperations } from "@lisca/web-app";

export const appClient = createAppPort();
export const toErrorMessage = toFetchErrorMessage;

/** Promise-based host operations for `@lisca/ui` file pickers. */
export const appHostOperations = toHostFilePickerOperations(appClient);
