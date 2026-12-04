import type { Html } from "@effect/ui/html";

import { AppNavRail } from "./app-nav-rail";

export function AppLeft<M>(h: Html.H<M>, options?: { readonly key?: string | undefined }) {
  return AppNavRail(h, {
    key: options?.key ?? "app-nav-rail",
  });
}
