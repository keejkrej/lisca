import { Effect } from "effect";

import { FrameUnreadable, type LoadedFrame } from "./report";

/**
 * The slice's own binary frame container: the native `Uint16Array` samples
 * cross the browser transport as bytes, not as JSON numbers.
 *
 * Layout: ASCII `"LSF1"`, width `u32`, height `u32`, contrast min `u32`,
 * contrast max `u32`, then row-major `u16` samples. The `u32` fields and the
 * samples are little-endian.
 */
const MAGIC = [0x4c, 0x53, 0x46, 0x31];
const HEADER_BYTES = 20;

export const encodeFrame = (frame: LoadedFrame): Uint8Array => {
  const bytes = new Uint8Array(HEADER_BYTES + frame.pixels.byteLength);
  const view = new DataView(bytes.buffer);
  bytes.set(MAGIC, 0);
  view.setUint32(4, frame.width, true);
  view.setUint32(8, frame.height, true);
  view.setUint32(12, frame.contrastMin, true);
  view.setUint32(16, frame.contrastMax, true);
  bytes.set(
    new Uint8Array(frame.pixels.buffer, frame.pixels.byteOffset, frame.pixels.byteLength),
    HEADER_BYTES,
  );
  return bytes;
};

export const decodeFrame = (sourcePath: string, body: ArrayBufferLike): LoadedFrame => {
  const bytes = new Uint8Array(body);
  if (bytes.byteLength < HEADER_BYTES) {
    throw new FrameUnreadable({
      sourcePath,
      reason: "The frame transport returned too few bytes.",
    });
  }
  if (
    bytes[0] !== MAGIC[0] ||
    bytes[1] !== MAGIC[1] ||
    bytes[2] !== MAGIC[2] ||
    bytes[3] !== MAGIC[3]
  ) {
    throw new FrameUnreadable({
      sourcePath,
      reason: "The frame transport returned an unknown frame.",
    });
  }
  const view = new DataView(body);
  const width = view.getUint32(4, true);
  const height = view.getUint32(8, true);
  const contrastMin = view.getUint32(12, true);
  const contrastMax = view.getUint32(16, true);
  const samples = width * height;
  if (bytes.byteLength !== HEADER_BYTES + samples * 2) {
    throw new FrameUnreadable({
      sourcePath,
      reason: "The frame transport returned a truncated frame.",
    });
  }
  const pixels = new Uint16Array(samples);
  for (let index = 0; index < samples; index += 1) {
    pixels[index] = view.getUint16(HEADER_BYTES + index * 2, true);
  }
  return { width, height, contrastMin, contrastMax, pixels };
};

/**
 * The transport-safe decoder: every malformed container (bad magic, short
 * header, wrong payload length, or extra trailing bytes) is a declared
 * `FrameUnreadable`, never a defect thrown from inside an `Effect.map`.
 */
export const decodeFrameEffect = (
  sourcePath: string,
  body: ArrayBufferLike,
): Effect.Effect<LoadedFrame, FrameUnreadable> =>
  Effect.try({
    try: () => decodeFrame(sourcePath, body),
    catch: (cause) =>
      cause instanceof FrameUnreadable
        ? cause
        : new FrameUnreadable({
            sourcePath,
            reason: "The frame transport returned an unexpected frame.",
          }),
  });
