import { once } from "node:events";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { Effect } from "effect";

import { buildClientBundle } from "../src/fullstack/client-build";
import { makeHandler } from "../src/fullstack/server";
import { fakeFullstackApi } from "./support";

const viewport = { width: 1440, height: 900, scale: 1 };
const tolerance = 1;
const timeoutMs = 30_000;
const runeLayoutTime = 0.2;
const themes = ["light", "dark"] as const;
type Theme = (typeof themes)[number];

const newButton = {
  name: "New button",
  rune: "workspace-new",
  web: 'aside[aria-label="Right panel"] button',
  text: "New",
  accessibleName: "New",
} as const;

const scene = [
  { name: "workflow rail", rune: "workflow-rail", web: 'aside[aria-label="Left panel"]' },
  { name: "top bar", rune: "header", web: '[data-slot="app-shell-top-bar"]' },
  { name: "action rail", rune: "instrument-rail", web: 'aside[aria-label="Right panel"]' },
  { name: "paper", rune: "content", web: "#main-content" },
  {
    name: "Open button",
    rune: "workspace-open",
    web: 'button[aria-label="Open existing assay"]',
    text: "Open",
    accessibleName: "Open existing assay",
  },
  newButton,
] as const;

const selectedAssay = '[aria-label="Assay type"] button[aria-pressed="true"]';

const paletteScene = [
  { ...newButton, surface: "primary" },
  {
    name: "selected research field",
    rune: "workspace-research-lnp",
    web: '[aria-label="Research field"] button[aria-pressed="true"]',
    surface: "selected",
    restingBorder: true,
  },
  {
    name: "selected assay workflow",
    rune: "workspace-assay-transfection",
    web: selectedAssay,
    surface: "selectedTile",
    restingBorder: true,
  },
  {
    name: "unselected assay workflow",
    rune: "workspace-assay-lnp-binding",
    web: '[aria-label="Assay type"] button[aria-pressed="false"]',
    surface: "layer",
    restingBorder: true,
  },
  {
    name: "active workflow stage",
    rune: "workflow-selection-window",
    web: '[data-slot="app-step-window"]',
    surface: "selected",
  },
] as const;

const expectedPalette = {
  light: {
    primary: "#242424",
    selected: "#f2f2f2",
    selectedTile: "#eeeeee",
    layer: "#fafafa",
    border: "#0000001a",
    text: "#161616",
    focus: "#3b5cf6",
  },
  dark: {
    primary: "#5c5c5c",
    selected: "#2e2e2e",
    selectedTile: "#3a3a3a",
    layer: "#242424",
    border: "#ffffff1a",
    text: "#fafafa",
    focus: "#a2bcff",
  },
} as const;

type Bounds = readonly [x: number, y: number, width: number, height: number];

interface Control {
  readonly rect: Bounds;
  readonly accessibility?: { readonly name?: string; readonly role?: string };
  readonly text?: string;
  readonly radius: number;
  readonly disabled?: boolean;
}

interface WebCapture {
  readonly viewport: readonly [width: number, height: number];
  readonly scale: number;
  readonly dark: boolean;
  readonly controls: readonly Control[];
  readonly swatches: readonly {
    readonly fill: string;
    readonly border: string;
    readonly text: string;
  }[];
  readonly selectedCheck: {
    readonly width: number;
    readonly height: number;
    readonly color: string;
  };
  readonly cardFocus?: FocusPaint;
  readonly stageFocus?: FocusPaint;
}

interface FocusPaint {
  readonly color: string;
  readonly style: string;
  readonly width: string;
}

interface RuneCapture {
  readonly viewport: readonly [width: number, height: number];
  readonly scale: number;
  readonly dark_system: boolean;
  readonly elements: readonly (Control & {
    readonly key?: string;
    readonly fill?: string;
    readonly borderColor?: string;
    readonly color?: string;
  })[];
  readonly accessibility: RuneAccessibility;
}

