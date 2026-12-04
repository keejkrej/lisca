/**
 * The one canonical LiSCA product/release config.
 *
 * `apps/desktop/product.json` owns the identifier, name, version, icon and the
 * updater feed/key. The Rune packager and release scripts both read it, so a
 * release bump cannot update one app and leave the other behind.
 */
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";

export interface ProductConfig {
  identifier: string;
  productName: string;
  version: string;
  rune: { package: string; binary: string };
  macos: {
    bundleName: string;
    executableName: string;
    minimumSystemVersion: string;
    category: string;
    icon: string;
    copyright: string;
  };
  linux: { binaryName: string; categories: string; comment: string };
  windows: { executableName: string; publisher: string };
  updater: {
    publicKey: string;
    endpoint: string;
    legacyEndpoint: string;
    /** Every shipped update must carry a signed release version. */
    requireSignedVersion: boolean;
  };
}

export type PackageOs = "macos" | "windows" | "linux";

export const PRODUCT_CONFIG_PATH = "apps/desktop/product.json";
export const DESKTOP_PACKAGE_PATH = "apps/desktop/package.json";
export const RELEASE_DIR = "apps/desktop/release";

const SEMVER =
  /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/;

export function readProduct(root: string): ProductConfig {
  const path = resolve(root, PRODUCT_CONFIG_PATH);
  const product = JSON.parse(readFileSync(path, "utf8")) as ProductConfig;
  validateProduct(root, product);
  return product;
}

/** Throw on a product config that would ship a different app or feed. */
export function validateProduct(root: string, product: ProductConfig): void {
  if (product.identifier !== "com.lisca.app") {
    throw new Error(`Product identifier must stay com.lisca.app; got ${product.identifier}`);
  }
  if (product.productName !== "LiSCA") {
    throw new Error(`Product name must stay LiSCA; got ${product.productName}`);
  }
  if (!SEMVER.test(product.version)) {
    throw new Error(`Product version ${product.version} is not SemVer.`);
  }
  if (!product.updater.endpoint.startsWith("https://github.com/")) {
    throw new Error("The updater endpoint must be an absolute HTTPS GitHub URL.");
  }
  if (!product.updater.endpoint.includes("/lisca-update/")) {
    throw new Error("The canonical updater endpoint must stay the lisca-update feed.");
  }
  if (!product.updater.legacyEndpoint.includes("/studio-update/")) {
    throw new Error("The legacy updater endpoint must stay the studio-update mirror.");
  }
  if (product.updater.publicKey.trim().length === 0) {
    throw new Error("The updater public key is empty.");
  }
  if (product.updater.requireSignedVersion !== true) {
    throw new Error(
      "The updater must require a signed release version (requireSignedVersion: true).",
    );
  }
  if (!existsSync(resolve(root, product.macos.icon))) {
    throw new Error(`Missing macOS icon ${product.macos.icon}.`);
  }
  const desktopPackage = JSON.parse(readFileSync(resolve(root, DESKTOP_PACKAGE_PATH), "utf8")) as {
    version?: string;
  };
  if (desktopPackage.version !== product.version) {
    throw new Error(
      `${DESKTOP_PACKAGE_PATH} version ${desktopPackage.version} != ${PRODUCT_CONFIG_PATH} version ${product.version}.`,
    );
  }
}

export function hostPackageOs(platform: NodeJS.Platform = process.platform): PackageOs {
  switch (platform) {
    case "darwin":
      return "macos";
    case "win32":
      return "windows";
    case "linux":
      return "linux";
    default:
      throw new Error(`Unsupported packaging host ${platform}.`);
  }
}

/** The architecture spelling the updater manifest uses. */
export function updaterTarget(
  os: PackageOs,
  arch: string = process.arch,
): "darwin-aarch64" | "darwin-x86_64" | "windows-x86_64" | "linux-x86_64" | "linux-aarch64" {
  const arm = arch === "arm64" || arch === "aarch64";
  switch (os) {
    case "macos":
      return arm ? "darwin-aarch64" : "darwin-x86_64";
    case "windows":
      if (!arm && arch !== "x64" && arch !== "x86_64") {
        throw new Error(`Unsupported Windows arch ${arch}.`);
      }
      return "windows-x86_64";
    case "linux":
      if (arm) return "linux-aarch64";
      if (arch !== "x64" && arch !== "x86_64") {
        throw new Error(`Unsupported Linux arch ${arch}.`);
      }
      return "linux-x86_64";
  }
}

