/**
 * Canonical `assay.json` types and schemas for hosts that are not the wizard.
 *
 * The fullstack product authors and reads complete assay documents, so it
 * needs the canonical contract rather than a reduced summary. Keeping the
 * re-export here means consumers depend on `@lisca/client`, as the browser
 * product already does, and never reach around it into the contracts package.
 */
export {
  ASSAY_TYPE,
  ASSAY_DEFAULT_INTERVAL_MINUTES,
  BINDING_DEFAULT_BOX_SIZE,
  BINDING_DEFAULT_MIN_GRADIENT,
  DEFAULT_FOLDER_SOURCE_TEMPLATE,
  ENABLED_APP_ASSAY_IDS,
  POSITION_INDEX_VERSION,
  assayUsesBindingDetect,
  assayUsesSkipSegment,
} from "@lisca/contracts/assay";

export {
  AssayAnalysisConfigSchema,
  AssayIntervalUnitSchema,
  AssayJsonFileSchema,
  AssayTypeSchema,
} from "@lisca/contracts";

export type {
  AppAssayId,
  AppAssaySampleRow,
  AppDataSourceKind,
  AppIntervalUnit,
  AssayAnalysisConfig,
} from "@lisca/contracts/assay";
export type { AssayIntervalUnit, AssayJsonFile, AssaySampleRow } from "@lisca/contracts";