interface RuneAccessibility {
  readonly key?: string;
  readonly name?: string;
  readonly role: string;
  readonly states?: readonly string[];
  readonly children?: readonly RuneAccessibility[];
}

interface ProtocolMessage {
  readonly id?: number;
  readonly method?: string;
  readonly error?: { readonly message: string };
  readonly result?: unknown;
}

class Inspector {
  private nextId = 0;

  constructor(
    private readonly socket: WebSocket,
    private readonly signal: AbortSignal,
  ) {}

  private waitFor(matches: (message: ProtocolMessage) => boolean): Promise<ProtocolMessage> {
    const { socket, signal } = this;
    return new Promise((resolve, reject) => {
      function stop() {
        socket.removeEventListener("message", receive);
        signal.removeEventListener("abort", abort);
      }
      function abort() {
        stop();
        reject(signal.reason);
      }
      function receive(event: MessageEvent<string>) {
        const message = JSON.parse(event.data) as ProtocolMessage;
        if (matches(message)) {
          stop();
          resolve(message);
        }
      }
      if (signal.aborted) abort();
      else {
        signal.addEventListener("abort", abort, { once: true });
        socket.addEventListener("message", receive);
      }
    });
  }

  event(method: string): Promise<ProtocolMessage> {
    return this.waitFor((message) => message.method === method);
  }

  closeBrowser(): void {
    if (this.socket.readyState === WebSocket.OPEN) {
      this.socket.send(JSON.stringify({ id: ++this.nextId, method: "Browser.close" }));
    }
  }

  async send<T = unknown>(method: string, params = {}): Promise<T> {
    const id = ++this.nextId;
    const reply = this.waitFor((message) => message.id === id);
    this.socket.send(JSON.stringify({ id, method, params }));
    const message = await reply.catch((cause: unknown) => {
      throw new Error(`Chromium stopped responding to ${method}`, { cause });
    });
    if (message.error !== undefined) throw new Error(`${method}: ${message.error.message}`);
    return message.result as T;
  }
}

async function evaluate<T>(inspector: Inspector, expression: string, returnByValue = true) {
  const { result, exceptionDetails } = await inspector.send<{
    readonly result: { readonly value?: T; readonly objectId?: string };
    readonly exceptionDetails?: {
      readonly text: string;
      readonly exception?: { readonly description: string };
    };
  }>("Runtime.evaluate", { expression, awaitPromise: true, returnByValue });
  if (exceptionDetails !== undefined)
    throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
  return result;
}

function findWebControl(web: string, text?: string): HTMLElement {
  const matches = Array.from(document.querySelectorAll<HTMLElement>(web)).filter(
    (node) => text === undefined || node.innerText.trim() === text,
  );
  if (matches.length !== 1)
    throw new Error(`Expected one ${web} ${text ?? ""}, found ${matches.length}`);
  return matches[0]!;
}

// Runs inside Chromium after hydration, with layout and fonts ready.
function captureWeb(
  find: typeof findWebControl,
  specs: readonly { web: string; text?: string }[],
  swatchSpecs: readonly { web: string; text?: string }[],
) {
  if (!Array.from(document.styleSheets).some((sheet) => sheet.href?.endsWith("/client.css"))) {
    throw new Error("The product stylesheet did not load");
  }
  const controls = specs.map(({ web, text }): Control => {
    const node = find(web, text);
    const { x, y, width, height } = node.getBoundingClientRect();
    return {
      rect: [x, y, width, height],
      radius: Number.parseFloat(getComputedStyle(node).borderTopLeftRadius),
      ...(node.matches("button")
        ? { text: node.innerText.trim(), disabled: node.matches(":disabled") }
        : {}),
    };
  });
  const swatches = swatchSpecs.map(({ web, text }) => {
    const styles = getComputedStyle(find(web, text));
    return { fill: styles.backgroundColor, border: styles.borderTopColor, text: styles.color };
  });
  const check = find('[data-slot="assay-selected-check"]');
  const { width, height } = check.getBoundingClientRect();
  return {
    viewport: [innerWidth, innerHeight],
    scale: devicePixelRatio,
    dark: document.documentElement.classList.contains("dark"),
    controls,
    swatches,
    selectedCheck: { width, height, color: getComputedStyle(check).color },
  } satisfies WebCapture;
}

