import { listCachedModelFiles } from "../../shared/transformers-cache";

export const SAM_MODEL_ID = "Xenova/slimsam-77-uniform";

const SHARED_CONFIG_FILES = ["config.json", "preprocessor_config.json"] as const;

const QUANTIZED_WEIGHT_FILES = [
  "onnx/vision_encoder_quantized.onnx",
  "onnx/prompt_encoder_mask_decoder_quantized.onnx",
] as const;

const FP16_WEIGHT_FILES = [
  "onnx/vision_encoder_fp16.onnx",
  "onnx/prompt_encoder_mask_decoder_fp16.onnx",
] as const;

const ALL_CACHE_FILES = [
  ...SHARED_CONFIG_FILES,
  ...QUANTIZED_WEIGHT_FILES,
  ...FP16_WEIGHT_FILES,
] as const;

export async function isSamModelCached(modelId = SAM_MODEL_ID): Promise<boolean> {
  const cached = new Set(await listCachedModelFiles(modelId, ALL_CACHE_FILES));
  const hasConfig = SHARED_CONFIG_FILES.every((file) => cached.has(file));
  if (!hasConfig) return false;
  const hasQuantized = QUANTIZED_WEIGHT_FILES.every((file) => cached.has(file));
  const hasFp16 = FP16_WEIGHT_FILES.every((file) => cached.has(file));
  return hasQuantized || hasFp16;
}

export async function listCachedSamModelFiles(modelId = SAM_MODEL_ID): Promise<string[]> {
  return listCachedModelFiles(modelId, ALL_CACHE_FILES);
}
