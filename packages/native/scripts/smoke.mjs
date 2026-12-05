import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { deflateSync } from "node:zlib";

import {
  analysisManifest,
  analysisProgress,
  cancelAnalysis,
  cancelTask,
  classify,
  configureInference,
  cropProgress,
  detectGrid,
  inferenceHealth,
  inspectCropPosition,
  inspectSource,
  interfaceVersion,
  listAnnotationLabels,
  listSavedBboxPositions,
  listTasks,
  loadAlignState,
  loadFrame,
  loadRoiAnnotation,
  loadRoiFrame,
  openWorkspace,
  outputPaths,
  readAssay,
  retryCropPosition,
  roiPosExists,
  saveAnnotationLabels,
  saveAssay,
  saveBbox,
  saveRoiAnnotation,
  scanRoiWorkspace,
  smartSegment,
  startAnalysis,
  startCrop,
  task as getTask,
  webMcpToolDescriptors,
  workspaceAnalysisManifest,
} from "../index.js";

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

  assert.equal(interfaceVersion(), 2, "interface version");
  const toolDescriptors = JSON.parse(webMcpToolDescriptors());
  const workspaceStatusTool = toolDescriptors.find((tool) => tool.name === "workspace_status");
  assert.ok(workspaceStatusTool, "workspace_status descriptor");
  assert.equal(workspaceStatusTool.title, "Workspace status");
  assert.equal(workspaceStatusTool.inputSchema.properties.workspace.type, "string");
  assert.deepEqual(workspaceStatusTool.inputSchema.required, ["workspace"]);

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
  assert.deepEqual(scan.positionLabels, ["0"]);
  assert.deepEqual(scan.channelLabels, ["0"]);

  // Axis labels come from the reader, not from the numeric request indices.
  const labelSourceDir = join(root, "label-source");
  writeFile(join(labelSourceDir, "PosA", "img_GFP.png"), "");
  writeFile(join(labelSourceDir, "Pos007", "img_000.png"), "");
  const labelScan = await inspectSource({
    kind: "folder",
    path: labelSourceDir,
    subfolderTemplate: "Pos{p}",
    filenameTemplate: "img_{c}.png",
  });
  assert.deepEqual(labelScan.positions, [0, 1], "labels keep the request indices");
  assert.deepEqual(labelScan.positionLabels, ["007", "A"], "actual position labels");
  assert.deepEqual(labelScan.channels, [0, 1]);
  assert.deepEqual(labelScan.channelLabels, ["000", "GFP"], "zero padding and names preserved");
  assert.deepEqual(labelScan.timeLabels, ["0"]);
  assert.deepEqual(labelScan.zSliceLabels, ["0"]);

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
  await expectFailure(
    () =>
      detectGrid({
        source,
        frame: { pos: 0, channel: 0, time: 0, z: 0 },
        patternWidth: Number.NaN,
      }),
    "invalid_input:",
    "detectGrid non-finite override",
  );

  // The largest u32 is a valid integer; it must pass validation and fail only
  // because this source has no such frame, proving it was not wrapped to 0.
  await expectFailure(
    () => loadFrame(source, { pos: 0, channel: 0, time: 0xffff_ffff, z: 0 }),
    "source:",
    "u32::MAX time passes validation",
  );

  // Product writes: assay, alignment, annotation, and analysis manifest.
  assert.ok(preview.csv.startsWith("roi,x,y,w,h"), "detectGrid returns the save CSV");
  assert.equal(preview.patterns.length, preview.count);

  const product = join(root, "product");
  mkdirSync(product, { recursive: true });
  const invalidProduct = join(root, "invalid-product");
  mkdirSync(invalidProduct, { recursive: true });
  const assayDocument = JSON.stringify({
    type: "transfection",
    name: "Native product",
    positionIndexVersion: 1,
    data: {
      type: "folder",
      path: sourceDir,
      template: {
        subfolder: "Pos{p}",
        filename: "img_channel{c}_position{p}_time{t}_z{z}.png",
      },
    },
    workspace: { path: product },
    interval: { value: 2, unit: "minute" },
    samples: [{ name: "Sample A", positions: "0" }],
    analysis: { channels: { segmentation: 0, signal: [0] }, skipSegment: true },
  });
  const savedAssay = await saveAssay({ workspacePath: product, json: assayDocument });
  assert.equal(savedAssay.summary.name, "Native product");
  const readBack = await readAssay(product);
  assert.equal(readBack.valid, true);
  assert.equal(readBack.json, assayDocument);
  await expectFailure(
    () =>
      saveAssay({
        workspacePath: product,
        json: JSON.stringify({
          ...JSON.parse(assayDocument),
          name: "  ",
          samples: [{ name: "Sample A", positions: "3-9" }],
        }),
      }),
    "invalid_input:",
    "saveAssay rejects empty names and non-stored positions",
  );

  const gridState = {
    enabled: preview.enabled,
    shape: preview.shape,
    tx: preview.tx,
    ty: preview.ty,
    rotation: preview.rotation,
    spacingA: preview.spacingA,
    spacingB: preview.spacingB,
    patternWidth: preview.patternWidth,
    patternHeight: preview.patternHeight,
    opacity: preview.opacity,
  };

  // Every exported operation must reject a fractional/invalid integral field
  // before it touches disk. A truncated `pos` must never become Pos0.
  const invalidIntegers = [Number.NaN, Number.POSITIVE_INFINITY, 1.5, -1, 2 ** 32];
  for (const value of [0.75, ...invalidIntegers]) {
    await expectFailure(
      () =>
        saveBbox({
          workspacePath: invalidProduct,
          pos: value,
          csv: preview.csv,
          alignState: { grid: gridState, excludedPatterns: [] },
          overwrite: true,
        }),
      "invalid_input:",
      `saveBbox pos=${value}`,
    );
    await expectFailure(
      () =>
        saveBbox({
          workspacePath: invalidProduct,
          pos: 0,
          csv: preview.csv,
          alignState: { grid: gridState, excludedPatterns: [], pos: value },
          overwrite: true,
        }),
      "invalid_input:",
      `saveBbox alignState.pos=${value}`,
    );
    await expectFailure(
      () =>
        saveBbox({
          workspacePath: invalidProduct,
          pos: 0,
          csv: preview.csv,
          alignState: {
            grid: gridState,
            excludedPatterns: [],
            drift: {
              referenceTime: value,
              interpolation: "linear",
              keyframes: [{ time: 0, dx: 0, dy: 0 }],
            },
          },
          overwrite: true,
        }),
      "invalid_input:",
      `saveBbox drift.referenceTime=${value}`,
    );
  }
  await expectFailure(
    () =>
      saveBbox({
        workspacePath: invalidProduct,
        pos: 0,
        csv: preview.csv,
        alignState: { grid: gridState, excludedPatterns: [{ i: 0.5, j: 0 }] },
        overwrite: true,
      }),
    "invalid_input:",
    "saveBbox fractional excluded pattern",
  );
  await expectFailure(
    () =>
      saveBbox({
        workspacePath: invalidProduct,
        pos: 0,
        csv: preview.csv,
        alignState: { grid: { ...gridState, tx: Number.NaN }, excludedPatterns: [] },
        overwrite: true,
      }),
    "invalid_input:",
    "saveBbox non-finite grid geometry",
  );
  await expectFailure(
    () =>
      saveBbox({
        workspacePath: invalidProduct,
        pos: 0,
        csv: preview.csv,
        alignState: { grid: gridState, excludedPatterns: [], pos: 1 },
        overwrite: true,
      }),
    "conflict:",
    "saveBbox nested Position identity must match",
  );
  assert.deepEqual(
    await listSavedBboxPositions(invalidProduct),
    [],
    "rejected saveBbox wrote no bbox",
  );
  assert.equal(
    await loadAlignState(invalidProduct, 0),
    null,
    "rejected saveBbox wrote no align state",
  );
  await expectFailure(
    () => loadAlignState(product, 0.5),
    "invalid_input:",
    "loadAlignState fractional pos",
  );
  await expectFailure(
    () => roiPosExists(product, 0.5),
    "invalid_input:",
    "roiPosExists fractional pos",
  );
  await expectFailure(
    () => inspectCropPosition({ workspacePath: product, source, pos: 0.5 }),
    "invalid_input:",
    "inspectCropPosition fractional pos",
  );
  await expectFailure(() => outputPaths(0.5), "invalid_input:", "outputPaths fractional pos");
  await expectFailure(
    () =>
      startCrop({
        workspacePath: product,
        requestId: "fractional-crop",
        source,
        positions: [0.5],
        overwrite: false,
      }),
    "invalid_input:",
    "startCrop fractional position",
  );
  await expectFailure(
    () => retryCropPosition({ requestId: "missing", position: 0.5 }),
    "invalid_input:",
    "retryCropPosition fractional position",
  );
  await expectFailure(
    () =>
      classify({
        workspacePath: product,
        name: "reference",
        limit: 0.5,
        positions: [],
      }),
    "invalid_input:",
    "classify fractional limit",
  );
  await expectFailure(
    () =>
      classify({
        workspacePath: product,
        name: "reference",
        limit: 1,
        positions: [0.5],
      }),
    "invalid_input:",
    "classify fractional position",
  );

  const savedBbox = await saveBbox({
    workspacePath: product,
    pos: 0,
    csv: preview.csv,
    alignState: {
      grid: gridState,
      excludedPatterns: [{ i: 0, j: 0 }],
    },
    overwrite: true,
  });
  assert.equal(savedBbox.replacedExisting, false);
  const loadedAlign = await loadAlignState(product, 0);
  assert.equal(loadedAlign.pos, 0);
  assert.equal(loadedAlign.workspacePath, product);
  assert.deepEqual(loadedAlign.excludedPatterns, [{ i: 0, j: 0 }]);
  assert.deepEqual(await listSavedBboxPositions(product), [0]);
  assert.deepEqual(outputPaths(3), {
    bbox: "bbox/Pos3.csv",
    align: "align/Pos3.json",
    roi: "roi/Pos3.tif",
  });
  assert.equal(await roiPosExists(product, 0), false);
  const crop = await inspectCropPosition({ workspacePath: product, source, pos: 0 });
  assert.equal(crop.skipped, false);
  assert.equal(crop.roiExists, false);
  assert.ok(crop.roiPages > 0, `crop pages ${crop.roiPages}`);

  // Shared runtime: start returns a promise immediately; a real crop runs on
  // the host's one executor, and progress/task reads are non-blocking typed
  // reads with stable native error codes.
  const startedCropPromise = startCrop({
    workspacePath: product,
    requestId: "smoke-crop-1",
    source,
    positions: [0],
    overwrite: true,
  });
  assert.equal(typeof startedCropPromise.then, "function", "startCrop returns a promise");
  const startedCrop = await startedCropPromise;
  assert.equal(startedCrop.requestId, "smoke-crop-1");
  assert.equal(startedCrop.disposition, "started");
  assert.equal(typeof listTasks().then, "function", "listTasks returns a promise");

  let cropOutcome;
  const cropDeadline = Date.now() + 15_000;
  for (;;) {
    cropOutcome = await cropProgress("smoke-crop-1");
    if (["completed", "error", "cancelled"].includes(cropOutcome?.status)) break;
    if (Date.now() > cropDeadline) throw new Error(`crop did not finish: ${cropOutcome?.status}`);
    await new Promise((resolve) => setTimeout(resolve, 25));
  }
  assert.equal(cropOutcome.status, "completed", JSON.stringify(cropOutcome));
  assert.equal(cropOutcome.completedPositions, 1);
  assert.ok((await roiPosExists(product, 0)) === true, "startCrop published roi/Pos0");

  const tasksAfterCrop = await listTasks();
  const cropTask = tasksAfterCrop.find((entry) => entry.kind === "crop-roi");
  assert.ok(cropTask, "task center lists the crop task");
  const cropDetail = await getTask(cropTask.taskId);
  assert.ok(
    cropDetail.steps.some((entry) => entry.stepKind === "crop-roi/Pos0"),
    "task detail lists the position step",
  );
  await expectFailure(
    () => cancelTask(cropTask.taskId),
    "conflict:",
    "cancelling a completed task is a typed conflict",
  );
  await expectFailure(
    () => getTask("missing-task"),
    "not_found:",
    "unknown tasks are typed not_found",
  );
  await expectFailure(
    () =>
      startCrop({
        workspacePath: product,
        requestId: "",
        source,
        positions: [0],
        overwrite: false,
      }),
    "invalid_input:",
    "startCrop rejects an empty request id",
  );

  // A real analysis start returns after planning, then progress reads are cheap.
  const startedAnalysis = await startAnalysis({
    requestId: "smoke-analysis-1",
    workspacePath: product,
  });
  assert.equal(startedAnalysis.requestId, "smoke-analysis-1");
  assert.ok(["queued", "running", "completed", "error"].includes(startedAnalysis.status));
  const analysisOutcome = await analysisProgress("smoke-analysis-1");
  assert.ok(analysisOutcome, "analysis progress is readable");
  try {
    await cancelAnalysis("smoke-analysis-1");
  } catch (error) {
    // A run that finished before the cancel is a typed conflict, not a panic.
    assert.ok(
      error instanceof Error && error.message.startsWith("conflict:"),
      `unexpected cancel error: ${error}`,
    );
  }

  const health = await inferenceHealth();
  assert.equal(typeof health.configured, "boolean");
  assert.equal(health.provider, "openrouter");
  const configured = await configureInference({ provider: "ollama" });
  assert.equal(configured.provider, "ollama");
  assert.equal(configured.apiKey, undefined, "health never returns an API key");
  const restored = await configureInference({ provider: "openrouter" });
  assert.equal(restored.provider, "openrouter");

  const runtimeManifest = await analysisManifest(product);
  assert.ok(Array.isArray(runtimeManifest));
  const productManifest = await workspaceAnalysisManifest(product);
  assert.ok(Array.isArray(productManifest.files));

  // Annotate: ROI scan, labels, and a mask passed as bytes.
  const roiWorkspace = join(root, "roi-workspace");
  mkdirSync(join(roiWorkspace, "roi", "Pos0"), { recursive: true });
  writeFile(
    join(roiWorkspace, "roi", "Pos0", "index.json"),
    JSON.stringify({
      position: 0,
      axisOrder: "TCZYX",
      channelCount: 1,
      timeCount: 1,
      zCount: 1,
      rois: [
        {
          roi: 0,
          fileName: "Roi0.tif",
          bbox: { roi: 0, x: 0, y: 0, w: 4, h: 3 },
        },
      ],
    }),
  );
  const roiScan = await scanRoiWorkspace(roiWorkspace);
  assert.equal(roiScan.positions[0].rois[0].w, 4);
  assert.equal(await roiPosExists(roiWorkspace, 0), true);
  assert.deepEqual(await listAnnotationLabels(roiWorkspace), []);
  const savedLabels = await saveAnnotationLabels({
    workspacePath: roiWorkspace,
    labels: [{ id: "cell", name: "Cell", color: "#22c55e" }],
  });
  assert.equal(savedLabels.length, 1);
  assert.equal((await listAnnotationLabels(roiWorkspace))[0].id, "cell");

  const roiFrame = { pos: 0, roi: 0, channel: 0, time: 0, z: 0 };
  const maskPixels = new Uint8Array(4 * 3);
  maskPixels[1 * 4 + 1] = 1;
  const maskBytes = grayPng(4, 3, maskPixels);

  // ROI frames, labels, mask dimensions, and Smart prompt labels are all
  // integral fields. None may be truncated into a plausible frame.
  for (const field of ["pos", "roi", "channel", "time", "z"]) {
    for (const value of [Number.NaN, 1.5, -1, 2 ** 32]) {
      const badFrame = { ...roiFrame, [field]: value };
      await expectFailure(
        () => loadRoiFrame(roiWorkspace, badFrame),
        "invalid_input:",
        `loadRoiFrame ${field}=${value}`,
      );
      await expectFailure(
        () => loadRoiAnnotation(roiWorkspace, badFrame),
        "invalid_input:",
        `loadRoiAnnotation ${field}=${value}`,
      );
      await expectFailure(
        () => saveRoiAnnotation({ workspacePath: roiWorkspace, frame: badFrame }),
        "invalid_input:",
        `saveRoiAnnotation frame.${field}=${value}`,
      );
      await expectFailure(
        () => smartSegment({ workspacePath: roiWorkspace, frame: badFrame, points: [] }),
        "invalid_input:",
        `smartSegment frame.${field}=${value}`,
      );
    }
  }
  for (const field of ["width", "height"]) {
    for (const value of [Number.NaN, 4.5, -1, 2 ** 32]) {
      await expectFailure(
        () =>
          saveRoiAnnotation({
            workspacePath: roiWorkspace,
            frame: roiFrame,
            mask: { width: 4, height: 3, format: "png", bytes: maskBytes, [field]: value },
          }),
        "invalid_input:",
        `saveRoiAnnotation mask.${field}=${value}`,
      );
    }
  }
  for (const label of [Number.NaN, 0.5, -1, 2 ** 32]) {
    await expectFailure(
      () =>
        smartSegment({
          workspacePath: roiWorkspace,
          frame: roiFrame,
          points: [{ x: 1, y: 1, label }],
        }),
      "invalid_input:",
      `smartSegment label=${label}`,
    );
  }
  await expectFailure(
    () =>
      smartSegment({
        workspacePath: roiWorkspace,
        frame: roiFrame,
        points: [{ x: Number.NaN, y: 1, label: 1 }],
      }),
    "invalid_input:",
    "smartSegment non-finite point",
  );
  await expectFailure(
    () =>
      smartSegment({
        workspacePath: roiWorkspace,
        frame: roiFrame,
        points: [{ x: 1, y: 1, label: 1 }],
        contrast: { min: 0.5, max: 10 },
      }),
    "invalid_input:",
    "smartSegment fractional contrast",
  );

  const savedAnnotation = await saveRoiAnnotation({
    workspacePath: roiWorkspace,
    frame: roiFrame,
    classificationLabelId: "cell",
    mask: { width: 4, height: 3, format: "png", bytes: maskBytes },
  });
  assert.equal(savedAnnotation.classificationLabelId, "cell");
  const loadedAnnotation = await loadRoiAnnotation(roiWorkspace, roiFrame);
  assert.equal(loadedAnnotation.annotation.classificationLabelId, "cell");
  assert.equal(loadedAnnotation.mask.width, 4);
  assert.equal(loadedAnnotation.mask.height, 3);
  assert.ok(loadedAnnotation.mask.bytes.length > 0);
  await expectFailure(
    () =>
      saveRoiAnnotation({
        workspacePath: roiWorkspace,
        frame: roiFrame,
        classificationLabelId: "cell",
        mask: { width: 99, height: 99, format: "png", bytes: maskBytes },
      }),
    "invalid_input:",
    "annotation mask dimensions must match the ROI",
  );
  await saveRoiAnnotation({
    workspacePath: roiWorkspace,
    frame: roiFrame,
  });
  assert.equal(
    (await loadRoiAnnotation(roiWorkspace, roiFrame)).annotation.classificationLabelId,
    undefined,
  );

  writeFile(join(roiWorkspace, "results", "auc.png"), "png");
  const manifest = await workspaceAnalysisManifest(roiWorkspace);
  assert.ok(manifest.files.some((file) => file.fileName === "auc.png"));

  // Smart segment is wired to the real kernel; a missing ROI TIFF is an io
  // failure, never a panic or a silent feature removal.
  await expectFailure(
    () =>
      smartSegment({
        workspacePath: roiWorkspace,
        frame: roiFrame,
        points: [{ x: 1, y: 1, label: 1 }],
      }),
    "io:",
    "smart segment reports a missing ROI frame without panicking",
  );

  console.log(
    `@lisca/native smoke ok (${runtime}): stages assay→analyzed, ` +
      `frame ${frame.width}x${frame.height}, ${preview.count} patterns at ${preview.spacingA.toFixed(1)} px, ` +
      `assay/align/annotation writes verified`,
  );
} finally {
  rmSync(root, { recursive: true, force: true });
}