async function captureTheme(inspector: Inspector): Promise<WebCapture> {
  const measure = `(${captureWeb})(${findWebControl}, ${JSON.stringify(scene)}, ${JSON.stringify(paletteScene)})`;
  const { value: capture } = await evaluate<WebCapture>(inspector, measure);
  if (capture === undefined) throw new Error("Chromium returned no Assay measurements");
  const controls: Control[] = [];
  for (const [index, control] of scene.entries()) {
    const measured = capture.controls[index]!;
    if (!("text" in control)) {
      controls.push(measured);
      continue;
    }
    const find = `(${findWebControl})(${JSON.stringify(control.web)}, ${JSON.stringify(control.text)})`;
    const { objectId } = await evaluate(inspector, find, false);
    if (objectId === undefined) throw new Error(`${control.name}: could not inspect accessibility`);
    const {
      nodes: [node],
    } = await inspector.send<{
      readonly nodes: readonly {
        readonly name?: { readonly value: string };
        readonly role?: { readonly value: string };
        readonly properties?: readonly {
          readonly name: string;
          readonly value: { readonly value: unknown };
        }[];
      }[];
    }>("Accessibility.getPartialAXTree", { objectId, fetchRelatives: false });
    if (node?.name === undefined || node.role === undefined)
      throw new Error(`${control.name}: missing role or name in Chromium accessibility tree`);
    const disabled = node.properties?.some(
      (property) => property.name === "disabled" && property.value.value === true,
    );
    controls.push({
      ...measured,
      disabled: measured.disabled === true || disabled === true,
      accessibility: { name: node.name.value, role: node.role.value },
    });
  }
  const stageFocus = await captureKeyboardFocus(
    inspector,
    'nav[aria-label="Primary"] a[data-active="true"]',
    "outline",
  );
  const cardFocus = await captureKeyboardFocus(inspector, selectedAssay, "borderTop");
  return { ...capture, controls, cardFocus, stageFocus };
}

async function captureKeyboardFocus(
  inspector: Inspector,
  selector: string,
  edge: "borderTop" | "outline",
): Promise<FocusPaint> {
  const event = { key: "Tab", code: "Tab", windowsVirtualKeyCode: 9 };
  for (let step = 0; step < 24; step += 1) {
    await inspector.send("Input.dispatchKeyEvent", { ...event, type: "keyDown" });
    await inspector.send("Input.dispatchKeyEvent", { ...event, type: "keyUp" });
    const { value } = await evaluate<FocusPaint | null>(
      inspector,
      `(async () => {
      const active = document.activeElement;
      if (!active?.matches(${JSON.stringify(selector)} + ":focus-visible")) return null;
      await new Promise((resolve) => requestAnimationFrame(resolve));
      await Promise.allSettled(active.getAnimations().map((animation) => animation.finished));
      const style = getComputedStyle(active);
      const paint = {
        color: style.${edge}Color,
        style: style.${edge}Style,
        width: style.${edge}Width,
      };
      active.blur();
      return paint;
    })()`,
    );
    if (value !== null && value !== undefined) return value;
  }
  throw new Error(`Keyboard Tab could not focus ${selector}.`);
}

