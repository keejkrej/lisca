import { resolveLibraryPath } from "../resolve-library.cjs";
import { verifyArtifact } from "./artifact.mjs";

// Load the built addon the same way consumers do. Runs unchanged under Node and
// Bun: `node ./scripts/verify-artifact.mjs` / `bun ./scripts/verify-artifact.mjs`.
// On macOS it first rejects a misaligned Mach-O string pool, which dyld reports
// as `mis-aligned LINKEDIT string pool`, then dlopens the image.

const path = process.argv[2] ?? resolveLibraryPath();
const version = verifyArtifact(path);
console.log(`verified ${path} (interfaceVersion ${version})`);
