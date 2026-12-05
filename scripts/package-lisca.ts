#!/usr/bin/env node
/**
 * Build and package the LiSCA Rune desktop app.
 *
 * Usage:
 *   pnpm dist                         # host OS, debug/artifact build
 *   pnpm dist -- --target linux       # only valid on that OS
 *   pnpm dist -- --dry-run            # print paths without building
 *   LISCA_UPDATER_ARTIFACTS=1 pnpm dist   # release: sign the updater payloads
 *
 * Outputs stay under `apps/desktop/release/` with the same layout and asset
 * names the existing `scripts/updater-manifest.ts` publishes:
 *   macOS   dmg/LiSCA_<version>_<arch>.dmg, macos/LiSCA_<arch>.app.tar.gz
 *   Windows nsis/LiSCA_<version>_x64-setup.exe
 *   Linux   appimage/LiSCA_<version>_amd64.AppImage
 *
 * macOS artifacts are ad-hoc signed for local/manual builds and signed with
 * `APPLE_SIGNING_IDENTITY` when it is present. Notarization stays in the
 * workflow. Release updater artifacts require the existing
 * `TAURI_SIGNING_PRIVATE_KEY` secret and are never written without it. Signing
 * is done by the native `lisca-sign` binary in `crates/lisca-updater`; the
 * removed Tauri CLI is not part of packaging.
 */
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  chmodSync,
  copyFileSync,
  cpSync,
  existsSync,
  mkdirSync,
  readFileSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import rcedit from "rcedit";

import {
  artifactNames,
  hostPackageOs,
  linuxDesktopEntry,
  macInfoPlist,
  PRODUCT_CONFIG_PATH,
  readProduct,
  releaseLayout,
  type PackageOs,
  type ProductConfig,
} from "./lisca-product.ts";
import { runSync } from "./node-run.ts";

const root = resolve(import.meta.dirname, "..");
const runeAssets = join(root, "apps", "desktop", "rune", "assets");
const desktopLicenses = ["Outfit-OFL.txt", "Phosphor-LICENSE.txt"];

async function main(): Promise<void> {
  const product = readProduct(root);
  const options = parseArgs(process.argv.slice(2), hostPackageOs());
  const releaseArtifacts = process.env.LISCA_UPDATER_ARTIFACTS === "1";
  // Dry runs from another host describe the real release runner: Apple
  // silicon, Windows x64, and Linux x64.
  const arch =
    options.target === hostPackageOs()
      ? process.arch
      : options.target === "macos"
        ? "arm64"
        : "x64";
  const layout = releaseLayout(product, options.target, arch);
  const names = artifactNames(product, options.target, arch);

  if (options.dryRun) {
    console.log(
      JSON.stringify(
        {
          product: product.productName,
          version: product.version,
          target: options.target,
          releaseArtifacts,
          updateEndpoint: product.updater.endpoint,
          artifacts: {
            installer: layout.installer,
            updater: releaseArtifacts ? layout.updater : null,
            bundle: options.target === "macos" ? layout.bundle : null,
          },
          updaterTarget: names.updaterTarget,
          signing: {
            macosIdentity: process.env.APPLE_SIGNING_IDENTITY ? "present" : "ad-hoc",
            updaterKey: process.env.TAURI_SIGNING_PRIVATE_KEY ? "present" : "absent",
          },
        },
        null,
        2,
      ),
    );
    return;
  }

  if (options.target !== hostPackageOs()) {
    throw new Error(
      `This host can only build ${hostPackageOs()}; ${options.target} needs its own runner.`,
    );
  }

  console.log(`Packaging ${product.productName} ${product.version} for ${options.target}...`);

  const releaseRoot = join(root, "apps", "desktop", "release");
  rmSync(releaseRoot, { recursive: true, force: true });
  mkdirSync(releaseRoot, { recursive: true });

  const binary = buildRune(product);
  switch (options.target) {
    case "macos":
      packageMac(product, binary, releaseRoot, releaseArtifacts);
      break;
    case "linux":
      await packageLinux(product, binary, releaseRoot, releaseArtifacts);
      break;
    case "windows":
      await packageWindows(product, binary, releaseRoot, releaseArtifacts);
      break;
  }

  for (const artifact of expectedArtifacts(options.target, layout, releaseArtifacts)) {
    assertArtifact(artifact);
  }
  console.log(
    `\nInstallers written to ${join(releaseRoot, options.target === "macos" ? "dmg" : options.target === "windows" ? "nsis" : "appimage")}`,
  );
}