async function readWebScenes(profile: string, url: string, signal: AbortSignal) {
  const portFile = join(profile, "DevToolsActivePort");
  let port: string | undefined;
  while (port === undefined) {
    if (signal.aborted) throw new Error("The isolated Chromium did not start its inspector.");
    const contents = await readFile(portFile, "utf8").catch(() => "");
    port = /^(\d+)\r?\n/.exec(contents)?.[1];
    if (port !== undefined) break;
    await Bun.sleep(30);
  }
  const targets = await fetch(`http://127.0.0.1:${port}/json/list`, { signal }).catch(
    (cause: unknown) => {
      throw new Error("Chromium inspector did not list its test page.", { cause });
    },
  );
  const pages = (await targets.json()) as {
    readonly type: string;
    readonly webSocketDebuggerUrl?: string;
  }[];
  const endpoint = pages.find((target) => target.type === "page")?.webSocketDebuggerUrl;
  if (endpoint === undefined) throw new Error("Chromium did not expose a test page");
  const socket = new WebSocket(endpoint);
  const inspector = new Inspector(socket, signal);
  try {
    await once(socket, "open", { signal }).catch((cause: unknown) => {
      throw new Error("Unable to connect to the isolated Chromium inspector", { cause });
    });
    await inspector.send("Page.enable");
    await inspector.send("Emulation.setDeviceMetricsOverride", {
      width: viewport.width,
      height: viewport.height,
      deviceScaleFactor: viewport.scale,
      mobile: false,
    });
    await Promise.all([
      inspector.event("Page.loadEventFired"),
      inspector.send("Page.navigate", { url }),
    ]).catch((cause: unknown) => {
      throw new Error("Chromium did not load the Assay page.", { cause });
    });
    await evaluate(
      inspector,
      `(async () => {
      while (!globalThis.liscaFullstackHydrated) await new Promise((resolve) => requestAnimationFrame(resolve));
      await document.fonts.ready;
    })()`,
    );
    const light = await captureTheme(inspector);
    await evaluate(
      inspector,
      `(async () => {
      document.querySelector('button[aria-label="Switch to dark theme"]').click();
      while (!document.documentElement.classList.contains("dark")) await new Promise((resolve) => requestAnimationFrame(resolve));
      await document.fonts.ready;
      await new Promise((resolve) => requestAnimationFrame(resolve));
      await Promise.allSettled(document.getAnimations().filter(
        (animation) => Number.isFinite(animation.effect?.getComputedTiming().endTime),
      ).map((animation) => animation.finished));
    })()`,
    );
    const dark = await captureTheme(inspector);
    return { light, dark };
  } finally {
    inspector.closeBrowser();
    socket.close();
  }
}

async function runWeb(browser: string, profile: string): Promise<Record<Theme, WebCapture>> {
  const bundle = await buildClientBundle();
  const { handler, dispose } = await Effect.runPromise(
    makeHandler(fakeFullstackApi().layer, {
      clientScript: bundle.script,
      clientStylesheet: bundle.stylesheet,
      clientIcon: bundle.icon,
    }),
  );
  const host = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch: (request) => handler(request) });
  const signal = AbortSignal.timeout(timeoutMs);
  try {
    const child = Bun.spawn(
      [
        browser,
        "--headless",
        "--disable-background-networking",
        "--no-first-run",
        "--no-default-browser-check",
        "--force-color-profile=srgb",
        "--remote-debugging-address=127.0.0.1",
        "--remote-debugging-port=0",
        `--user-data-dir=${profile}`,
        "about:blank",
      ],
      { stdout: "ignore", stderr: "pipe", signal },
    );
    const stderr = new Response(child.stderr).text();
    try {
      return await Promise.race([
        readWebScenes(profile, `http://127.0.0.1:${host.port}/assay`, signal),
        child.exited.then(async (status) => {
          throw new Error(
            `Chromium exited before measuring Assay (${status}). ${(await stderr).trim()}`,
          );
        }),
      ]);
    } finally {
      if (child.exitCode === null) await Promise.race([child.exited, Bun.sleep(2000)]);
      if (child.exitCode === null) child.kill();
      await child.exited;
    }
  } finally {
    host.stop(true);
    await dispose();
  }
}

