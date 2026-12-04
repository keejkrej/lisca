/** @typedef {typeof DESKTOP_PRODUCTS[keyof typeof DESKTOP_PRODUCTS]} DesktopProductConfig */

const { LISCA_APP_PORTS } = require("./lisca-dev-ports.cjs");

/**
 * The one shipped desktop product. `desktopDir` is the repo-relative Tauri app
 * directory; `webPkg` is the web frontend its installer embeds.
 */
const DESKTOP_PRODUCTS = {
  lisca: {
    webPkg: "@lisca/web",
    desktopDir: "apps/desktop",
    port: LISCA_APP_PORTS.lisca.publicPort,
    backendPort: LISCA_APP_PORTS.lisca.backendPort,
    appId: "com.lisca.app",
    productName: "LiSCA",
    executableName: "lisca",
  },
};

module.exports = { DESKTOP_PRODUCTS };