// ---------------------------------------------------------------------------

export interface PackageOptions {
  target: PackageOs;
  dryRun: boolean;
}

export function parseArgs(argv: string[], host: PackageOs): PackageOptions {
  let target = host;
  let dryRun = false;
  for (let index = 0; index < argv.length; index += 1) {
    const argument = argv[index]!;
    if (argument === "--dry-run") {
      dryRun = true;
    } else if (argument === "--target") {
      const value = argv[index + 1];
      if (!value) throw new Error("--target needs macos, windows, or linux.");
      if (value !== "macos" && value !== "windows" && value !== "linux") {
        throw new Error(`Unknown target ${value}.`);
      }
      target = value;
      index += 1;
    } else {
      throw new Error(`Unknown argument ${argument}.`);
    }
  }
  return { target, dryRun };
}

function buildRune(config: ProductConfig): string {
  runSync("cargo", ["build", "--release", "-p", config.rune.package], { cwd: root });
  const executable =
    process.platform === "win32" ? `${config.rune.binary}.exe` : config.rune.binary;
  const binary = join(root, "target", "release", executable);
  if (!existsSync(binary)) {
    throw new Error(`cargo did not write ${binary}`);
  }
  return binary;
}

function packageMac(
  config: ProductConfig,
  binary: string,
  releaseRoot: string,
  release: boolean,
): void {
  const stage = join(releaseRoot, "macos");
  const app = join(stage, config.macos.bundleName);
  const contents = join(app, "Contents");
  const macos = join(contents, "MacOS");
  const resources = join(contents, "Resources");
  mkdirSync(macos, { recursive: true });
  mkdirSync(resources, { recursive: true });

  copyFileSync(binary, join(macos, config.macos.executableName));
  chmodSync(join(macos, config.macos.executableName), 0o755);
  writeFileSync(join(contents, "Info.plist"), macInfoPlist(config));
  writeFileSync(join(contents, "PkgInfo"), "APPL????\n");
  copyFileSync(resolve(root, config.macos.icon), join(resources, "icon.icns"));
  // Brand assets travel with the bundle for the Rune package.
  cpSync(resolve(root, "assets", "brand"), join(resources, "brand"), { recursive: true });
  copyDesktopLicenses(resources);

  runSync("plutil", ["-lint", join(contents, "Info.plist")], { cwd: root });
  signMacApp(app);

  const dmg = join(releaseRoot, "dmg", artifactNames(config, "macos").installer);
  mkdirSync(join(releaseRoot, "dmg"), { recursive: true });
  runSync(
    "hdiutil",
    ["create", "-volname", config.productName, "-srcfolder", app, "-ov", "-format", "UDZO", dmg],
    { cwd: root },
  );
  const identity = process.env.APPLE_SIGNING_IDENTITY;
  if (identity) {
    runSync("codesign", ["--force", "--sign", identity, "--timestamp", dmg], { cwd: root });
  }

  if (release) {
    const archive = join(releaseRoot, "macos", artifactNames(config, "macos").updater!);
    // No xattrs or AppleDouble metadata: the updater archive is extracted by
    // the Rust installer, which accepts only plain files and directories.
    runSync(
      "tar",
      ["--no-xattrs", "--no-mac-metadata", "-C", stage, "-czf", archive, config.macos.bundleName],
      { cwd: root, env: { ...process.env, COPYFILE_DISABLE: "1" } },
    );
    signUpdaterArtifact(archive, config.version);
  }
}