async function runRune(binary: string, path: string, theme: Theme): Promise<RuneCapture> {
  const env = { ...process.env };
  delete env["LISCA_WORKSPACE"];
  const child = Bun.spawn(
    [
      binary,
      "--tree",
      path,
      "--size",
      `${viewport.width}x${viewport.height}`,
      "--scale",
      String(viewport.scale),
      "--theme",
      theme,
      "--at",
      String(runeLayoutTime),
    ],
    { env, stdout: "ignore", stderr: "pipe", signal: AbortSignal.timeout(timeoutMs) },
  );
  const [status, stderr] = await Promise.all([child.exited, new Response(child.stderr).text()]);
  if (status !== 0 || !(await Bun.file(path).exists())) {
    throw new Error(`Rune did not produce the Assay tree (${status}). ${stderr.trim()}`);
  }
  return (await Bun.file(path).json()) as RuneCapture;
}

function findRuneAccessibility(
  node: RuneAccessibility,
  key: string,
): RuneAccessibility | undefined {
  if (node.key === key) return node;
  for (const child of node.children ?? []) {
    const match = findRuneAccessibility(child, key);
    if (match !== undefined) return match;
  }
}

function cssRgb(hex: string): string {
  const rgb = [1, 3, 5].map((start) => Number.parseInt(hex.slice(start, start + 2), 16)).join(", ");
  // The client CSS build serializes the 10% structural border as decimal alpha.
  return hex.length === 9
    ? `rgba(${rgb}, ${Number((Number.parseInt(hex.slice(7, 9), 16) / 255).toFixed(2))})`
    : `rgb(${rgb})`;
}

function compare(rune: RuneCapture, web: WebCapture, theme: Theme): void {
  const errors: string[] = [];
  function equal(name: string, actual: unknown, expected: unknown) {
    if (actual !== expected) errors.push(`${name}: expected ${expected}, got ${actual}`);
  }
  equal("web viewport width", web.viewport[0], viewport.width);
  equal("web viewport height", web.viewport[1], viewport.height);
  equal("Rune viewport width", rune.viewport[0], viewport.width);
  equal("Rune viewport height", rune.viewport[1], viewport.height);
  equal("web scale", web.scale, viewport.scale);
  equal("Rune scale", rune.scale, viewport.scale);
  equal("web dark mode", web.dark, theme === "dark");
  equal("Rune dark mode", rune.dark_system, theme === "dark");

  for (const [index, control] of scene.entries()) {
    const native = rune.elements.filter((node) => node.key === control.rune);
    const browser = web.controls[index];
    if (native.length !== 1 || browser === undefined) {
      errors.push(
        `${control.name}: expected one control in each renderer, found ${native.length} in Rune and ${browser === undefined ? 0 : 1} on web`,
      );
      continue;
    }
    const desktop = native[0]!;
    for (const [axis, name] of ["x", "y", "width", "height"].entries()) {
      const a = desktop.rect[axis]!;
      const b = browser.rect[axis]!;
      if (!Number.isFinite(a) || !Number.isFinite(b) || Math.abs(a - b) > tolerance) {
        errors.push(
          `${control.name} ${name}: Rune ${a}px, web ${b}px (allowed difference ${tolerance}px)`,
        );
      }
    }
    if ("text" in control) {
      const desktopAccessibility = findRuneAccessibility(rune.accessibility, control.rune);
      equal(`${control.name} web role`, browser.accessibility?.role, "button");
      equal(`${control.name} Rune role`, desktopAccessibility?.role, "button");
      equal(
        `${control.name} web accessible name`,
        browser.accessibility?.name,
        control.accessibleName,
      );
      equal(
        `${control.name} Rune accessible name`,
        desktopAccessibility?.name,
        control.accessibleName,
      );
      equal(`${control.name} web text`, browser.text, control.text);
      equal(`${control.name} Rune text`, desktop.text, control.text);
      equal(`${control.name} web disabled`, browser.disabled, false);
      equal(
        `${control.name} Rune disabled`,
        desktopAccessibility?.states?.includes("disabled") ?? false,
        false,
      );
      equal(`${control.name} web corner radius`, browser.radius, 0);
      equal(`${control.name} Rune corner radius`, desktop.radius, 0);
    }
  }
  const palette = expectedPalette[theme];
  for (const [index, control] of paletteScene.entries()) {
    const browser = web.swatches[index];
    const desktop = rune.elements.find((node) => node.key === control.rune);
    const fill = palette[control.surface];
    equal(`${control.name} web fill`, browser?.fill, cssRgb(fill));
    equal(`${control.name} Rune fill`, desktop?.fill, `${fill}ff`);
    if (control.surface === "primary") {
      equal(`${control.name} web text color`, browser?.text, cssRgb("#ffffff"));
      equal(`${control.name} Rune text color`, desktop?.color, "#ffffffff");
    } else if ("restingBorder" in control) {
      equal(`${control.name} web resting border`, browser?.border, cssRgb(palette.border));
      equal(`${control.name} Rune resting border`, desktop?.borderColor, palette.border);
    }
  }
  const check = rune.elements.find((node) => node.key === "workspace-assay-transfection-indicator");
  equal("web selected check width", web.selectedCheck.width, 14);
  equal("web selected check height", web.selectedCheck.height, 14);
  equal("web selected check ink", web.selectedCheck.color, cssRgb(palette.text));
  equal("Rune selected check width", check?.rect[2], 14);
  equal("Rune selected check height", check?.rect[3], 14);
  equal("Rune selected check ink", check?.color, `${palette.text}ff`);
  equal("web selected card keyboard focus color", web.cardFocus?.color, cssRgb(palette.focus));
  equal("web selected card keyboard focus style", web.cardFocus?.style, "solid");
  equal("web selected card keyboard focus width", web.cardFocus?.width, "1px");
  equal("web workflow stage keyboard focus color", web.stageFocus?.color, cssRgb(palette.focus));
  equal("web workflow stage keyboard focus style", web.stageFocus?.style, "solid");
  equal("web workflow stage keyboard focus width", web.stageFocus?.width, "2px");
  if (errors.length > 0)
    throw new Error(`Assay UI parity failed in ${theme} mode:\n- ${errors.join("\n- ")}`);
  console.log(
    `Assay UI parity passed at ${viewport.width}×${viewport.height}, ${viewport.scale}×, ${theme} (${scene.length} boxes, ${paletteScene.length} color checks, ${tolerance}px tolerance).`,
  );
}

