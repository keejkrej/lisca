/** @typedef {typeof DESKTOP_PRODUCTS[keyof typeof DESKTOP_PRODUCTS]} DesktopProductConfig */

const product = require("../apps/desktop/product.json");

/**
 * The one shipped desktop product. Release identity (identifier, name,
 * version, feeds) lives in `apps/desktop/product.json`. This table adds only
 * the dev port and the Rune package/binary names; there is no Tauri shell,
 * frontend package, or backend port.
 */
const DESKTOP_PRODUCTS = {
  lisca: {
    desktopDir: "apps/desktop",
    port: 18767,
    appId: product.identifier,
    productName: product.productName,
    version: product.version,
    runePackage: product.rune.package,
    runeBinary: product.rune.binary,
  },
};

module.exports = { DESKTOP_PRODUCTS };
