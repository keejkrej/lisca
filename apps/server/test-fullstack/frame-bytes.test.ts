import { describe, expect, it } from "bun:test";
import { Effect } from "effect";

import { decodeFrameEffect, encodeFrame } from "../src/fullstack/workspace/frame-bytes";
import { FrameUnreadable } from "../src/fullstack/workspace/report";
import { sampleFrame } from "./support";

const sourcePath = "/data/source.nd2";

const encoded = encodeFrame(sampleFrame);

const malformed: ReadonlyArray<readonly [string, Uint8Array]> = [
  ["a short header", new Uint8Array([0x4c, 0x53, 0x46])],
  [
    "an unknown magic",
    (() => {
      const bytes = encoded.slice();
      bytes[0] = 0;
      return bytes;
    })(),
  ],
  ["an incorrect payload length", encoded.slice(0, encoded.byteLength - 2)],
  [
    "trailing bytes",
    (() => {
      const bytes = new Uint8Array(encoded.byteLength + 1);
      bytes.set(encoded);
      return bytes;
    })(),
  ],
];

describe("LSF1 frame decoding", () => {
  for (const [description, bytes] of malformed) {
    it(`turns ${description} into a declared FrameUnreadable`, async () => {
      const failure = await Effect.runPromise(
        decodeFrameEffect(sourcePath, bytes.buffer).pipe(Effect.flip),
      );
      expect(failure).toBeInstanceOf(FrameUnreadable);
      expect(failure._tag).toBe("FrameUnreadable");
      expect(failure.sourcePath).toBe(sourcePath);
    });
  }

  it("lets catchTags observe the same typed failure", async () => {
    const [description, bytes] = malformed[0]!;
    const handled = await Effect.runPromise(
      decodeFrameEffect(sourcePath, bytes.buffer).pipe(
        Effect.catchTags({
          FrameUnreadable: (error) => Effect.succeed(`caught:${error._tag}:${description}`),
        }),
      ),
    );
    expect(handled).toBe(`caught:FrameUnreadable:${description}`);
  });
});
