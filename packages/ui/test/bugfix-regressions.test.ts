import { UiSchema } from "@effect/ui";
import { Html } from "@effect/ui/html";
import { Schema } from "effect";
import { afterEach, describe, expect, it } from "vite-plus/test";

import { Button } from "../src/components/ui/button";
import { Input } from "../src/components/ui/input";
import { Slider } from "../src/components/ui/slider";
import { ShellSettingsDialog } from "../src/shell/chrome/settings-dialog";
import { keyboardShortcutsSubscription } from "../src/shell/shortcuts/use-keyboard-shortcuts";
import {
  cleanupMounted,
  clickElement,
  flushMicrotasks,
  keyDownElement,
  mountTest,
} from "./render-helper";

afterEach(cleanupMounted);

describe("Effect UI bugfix regressions", () => {
  it("preserves fractional max on Slider instead of stretching to min + 1", async () => {
    const Host = Html.component({
      name: "FractionalSliderHost",
      model: Schema.Struct({}),
      message: Schema.Never,
    }).make({
      init: () => ({}),
      update: ($) => $.model,
      view: (h) =>
        Slider(h, { ariaLabel: "Opacity", min: 0.05, max: 0.95, step: 0.01, value: 0.5 }),
    });

    const view = await mountTest(Host, {});
    const input = view.container.querySelector<HTMLInputElement>('input[type="range"]')!;
    expect(input).not.toBeNull();
    expect(input.getAttribute("min")).toBe("0.05");
    expect(input.getAttribute("max")).toBe("0.95");
  });

  it("emits data-slot='button' on Button and keeps uncontrolled Input editable", async () => {
    const Msg = UiSchema.TaggedEnum({ Typed: { value: Schema.String } });
    const Host = Html.component({
      name: "ButtonInputHost",
      model: Schema.Struct({ last: Schema.String }),
      message: Msg,
    }).make({
      init: () => ({ last: "" }),
      update: { Typed: ($, { value }) => $.evolve({ last: value }) },
      view: (h, model) =>
        h.div.children(
          Button(h, { variant: "outline" }).children("Click"),
          Input(h, { ariaLabel: "Notes", onInput: (value) => Msg.Typed({ value }) }),
          h.output.children(model.last),
        ),
    });

    const view = await mountTest(Host, {});
    const button = view.container.querySelector("button")!;
    expect(button.dataset.slot).toBe("button");

    const input = view.container.querySelector<HTMLInputElement>('input[aria-label="Notes"]')!;
    input.value = "hello";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    await flushMicrotasks();
    expect(input.value).toBe("hello");
    expect(view.container.querySelector("output")?.textContent).toBe("hello");
  });

  it("honors allowInInput and ignores defaultPrevented or dialog-occluded shortcuts", async () => {
    const Msg = UiSchema.TaggedEnum({
      Saved: {},
      Stepped: {},
    });
    const Host = Html.component({
      name: "ShortcutHost",
      model: Schema.Struct({ saved: Schema.Number, stepped: Schema.Number }),
      message: Msg,
    }).make({
      init: () => ({ saved: 0, stepped: 0 }),
      update: {
        Saved: ($) => $.evolve({ saved: (n) => n + 1 }),
        Stepped: ($) => $.evolve({ stepped: (n) => n + 1 }),
      },
      subscriptions: () => [
        keyboardShortcutsSubscription<typeof Msg.Type>([
          {
            key: "s",
            modifiers: { ctrl: true },
            allowInInput: true,
            message: Msg.Saved(),
          },
          {
            key: "ArrowRight",
            message: Msg.Stepped(),
          },
        ]),
      ],
      view: (h, model) =>
        h.div.children(
          h.input.attr("aria-label", "Field"),
          h.output.attr("data-testid", "counts").children(`${model.saved}:${model.stepped}`),
        ),
    });

    const view = await mountTest(Host, {});
    const input = view.container.querySelector<HTMLInputElement>("input")!;
    const counts = () => view.container.querySelector('[data-testid="counts"]')?.textContent;

    keyDownElement(input, "s", { ctrlKey: true });
    await flushMicrotasks();
    expect(counts()).toBe("1:0");

    // Prevented keydown should not trigger global shortcuts.
    const prevented = new KeyboardEvent("keydown", {
      key: "ArrowRight",
      bubbles: true,
      cancelable: true,
    });
    prevented.preventDefault();
    document.dispatchEvent(prevented);
    await flushMicrotasks();
    expect(counts()).toBe("1:0");

    // Non-prevented keydown triggers normally when no dialog is open.
    keyDownElement(view.container, "ArrowRight");
    await flushMicrotasks();
    expect(counts()).toBe("1:1");
  });

  it("dismisses ShellSettingsDialog on Escape", async () => {
    const Host = Html.component({
      name: "SettingsEscapeHost",
      model: Schema.Struct({}),
      message: Schema.Never,
    }).make({
      init: () => ({}),
      update: ($) => $.model,
      view: (h) => ShellSettingsDialog(h, { productName: "Studio" }),
    });

    const view = await mountTest(Host, {});
    clickElement(view.container.querySelector('button[aria-label="Settings"]')!);
    await flushMicrotasks();

    const dialog = document.querySelector('[role="dialog"]')!;
    expect(dialog).not.toBeNull();

    keyDownElement(dialog, "Escape");
    await flushMicrotasks();
    expect(document.querySelector('[role="dialog"]')).toBeNull();
  });
});
