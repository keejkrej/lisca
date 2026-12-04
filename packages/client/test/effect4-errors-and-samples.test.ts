import { HttpClientError, HttpClientRequest, HttpClientResponse } from "effect/http";
import { describe, expect, it } from "vite-plus/test";

import {
  createInitialAppWizardState,
  appWizardActions,
  type AppWizardData,
} from "../src/atoms/app-ui";
import { toFetchErrorMessage } from "../src/infra/errors";
import { appAssayJsonPathForSaveTo } from "../src/session/work-session";

describe("Effect 4 error formatting, sample IDs, and Windows assay paths", () => {
  it("reports server unreachable for Effect 4 HttpClientError TransportError", () => {
    const request = HttpClientRequest.get("http://127.0.0.1:19767/app/scan");
    const err = new HttpClientError.HttpClientError({
      reason: new HttpClientError.TransportError({
        request,
        cause: new TypeError("Failed to fetch"),
      }),
    });
    expect(toFetchErrorMessage(err, "Scan failed")).toBe("Scan failed: server unreachable");
  });

  it("reports non-JSON API response for Effect 4 DecodeError with SyntaxError", () => {
    const request = HttpClientRequest.get("http://127.0.0.1:19767/app/scan");
    const response = HttpClientResponse.fromWeb(request, new Response("<html></html>"));
    const err = new HttpClientError.HttpClientError({
      reason: new HttpClientError.DecodeError({
        request,
        response,
        cause: new SyntaxError("Unexpected token '<'"),
      }),
    });
    expect(toFetchErrorMessage(err, "Scan failed")).toMatch(/non-JSON response/);
  });

  it("generates strictly unique sample IDs after removing an earlier sample", () => {
    let state: AppWizardData = createInitialAppWizardState();
    const set = (update: AppWizardData | ((prev: AppWizardData) => AppWizardData)) => {
      state = typeof update === "function" ? update(state) : update;
    };

    expect(state.samples.map((row) => row.id)).toEqual(["sample:0", "sample:1"]);

    appWizardActions.removeSample(set, 0);
    appWizardActions.addSample(set);
    const ids = state.samples.map((row) => row.id);
    expect(new Set(ids).size).toBe(ids.length);
    expect(ids).toEqual(["sample:1", "sample:2"]);
  });

  it("preserves Windows backslash paths in appAssayJsonPathForSaveTo", () => {
    expect(appAssayJsonPathForSaveTo("C:\\data\\workspace\\")).toBe(
      "C:\\data\\workspace\\assay.json",
    );
    expect(appAssayJsonPathForSaveTo("C:\\data\\workspace")).toBe(
      "C:\\data\\workspace\\assay.json",
    );
    expect(appAssayJsonPathForSaveTo("/data/workspace/")).toBe("/data/workspace/assay.json");
  });
});
