import type { Router } from "@effect/ui";
import { BrowserRouter } from "@effect/ui/html";
import { HostFilePickerPort, LabelFreeClientPort, TaskCenterPort } from "@lisca/instrument";
import { createLiscaWebApp, type LiscaWebAppConfig } from "@lisca/web-app";
import { Layer } from "effect";

import { appHostOperations } from "./api/app-port";
import { appLabelFreeClient } from "./components/label-free-references";
import { appTaskCenterService } from "./components/app-task-center";
import "./index.css";
import { AppRoute } from "./navigation/app-router";
import { LiscaApp } from "./routes/__root";

createLiscaWebApp<Router.Services>({
  // `createLiscaWebApp` mounts `ShellThemeProvider`, `ShellServerProvider`, and `ShellWorkspaceProvider`
  // around `App`, satisfying `LiscaApp`'s shared-context requirements at runtime.
  App: LiscaApp as unknown as LiscaWebAppConfig<Router.Services>["App"],
  appId: "lisca",
  probe: () => appHostOperations.userHomeDirectory(),
  layer: Layer.mergeAll(
    BrowserRouter.layerHash({ routes: AppRoute }),
    Layer.succeed(HostFilePickerPort, appHostOperations),
    Layer.succeed(TaskCenterPort, appTaskCenterService),
    Layer.succeed(LabelFreeClientPort, appLabelFreeClient),
  ),
});
