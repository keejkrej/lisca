import type { AppAnyRouteTo, AppRouteTo } from "./app-router";

export type { AppAnyRouteTo, AppRouteTo };

export function appNavigate(navigate: (to: AppAnyRouteTo) => void, to: AppRouteTo): void {
  navigate(to);
}
