"use strict";

// CommonJS entry point. `require("@lisca/native")` loads the same artifact as
// `import "@lisca/native"`; both resolve through LISCA_NATIVE_LIBRARY or the
// locally built platform file.

const { loadNativeModule, resolveLibraryPath } = require("./resolve-library.cjs");

const native = loadNativeModule(resolveLibraryPath());

module.exports = native;
module.exports.default = native;
