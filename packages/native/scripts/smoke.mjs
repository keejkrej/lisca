import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { deflateSync } from "node:zlib";

import { detectGrid, inspectSource, interfaceVersion, loadFrame, openWorkspace } from "../index.js";

// A real integration check: generate a micropattern lattice PNG, load it back
// through the addon, detect its lattice, and walk a workspace through stages.
// Runs unchanged under Node and Bun.

const runtime = process.versions.bun ? `bun ${process.versions.bun}` : `node ${process.version}`;

// Some adapter validation errors are thrown while the native call is being
// prepared (before an AsyncTask promise exists), so accept either a sync throw
// or a rejection.
async function expectFailure(run, prefix, label) {
  try {
    await run();
  } catch (error) {
    assert.ok(error instanceof Error, `${label}: expected an Error`);
    assert.ok(error.message.startsWith(prefix), `${label}: ${error.message}`);
    return;
  }
  assert.fail(`${label}: expected a ${prefix} failure`);
}

function crc32(buffer) {
  let crc = 0xffffffff;
  for (const byte of buffer) {
    crc ^= byte;
    for (let bit = 0; bit < 8; bit += 1) {
      crc = (crc >>> 1) ^ (0xedb88320 & -(crc & 1));
    }
  }
  return (crc ^ 0xffffffff) >>> 0;
}

function pngChunk(type, data) {
  const typeBuffer = Buffer.from(type, "ascii");
  const length = Buffer.alloc(4);
  length.writeUInt32BE(data.length);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([typeBuffer, data])));
  return Buffer.concat([length, typeBuffer, data, crc]);
}

function grayPng(width, height, pixels) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 0; // grayscale
  const raw = Buffer.alloc((width + 1) * height);
  for (let y = 0; y < height; y += 1) {
    const offset = y * (width + 1) + 1;
    for (let x = 0; x < width; x += 1) {
      raw[offset + x] = pixels[y * width + x];
    }
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk("IHDR", ihdr),
    pngChunk("IDAT", deflateSync(raw)),
    pngChunk("IEND", Buffer.alloc(0)),
  ]);
}

function latticePixels() {
  const width = 512;
  const height = 512;
  const pitch = 64;
  const half = 25;
  const pixels = new Uint8Array(width * height).fill(200);
  for (let j = -6; j <= 6; j += 1) {
    for (let i = -6; i <= 6; i += 1) {
      const centerX = width / 2 + i * pitch;
      const centerY = height / 2 + j * pitch;
      // Keep clipped border islands out; they skew the detector's pitch.
      if (
        centerX - half < 0 ||
        centerY - half < 0 ||
        centerX + half >= width ||
        centerY + half >= height
      ) {
        continue;
      }
      for (let dy = -half; dy <= half; dy += 1) {
        for (let dx = -half; dx <= half; dx += 1) {
          pixels[(centerY + dy) * width + centerX + dx] = 40;
        }
      }
    }
  }
  return { width, height, pixels };
}

function writeFile(path, contents) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, contents);
}