function signMacApp(app: string): void {
  const identity = process.env.APPLE_SIGNING_IDENTITY;
  const args = identity
    ? ["--force", "--options", "runtime", "--timestamp", "--sign", identity, app]
    : ["--force", "--sign", "-", app];
  runSync("codesign", args, { cwd: root });
  runSync("codesign", ["--verify", "--deep", "--strict", app], { cwd: root });
}

async function packageLinux(
  config: ProductConfig,
  binary: string,
  releaseRoot: string,
  release: boolean,
): Promise<void> {
  const stage = join(releaseRoot, "appimage");
  const appDir = join(stage, "AppDir");
  const binDir = join(appDir, "usr", "bin");
  const iconDir = join(appDir, "usr", "share", "icons", "hicolor", "256x256", "apps");
  const desktopDir = join(appDir, "usr", "share", "applications");
  mkdirSync(binDir, { recursive: true });
  mkdirSync(iconDir, { recursive: true });
  mkdirSync(desktopDir, { recursive: true });

  const executable = join(binDir, config.linux.binaryName);
  copyFileSync(binary, executable);
  chmodSync(executable, 0o755);
  copyFileSync(
    resolve(root, "assets/brand/icon.png"),
    join(iconDir, `${config.productName.toLowerCase()}.png`),
  );
  writeFileSync(
    join(desktopDir, `${config.productName.toLowerCase()}.desktop`),
    linuxDesktopEntry(config),
  );
  copyDesktopLicenses(join(appDir, "usr", "share", "licenses", config.productName.toLowerCase()));
  symlinkSync(`usr/bin/${config.linux.binaryName}`, join(appDir, "AppRun"));
  symlinkSync(
    `usr/share/icons/hicolor/256x256/apps/${config.productName.toLowerCase()}.png`,
    join(appDir, `${config.productName.toLowerCase()}.png`),
  );
  symlinkSync(
    `usr/share/icons/hicolor/256x256/apps/${config.productName.toLowerCase()}.png`,
    join(appDir, ".DirIcon"),
  );
  symlinkSync(
    `usr/share/applications/${config.productName.toLowerCase()}.desktop`,
    join(appDir, `${config.productName.toLowerCase()}.desktop`),
  );

  requireCommand("mksquashfs", "install squashfs-tools on the Linux runner");
  const machine = process.arch === "arm64" ? "aarch64" : "x86_64";
  const runtime = await downloadAppImageRuntime(stage, machine);
  const squashfs = join(stage, "app.squashfs");
  runSync(
    "mksquashfs",
    [appDir, squashfs, "-root-owned", "-noappend", "-comp", "gzip", "-no-progress"],
    {
      cwd: root,
    },
  );
  const appImage = join(releaseRoot, "appimage", artifactNames(config, "linux").installer);
  mkdirSync(join(releaseRoot, "appimage"), { recursive: true });
  writeFileSync(appImage, Buffer.concat([readFileSync(runtime), readFileSync(squashfs)]));
  chmodSync(appImage, 0o755);

  if (release) {
    signUpdaterArtifact(appImage, config.version);
  }
}

function copyDesktopLicenses(destination: string): void {
  mkdirSync(destination, { recursive: true });
  for (const name of desktopLicenses) {
    copyFileSync(join(runeAssets, name), join(destination, name));
  }
}

const APPIMAGE_RUNTIMES: Record<string, { url: string; sha256: string }> = {
  x86_64: {
    url: "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64",
    sha256: "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d",
  },
  aarch64: {
    url: "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-aarch64",
    sha256: "00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444",
  },
};

