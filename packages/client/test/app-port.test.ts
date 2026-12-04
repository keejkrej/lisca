import { describe, expect, it } from "vite-plus/test";

import { createAppPort } from "../src/ports/app";

describe("createAppPort", () => {
  it("exposes annotate label and annotation CRUD methods", () => {
    const port = createAppPort({});

    expect(typeof port.loadLabels).toBe("function");
    expect(typeof port.saveLabels).toBe("function");
    expect(typeof port.loadRoiFrameAnnotation).toBe("function");
    expect(typeof port.saveRoiFrameAnnotation).toBe("function");
    expect(typeof port.scanRoiWorkspace).toBe("function");
    expect(typeof port.loadRoiFrame).toBe("function");
    expect(typeof port.detectGrid).toBe("function");
  });
});