async function removeProfile(path: string): Promise<void> {
  // Chromium subprocesses can hold profile files on Windows during shutdown.
  for (const delay of [100, 250, 500, 1000, 1500]) {
    try {
      await rm(path, { recursive: true, force: true });
      return;
    } catch (cause) {
      const code = (cause as NodeJS.ErrnoException).code;
      if (code !== "EBUSY" && code !== "EPERM" && code !== "ENOTEMPTY") throw cause;
      await Bun.sleep(delay);
    }
  }
  await rm(path, { recursive: true, force: true });
}

const program = fileURLToPath(new URL("../../../target/release/lisca-rune", import.meta.url));
const runeExecutable =
  process.env["LISCA_UI_RUNE"] ?? (process.platform === "win32" ? `${program}.exe` : program);
const browserExecutable =
  process.env["LISCA_UI_BROWSER"] ?? Bun.which("chromium") ?? Bun.which("google-chrome");
if (browserExecutable === null || browserExecutable === undefined) {
  throw new Error("Set LISCA_UI_BROWSER to a Chromium, Chrome, or Edge executable.");
}
if (!(await Bun.file(runeExecutable).exists())) {
  throw new Error(
    "Set LISCA_UI_RUNE to a current LiSCA Rune executable or run cargo build --release -p lisca-rune.",
  );
}

const temp = await mkdtemp(join(tmpdir(), "lisca-ui-parity-"));
try {
  const web = await runWeb(browserExecutable, join(temp, "chromium"));
  for (const theme of themes) {
    const rune = await runRune(runeExecutable, join(temp, `rune-${theme}.json`), theme);
    compare(rune, web[theme], theme);
  }
} finally {
  await removeProfile(temp);
}