async function downloadAppImageRuntime(stage: string, machine: string): Promise<string> {
  const pinned = APPIMAGE_RUNTIMES[machine];
  if (!pinned) throw new Error(`No pinned AppImage runtime for ${machine}.`);
  const target = join(stage, "runtime");
  const response = await fetch(pinned.url, { redirect: "follow" });
  if (!response.ok) {
    throw new Error(`AppImage runtime download failed: HTTP ${response.status}`);
  }
  const bytes = Buffer.from(await response.arrayBuffer());
  const digest = createHash("sha256").update(bytes).digest("hex");
  if (digest !== pinned.sha256) {
    throw new Error(`AppImage runtime checksum ${digest} != ${pinned.sha256}`);
  }
  writeFileSync(target, bytes);
  chmodSync(target, 0o755);
  return target;
}

async function packageWindows(
  config: ProductConfig,
  binary: string,
  releaseRoot: string,
  release: boolean,
): Promise<void> {
  const stage = join(releaseRoot, "nsis");
  mkdirSync(stage, { recursive: true });
  const exe = join(stage, `${config.windows.executableName}.exe`);
  copyFileSync(binary, exe);

  await stampWindowsExecutable(config, exe);

  const script = join(stage, "installer.nsi");
  writeFileSync(script, nsisScript(config, exe));
  const makensis = findMakensis();
  requireCommand(makensis, "install NSIS or set MAKENSIS to makensis.exe");
  runSync(makensis, [script], { cwd: root });

  if (release) {
    const installer = join(stage, artifactNames(config, "windows").installer);
    signUpdaterArtifact(installer, config.version);
  }
}

export async function stampWindowsExecutable(config: ProductConfig, exe: string): Promise<void> {
  const version = versionQuad(config.version);
  await rcedit(exe, {
    icon: resolve(root, "assets/brand/icon.ico"),
    "file-version": version,
    "product-version": version,
    "version-string": {
      ProductName: config.productName,
      CompanyName: config.windows.publisher,
    },
  });
}

function requireCommand(command: string, hint: string): void {
  const probe = spawnSync(command, [], { encoding: "utf8" });
  if (probe.error) {
    throw new Error(`${command} is not available on this runner: ${hint}`);
  }
}

function findMakensis(): string {
  const configured = process.env.MAKENSIS;
  if (configured && existsSync(configured)) return configured;
  const candidates = [
    "C:\\Program Files (x86)\\NSIS\\makensis.exe",
    "C:\\Program Files\\NSIS\\makensis.exe",
  ];
  const found = candidates.find((candidate) => existsSync(candidate));
  if (found) return found;
  return "makensis";
}

const toWindowsPath = (path: string) => path.replaceAll("/", "\\");

export function nsisScript(config: ProductConfig, exe: string): string {
  const installDir = "$LOCALAPPDATA\\LiSCA";
  const installer = toWindowsPath(
    resolve(dirname(exe), artifactNames(config, "windows").installer),
  );
  const installLicenses = desktopLicenses
    .map((name) => `  File "${toWindowsPath(join(runeAssets, name))}"`)
    .join("\n");
  const uninstallLicenses = desktopLicenses
    .map((name) => `  Delete "$INSTDIR\\${name}"`)
    .join("\n");
  return `Unicode true
!include "MUI2.nsh"
!define APP_NAME "${config.productName}"
!define APP_EXE "${config.windows.executableName}.exe"
!define APP_VERSION "${config.version}"

Name "\${APP_NAME}"
OutFile "${installer}"
InstallDir "${installDir}"
InstallDirRegKey HKCU "Software\\\${APP_NAME}" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma

VIProductVersion "${versionQuad(config.version)}"
VIAddVersionKey "ProductName" "\${APP_NAME}"
VIAddVersionKey "ProductVersion" "\${APP_VERSION}"
VIAddVersionKey "CompanyName" "${config.windows.publisher}"
VIAddVersionKey "FileDescription" "\${APP_NAME} installer"
VIAddVersionKey "FileVersion" "\${APP_VERSION}"

!define MUI_ICON "${toWindowsPath(resolve(root, "assets/brand/icon.ico"))}"
!define MUI_UNICON "${toWindowsPath(resolve(root, "assets/brand/icon.ico"))}"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section "Install"
  SetOutPath "$INSTDIR"
  File "${toWindowsPath(exe)}"
${installLicenses}
  WriteUninstaller "$INSTDIR\\Uninstall.exe"
  CreateShortCut "$SMPROGRAMS\\\${APP_NAME}.lnk" "$INSTDIR\\\${APP_EXE}"
  CreateShortCut "$DESKTOP\\\${APP_NAME}.lnk" "$INSTDIR\\\${APP_EXE}"
  WriteRegStr HKCU "Software\\\${APP_NAME}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\\${APP_NAME}" "DisplayName" "\${APP_NAME}"
  WriteRegStr HKCU "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\\${APP_NAME}" "DisplayVersion" "\${APP_VERSION}"
  WriteRegStr HKCU "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\\${APP_NAME}" "Publisher" "${config.windows.publisher}"
  WriteRegStr HKCU "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\\${APP_NAME}" "DisplayIcon" "$INSTDIR\\\${APP_EXE}"
  WriteRegStr HKCU "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\\${APP_NAME}" "UninstallString" "$INSTDIR\\Uninstall.exe"
  WriteRegDWORD HKCU "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\\${APP_NAME}" "NoModify" 1
  WriteRegDWORD HKCU "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\\${APP_NAME}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  Delete "$DESKTOP\\\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\\\${APP_NAME}.lnk"
  Delete "$INSTDIR\\\${APP_EXE}"
${uninstallLicenses}
  Delete "$INSTDIR\\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\\${APP_NAME}"
  DeleteRegKey HKCU "Software\\\${APP_NAME}"
SectionEnd
`;
}

