import { readFileSync } from "node:fs";

// Minimal 64-bit little-endian Mach-O reader for the one field macOS 26/27 dyld
// validates before it will dlopen a dylib: the `LC_SYMTAB` string-pool offset.
//
// rustc's in-place release strip (`strip = "debuginfo"` / `"symbols"`) rewrites
// the image with LLVM's MachOLayoutBuilder, which did not pad the string pool to
// 8 bytes (llvm/llvm-project#203680, rust-lang/rust#157750). Apple's linker pads
// it, so an unstripped link is fine; the post-link rewrite is what corrupts it.
// dyld then reports `mis-aligned LINKEDIT string pool` and the addon never loads.

const MH_MAGIC_64 = 0xfeedfacf;
const LC_SYMTAB = 0x2;
const HEADER_SIZE = 32;

/**
 * Read the `LC_SYMTAB` load command from a 64-bit little-endian Mach-O buffer.
 *
 * Returns `{ symoff, nsyms, stroff, strsize }`. Throws when the buffer is not a
 * supported Mach-O or has no `LC_SYMTAB`, so a caller cannot mistake "could not
 * parse" for "aligned".
 */
export function readSymtab(buffer) {
  if (buffer.length < HEADER_SIZE) {
    throw new Error(`Mach-O image is too small (${buffer.length} bytes)`);
  }
  const magic = buffer.readUInt32LE(0);
  if (magic !== MH_MAGIC_64) {
    throw new Error(
      `not a 64-bit little-endian Mach-O (magic=0x${magic.toString(16)}); ` +
        "the string-pool alignment check only supports host dylibs",
    );
  }

  const ncmds = buffer.readUInt32LE(16);
  let offset = HEADER_SIZE;
  for (let index = 0; index < ncmds; index += 1) {
    if (offset + 8 > buffer.length) {
      throw new Error("truncated Mach-O load command table");
    }
    const cmd = buffer.readUInt32LE(offset);
    const cmdsize = buffer.readUInt32LE(offset + 4);
    if (cmd === LC_SYMTAB) {
      if (offset + 24 > buffer.length) {
        throw new Error("truncated LC_SYMTAB load command");
      }
      return {
        symoff: buffer.readUInt32LE(offset + 8),
        nsyms: buffer.readUInt32LE(offset + 12),
        stroff: buffer.readUInt32LE(offset + 16),
        strsize: buffer.readUInt32LE(offset + 20),
      };
    }
    if (cmdsize < 8) {
      throw new Error(`invalid Mach-O load command size ${cmdsize}`);
    }
    offset += cmdsize;
  }
  throw new Error("Mach-O image has no LC_SYMTAB");
}

/** True when `stroff` satisfies dyld's 8-byte string-pool requirement. */
export function isStringTableAligned(stroff) {
  return stroff % 8 === 0;
}

/**
 * Assert that the Mach-O at `path` has an 8-byte-aligned `LC_SYMTAB` string
 * pool. This is the exact condition dyld 26/27 enforces at dlopen time.
 */
export function assertStringTableAligned(path) {
  const symtab = readSymtab(readFileSync(path));
  if (!isStringTableAligned(symtab.stroff)) {
    const offset = `0x${symtab.stroff.toString(16).padStart(8, "0")}`;
    throw new Error(
      `${path}: LC_SYMTAB string pool is not 8-byte aligned ` +
        `(stroff=${offset}); macOS dyld will reject it with ` +
        '"mis-aligned LINKEDIT string pool". Do not let rustc strip the release ' +
        "dylib in place on macOS; build through the package script, which sets " +
        "CARGO_PROFILE_RELEASE_STRIP=none.",
    );
  }
  return symtab;
}
