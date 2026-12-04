import { readdir, realpath, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { delimiter, isAbsolute, parse, resolve, sep } from "node:path";

/**
 * Filesystem containment policy for the Bun fullstack host.
 *
 * The host is a local product: it reads and writes caller-selected workspace
 * and source paths. The browser transport is not allowed to turn that into a
 * generic file server. Every path that reaches `node:fs`, Bun.file, or native
 * code through a request is resolved with `realpath` and checked against an
 * allowlist of roots:
 *
 * - `LISCA_FS_ROOTS` (path-delimiter separated, for example
 *   `/root/workspace:/root/source` in the container) is authoritative when set.
 *   The Docker image sets it to the two bind mounts.
 * - Without the variable, development falls back to the system temp directory
 *   and the current working directory. `/etc`, `/`, and $HOME are not included.
 * - Only a caller with control of the server environment can add roots. A
 *   request can never choose its own root via `workspace=`.
 *
 * The lexical `join`/`normalize` check that existed before this module was not a
 * sandbox: a symlink inside an allowed workspace could point anywhere.
 * `realpath` resolves symlinks, so the containment check below sees the object
 * the request would actually read.
 */
export const FS_ROOTS_ENV = "LISCA_FS_ROOTS";

export type FsRootMode = "configured" | "development";

export interface FsRootPolicy {
  readonly mode: FsRootMode;
  readonly roots: ReadonlyArray<string>;
}

export interface FsRootPolicyOptions {
  readonly env?: NodeJS.ProcessEnv | undefined;
  readonly roots?: ReadonlyArray<string> | undefined;
  readonly developmentRoots?: ReadonlyArray<string> | undefined;
}

export type FsPathResolution =
  | { readonly kind: "ok"; readonly canonicalPath: string }
  | { readonly kind: "denied" }
  | { readonly kind: "notFound" };

export class FsAccessError extends Error {
  readonly kind: "denied" | "notFound";

  constructor(kind: "denied" | "notFound") {
    super(
      kind === "notFound"
        ? "not_found: the requested path does not exist."
        : "access_denied: the requested path is outside the directories this host exposes.",
    );
    this.name = "FsAccessError";
    this.kind = kind;
  }
}

export const FS_ACCESS_DENIED_REASON =
  "access_denied: the requested path is outside the directories this host exposes.";
export const FS_PATH_NOT_FOUND_REASON = "not_found: the requested path does not exist.";

const parseRootList = (value: string): ReadonlyArray<string> =>
  value
    .split(delimiter)
    .map((entry) => entry.trim())
    .filter((entry) => entry !== "");

const isFilesystemRoot = (value: string): boolean => {
  const resolved = resolve(value);
  return parse(resolved).root === resolved;
};

/** Build the policy synchronously; roots are canonicalized when a path is checked. */
export const makeFsRootPolicy = (options: FsRootPolicyOptions = {}): FsRootPolicy => {
  const env = options.env ?? process.env;
  if (options.roots !== undefined) {
    return { mode: "configured", roots: options.roots.map((root) => resolve(root)) };
  }
  const configured = env[FS_ROOTS_ENV];
  if (configured !== undefined && configured.trim() !== "") {
    return { mode: "configured", roots: parseRootList(configured).map((root) => resolve(root)) };
  }
  // A process started from `/` (or a drive root) must not make the whole
  // filesystem a development root by accident. An operator can still ask for
  // that explicitly through LISCA_FS_ROOTS.
  const developmentRoots = (options.developmentRoots ?? [tmpdir(), process.cwd()]).filter(
    (root) => !isFilesystemRoot(root),
  );
  return { mode: "development", roots: developmentRoots.map((root) => resolve(root)) };
};

let defaultPolicy: FsRootPolicy | undefined;

/** The process policy. Tests inject their own policy instead of mutating this. */
export const defaultFsRootPolicy = (): FsRootPolicy => {
  defaultPolicy ??= makeFsRootPolicy();
  return defaultPolicy;
};

const foldCase = (value: string): string =>
  process.platform === "win32" ? value.toLowerCase() : value;

const isWithin = (root: string, target: string): boolean => {
  const rootValue = foldCase(root);
  const targetValue = foldCase(target);
  if (targetValue === rootValue) return true;
  const prefix = rootValue.endsWith(sep) ? rootValue : `${rootValue}${sep}`;
  return targetValue.startsWith(prefix);
};

const isMissing = (cause: unknown): boolean => {
  const code = (cause as NodeJS.ErrnoException | undefined)?.code;
  return code === "ENOENT" || code === "ENOTDIR";
};

const canonicalRoots = async (policy: FsRootPolicy): Promise<ReadonlyArray<string>> => {
  const roots: Array<string> = [];
  for (const root of policy.roots) {
    try {
      roots.push(await realpath(root));
    } catch {
      // A configured mount that is absent must not widen access. Skipping it
      // leaves the policy fail-closed for that root.
    }
  }
  return roots;
};

/** Resolve an existing absolute path and decide whether the policy exposes it. */
export const authorizeExistingPath = async (
  policy: FsRootPolicy,
  candidate: string,
): Promise<FsPathResolution> => {
  if (typeof candidate !== "string" || candidate.trim() === "" || !isAbsolute(candidate)) {
    return { kind: "denied" };
  }
  const lexical = resolve(candidate);
  const roots = await canonicalRoots(policy);
  let canonicalPath: string;
  try {
    canonicalPath = await realpath(lexical);
  } catch (cause) {
    if (!isMissing(cause)) return { kind: "denied" };
    // Do not turn a miss into an existence oracle outside the roots: only a
    // missing path that is lexically inside a root is reported as not found.
    const lexicalRoots = policy.roots.map((root) => resolve(root));
    const insideRoot = [...roots, ...lexicalRoots].some((root) => isWithin(root, lexical));
    return { kind: insideRoot ? "notFound" : "denied" };
  }
  return roots.some((root) => isWithin(root, canonicalPath))
    ? { kind: "ok", canonicalPath }
    : { kind: "denied" };
};

/** Throwing form for native/API code that must reject before doing any work. */
export const assertPathAuthorized = async (
  policy: FsRootPolicy,
  candidate: string,
): Promise<string> => {
  const resolution = await authorizeExistingPath(policy, candidate);
  if (resolution.kind !== "ok") throw new FsAccessError(resolution.kind);
  return candidate;
};

/**
 * Resolve a workspace download. Both the workspace directory and the final
 * target must stay inside the same policy root, and the target must be a
 * regular file. Symlinks are resolved before either containment check.
 *
 * The manifest the analysis page consumes publishes native absolute paths
 * (`/workspace/results/plot.png`), so an absolute request path is not a reason
 * to reject by itself. It is still only allowed when it resolves inside the
 * named workspace, which must itself be an authorized root. A relative path is
 * resolved against that workspace. Traversal (`..`) is normalized first and
 * then checked, so it cannot leave the workspace.
 */
export const resolveWorkspaceFile = async (
  policy: FsRootPolicy,
  workspacePath: string,
  requestedPath: string,
): Promise<FsPathResolution> => {
  const workspace = await authorizeExistingPath(policy, workspacePath);
  if (workspace.kind !== "ok") {
    return { kind: workspace.kind };
  }
  try {
    if (!(await stat(workspace.canonicalPath)).isDirectory()) {
      return { kind: "denied" };
    }
  } catch (cause) {
    return { kind: isMissing(cause) ? "notFound" : "denied" };
  }
  if (typeof requestedPath !== "string" || requestedPath.trim() === "") {
    return { kind: "denied" };
  }
  const lexicalTarget = resolve(workspace.canonicalPath, requestedPath);
  // The request may spell the workspace through a symlinked parent (macOS
  // `/var` versus `/private/var`), so an absolute target is also compared with
  // the caller's lexical workspace before deciding whether a miss is not found.
  const lexicalWorkspace = resolve(workspacePath);
  const lexicallyInside =
    isWithin(workspace.canonicalPath, lexicalTarget) || isWithin(lexicalWorkspace, lexicalTarget);
  if (lexicalTarget === workspace.canonicalPath || lexicalTarget === lexicalWorkspace) {
    return { kind: "denied" };
  }
  let canonicalTarget: string;
  try {
    canonicalTarget = await realpath(lexicalTarget);
  } catch (cause) {
    return { kind: isMissing(cause) && lexicallyInside ? "notFound" : "denied" };
  }
  // Realpath resolves `..` and symlinks, so the named workspace check is the
  // containment that matters for both absolute and relative request paths.
  if (
    canonicalTarget === workspace.canonicalPath ||
    !isWithin(workspace.canonicalPath, canonicalTarget)
  ) {
    return { kind: "denied" };
  }
  try {
    const entry = await stat(canonicalTarget);
    if (!entry.isFile()) return { kind: "notFound" };
  } catch (cause) {
    return { kind: isMissing(cause) ? "notFound" : "denied" };
  }
  return { kind: "ok", canonicalPath: canonicalTarget };
};

/**
 * A folder source is not one path: the native folder reader lists its entries
 * and later opens the files it matched. A symlink entry inside an authorized
 * source folder could therefore point outside the roots even though the folder
 * itself realpaths inside them. The same reader treats a symlinked directory as
 * a file, but a linked directory reached through an ordinary folder must still
 * be checked before it is traversed.
 *
 * Walk the tree without opening file bodies, realpath each entry, and require
 * every resolved entry to stay inside an authorized root. Legitimate symlinks
 * whose target stays inside the roots remain valid. Cycles are skipped by
 * canonical directory identity, symlink loops fail the realpath, and both the
 * entry count and depth are bounded so a hostile tree cannot hang the host.
 */
const SOURCE_TREE_MAX_ENTRIES = 100_000;
const SOURCE_TREE_MAX_DEPTH = 64;

export const authorizeSourcePath = async (
  policy: FsRootPolicy,
  candidate: string,
): Promise<FsPathResolution> => {
  const root = await authorizeExistingPath(policy, candidate);
  if (root.kind !== "ok") return root;
  let rootStat;
  try {
    rootStat = await stat(root.canonicalPath);
  } catch (cause) {
    return { kind: isMissing(cause) ? "notFound" : "denied" };
  }
  // ND2/CZI and single-frame sources are files. Their realpath already answered
  // containment; only a folder needs its descendants inspected.
  if (!rootStat.isDirectory()) return root;

  const roots = await canonicalRoots(policy);
  const visited = new Set<string>();
  const pending: Array<{ readonly path: string; readonly depth: number }> = [
    { path: root.canonicalPath, depth: 0 },
  ];
  let remaining = SOURCE_TREE_MAX_ENTRIES;

  while (pending.length > 0) {
    const current = pending.pop()!;
    if (current.depth > SOURCE_TREE_MAX_DEPTH) return { kind: "denied" };
    let canonicalDir: string;
    try {
      canonicalDir = await realpath(current.path);
    } catch (cause) {
      return { kind: isMissing(cause) ? "notFound" : "denied" };
    }
    if (!roots.some((authorized) => isWithin(authorized, canonicalDir))) {
      return { kind: "denied" };
    }
    // A legitimate directory symlink can point back at an ancestor. Visiting
    // each canonical directory once keeps that finite without rejecting it.
    if (visited.has(canonicalDir)) continue;
    visited.add(canonicalDir);

    let entries;
    try {
      entries = await readdir(canonicalDir, { withFileTypes: true });
    } catch (cause) {
      return { kind: isMissing(cause) ? "notFound" : "denied" };
    }
    for (const entry of entries) {
      if (remaining <= 0) return { kind: "denied" };
      remaining -= 1;
      let canonicalEntry: string;
      try {
        canonicalEntry = await realpath(resolve(canonicalDir, entry.name));
      } catch (cause) {
        return { kind: isMissing(cause) ? "notFound" : "denied" };
      }
      if (!roots.some((authorized) => isWithin(authorized, canonicalEntry))) {
        return { kind: "denied" };
      }
      let entryStat;
      try {
        entryStat = await stat(canonicalEntry);
      } catch (cause) {
        return { kind: isMissing(cause) ? "notFound" : "denied" };
      }
      if (entryStat.isDirectory()) {
        pending.push({ path: canonicalEntry, depth: current.depth + 1 });
      }
    }
  }
  return root;
};

/** Throwing source-tree form; the error never carries a path. */
export const assertSourcePathAuthorized = async (
  policy: FsRootPolicy,
  candidate: string,
): Promise<string> => {
  const resolution = await authorizeSourcePath(policy, candidate);
  if (resolution.kind !== "ok") throw new FsAccessError(resolution.kind);
  return candidate;
};