function versionQuad(version: string): string {
  const [major = 0, minor = 0, patch = 0] = version
    .split(/[.+-]/)
    .map((part) => Number.parseInt(part, 10));
  return `${major}.${minor}.${patch}.0`;
}

function signUpdaterArtifact(file: string, version: string): void {
  if (!version.trim()) {
    throw new Error(
      `Refusing to sign ${file} without the canonical product version from ${PRODUCT_CONFIG_PATH}.`,
    );
  }
  const key = process.env.TAURI_SIGNING_PRIVATE_KEY;
  if (!key) {
    throw new Error(
      `LISCA_UPDATER_ARTIFACTS=1 needs TAURI_SIGNING_PRIVATE_KEY to sign ${file}; refusing to publish an unsigned feed payload.`,
    );
  }
  // The signer is a Rust binary in the updater crate. It reads the same
  // environment variables as the old Tauri signer and writes the same Base64
  // Minisign `.sig` file. The version is recorded in the signed trusted
  // comment so the updater can reject a valid artifact for another release.
  // Run it through cargo so release runners do not need the removed desktop
  // CLI package.
  const result = spawnSync(
    "cargo",
    [
      "run",
      "--quiet",
      "-p",
      "lisca-updater",
      "--bin",
      "lisca-sign",
      "--",
      "sign",
      file,
      "--version",
      version,
    ],
    {
      cwd: root,
      env: process.env,
      encoding: "utf8",
    },
  );
  if (result.status !== 0) {
    throw new Error(`Signing ${file} failed: ${result.stderr || result.stdout || "unknown"}`);
  }
  assertArtifact(`${file}.sig`);
}

function expectedArtifacts(
  target: PackageOs,
  paths: ReturnType<typeof releaseLayout>,
  release: boolean,
): string[] {
  const artifacts = [paths.installer];
  if (target === "macos") artifacts.push(paths.bundle);
  if (release) artifacts.push(paths.updater, `${paths.updater}.sig`);
  return artifacts.map((path) => resolve(root, path));
}

function assertArtifact(path: string): void {
  if (!existsSync(path)) throw new Error(`Expected artifact ${path} was not written.`);
  const stats = statSync(path);
  if (!stats.isFile() && !stats.isDirectory()) {
    throw new Error(`${path} is neither a file nor a directory.`);
  }
  if (stats.isFile() && stats.size === 0) {
    throw new Error(`${path} is empty.`);
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((error: unknown) => {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(1);
  });
}