/** The platform keys the release workflow builds and the feed requires. */
export const RELEASE_TARGETS = ["darwin-aarch64", "windows-x86_64", "linux-x86_64"] as const;

export function assertReleaseTarget(target: string): void {
  if (!(RELEASE_TARGETS as readonly string[]).includes(target)) {
    throw new Error(
      `The release matrix builds ${RELEASE_TARGETS.join(", ")}; ${target} is not published.`,
    );
  }
}

export interface ArtifactNames {
  /** Install file users download. */
  installer: string;
  /** File the updater installs; null when it is the installer itself. */
  updater: string | null;
  /** Manifest platform key. */
  updaterTarget: string;
}

export function artifactNames(
  product: ProductConfig,
  os: PackageOs,
  arch: string = process.arch,
): ArtifactNames {
  const target = updaterTarget(os, arch);
  const arm = target.endsWith("aarch64");
  const version = product.version;
  switch (os) {
    case "macos": {
      const suffix = arm ? "aarch64" : "x86_64";
      return {
        installer: `${product.productName}_${version}_${suffix}.dmg`,
        updater: `${product.productName}_${suffix}.app.tar.gz`,
        updaterTarget: target,
      };
    }
    case "windows": {
      const suffix = arm ? "arm64" : "x64";
      const name = `${product.productName}_${version}_${suffix}-setup.exe`;
      return { installer: name, updater: name, updaterTarget: target };
    }
    case "linux": {
      const suffix = arm ? "aarch64" : "amd64";
      const name = `${product.productName}_${version}_${suffix}.AppImage`;
      return { installer: name, updater: name, updaterTarget: target };
    }
  }
}

/** Paths the packager writes under `apps/desktop/release`. */
export interface ReleaseLayout {
  installer: string;
  updater: string;
  bundle: string;
}

export function releaseLayout(
  product: ProductConfig,
  os: PackageOs,
  arch: string = process.arch,
): ReleaseLayout {
  const names = artifactNames(product, os, arch);
  switch (os) {
    case "macos":
      return {
        installer: `${RELEASE_DIR}/dmg/${names.installer}`,
        updater: `${RELEASE_DIR}/macos/${names.updater}`,
        bundle: `${RELEASE_DIR}/macos/${product.macos.bundleName}`,
      };
    case "windows":
      return {
        installer: `${RELEASE_DIR}/nsis/${names.installer}`,
        updater: `${RELEASE_DIR}/nsis/${names.updater ?? names.installer}`,
        bundle: `${RELEASE_DIR}/nsis/${product.windows.executableName}.exe`,
      };
    case "linux":
      return {
        installer: `${RELEASE_DIR}/appimage/${names.installer}`,
        updater: `${RELEASE_DIR}/appimage/${names.updater ?? names.installer}`,
        bundle: `${RELEASE_DIR}/appimage/${product.linux.binaryName}`,
      };
  }
}

/** CFBundleVersion: a monotonic numeric build identifier. */
export function appBuildNumber(version: string): string {
  const [major, minor, patch] = version.split(/[.+-]/).map((part) => Number.parseInt(part, 10));
  if (![major, minor, patch].every((part) => Number.isFinite(part))) {
    throw new Error(`Cannot build Info.plist version from ${version}.`);
  }
  return String(major! * 10_000 + minor! * 100 + patch!);
}

function xml(value: string): string {
  return value
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&apos;");
}

/** The complete macOS `Info.plist` for the Rune bundle. */
export function macInfoPlist(product: ProductConfig): string {
  const { macos } = product;
  return `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>${xml(product.productName)}</string>
  <key>CFBundleDisplayName</key><string>${xml(product.productName)}</string>
  <key>CFBundleIdentifier</key><string>${xml(product.identifier)}</string>
  <key>CFBundleExecutable</key><string>${xml(macos.executableName)}</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${xml(product.version)}</string>
  <key>CFBundleVersion</key><string>${appBuildNumber(product.version)}</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>${xml(macos.minimumSystemVersion)}</string>
  <key>LSApplicationCategoryType</key><string>${xml(macos.category)}</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>NSHumanReadableCopyright</key><string>${xml(macos.copyright)}</string>
</dict></plist>
`;
}

/** Linux `.desktop` entry used inside the AppImage and its install tree. */
export function linuxDesktopEntry(product: ProductConfig): string {
  return `[Desktop Entry]
Type=Application
Name=${product.productName}
Comment=${product.linux.comment}
Exec=${product.linux.binaryName} %U
Icon=${product.productName.toLowerCase()}
Terminal=false
Categories=${product.linux.categories}
`;
}