const root = mkdtempSync(join(tmpdir(), "lisca-native-smoke-"));
try {
  const workspace = join(root, "workspace");
  const sourceDir = join(workspace, "source");
  mkdirSync(workspace, { recursive: true });

  const lattice = latticePixels();
  writeFile(
    join(sourceDir, "Pos0", "img_channel0_position0_time0_z0.png"),
    grayPng(lattice.width, lattice.height, lattice.pixels),
  );

  const source = {
    kind: "folder",
    path: sourceDir,
    subfolderTemplate: "Pos{p}",
    filenameTemplate: "img_channel{c}_position{p}_time{t}_z{z}.png",
  };

  writeFile(
    join(workspace, "assay.json"),
    JSON.stringify({
      type: "transfection",
      name: "Native smoke",
      data: {
        type: "folder",
        path: sourceDir,
        template: {
          subfolder: "Pos{p}",
          filename: "img_channel{c}_position{p}_time{t}_z{z}.png",
        },
      },
      workspace: { path: workspace },
      interval: { value: 2, unit: "minute" },
      samples: [{ name: "Sample A", positions: "0" }],
      analysis: { channels: { segmentation: 0, signal: [0] } },
    }),
  );

  assert.equal(interfaceVersion(), 1, "interface version");

  // Workspace opening does file I/O, so the addon must return a promise.
  const pendingWorkspace = openWorkspace(workspace);
  assert.equal(typeof pendingWorkspace.then, "function", "openWorkspace returns a promise");
  const assayStage = await pendingWorkspace;
  assert.equal(assayStage.stage, "assay");
  assert.equal(assayStage.assayError, undefined);
  assert.equal(assayStage.assay.assayType, "transfection");
  assert.equal(assayStage.assay.name, "Native smoke");
  assert.equal(assayStage.assay.intervalSeconds, 120);
  assert.equal(assayStage.assay.samples.length, 1);
  assert.equal(assayStage.assay.samples[0].name, "Sample A");
  assert.deepEqual(assayStage.assay.samples[0].signalChannels, [0]);
  assert.equal(assayStage.assay.source.kind, "folder");

  const scan = await inspectSource(source);
  assert.deepEqual(scan.positions, [0]);
  assert.deepEqual(scan.channels, [0]);
  assert.deepEqual(scan.times, [0]);
  assert.deepEqual(scan.zSlices, [0]);

  const frame = await loadFrame(source, { pos: 0, channel: 0, time: 0, z: 0 });
  assert.equal(frame.width, 512);
  assert.equal(frame.height, 512);
  assert.equal(frame.pixels.length, 512 * 512);
  assert.equal(frame.pixels[0], 200, "background pixel");
  assert.equal(frame.pixels[256 * 512 + 256], 40, "island pixel");
  assert.ok(frame.contrast.max > frame.contrast.min);

  const preview = await detectGrid({
    source,
    frame: { pos: 0, channel: 0, time: 0, z: 0 },
  });
  assert.equal(preview.enabled, true);
  assert.ok(preview.count > 40, `pattern count ${preview.count}`);
  assert.ok(Math.abs(preview.spacingA - 64) < 2, `spacingA ${preview.spacingA}`);
  assert.ok(preview.confidence > 0.8, `confidence ${preview.confidence}`);

  // Walk the workspace through its stages and confirm the summary tracks it.
  writeFile(join(workspace, "bbox", "Pos0.csv"), "roi,x,y,w,h\n0,1,2,3,4\n1,5,6,7,8\n");
  const aligned = await openWorkspace(workspace);
  assert.equal(aligned.stage, "aligned");
  assert.deepEqual(aligned.bboxPositions, [0]);
  assert.equal(aligned.roiCount, 2);

  mkdirSync(join(workspace, "roi", "Pos0"), { recursive: true });
  assert.equal((await openWorkspace(workspace)).stage, "cropped");

  writeFile(join(workspace, "annotations", "labels.json"), "{}");
  assert.equal((await openWorkspace(workspace)).stage, "annotated");

  writeFile(join(workspace, "analysis", "run.json"), "{}");
  const analyzed = await openWorkspace(workspace);
  assert.equal(analyzed.stage, "analyzed");
  assert.equal(analyzed.hasAnalysis, true);

  await expectFailure(
    () => openWorkspace(join(workspace, "missing")),
    "not_found:",
    "missing workspace keeps its not_found code",
  );

  assert.throws(
    () => inspectSource({ kind: "tiff", path: sourceDir }),
    (error) => error instanceof Error && error.message.startsWith("invalid_input:"),
  );

  // Frame indices arrive as JS numbers. NaN, infinities, fractions, and values
  // outside the u32 range must fail as invalid_input on every axis instead of
  // being coerced into a plausible frame.
  const invalidIndices = [
    Number.NaN,
    Number.POSITIVE_INFINITY,
    Number.NEGATIVE_INFINITY,
    1.5,
    -1,
    2 ** 32,
  ];
  for (const field of ["pos", "channel", "time", "z"]) {
    for (const value of invalidIndices) {
      const frame = { pos: 0, channel: 0, time: 0, z: 0, [field]: value };
      await expectFailure(
        () => loadFrame(source, frame),
        "invalid_input:",
        `loadFrame ${field}=${value}`,
      );
    }
    await expectFailure(
      () => detectGrid({ source, frame: { pos: 0, channel: 0, time: 0, z: 0, [field]: 2 ** 32 } }),
      "invalid_input:",
      `detectGrid ${field}=2^32`,
    );
  }

  // The largest u32 is a valid integer; it must pass validation and fail only
  // because this source has no such frame, proving it was not wrapped to 0.
  await expectFailure(
    () => loadFrame(source, { pos: 0, channel: 0, time: 0xffff_ffff, z: 0 }),
    "source:",
    "u32::MAX time passes validation",
  );

  console.log(
    `@lisca/native smoke ok (${runtime}): stages assay→analyzed, ` +
      `frame ${frame.width}x${frame.height}, ${preview.count} patterns at ${preview.spacingA.toFixed(1)} px`,
  );
} finally {
  rmSync(root, { recursive: true, force: true });
}
