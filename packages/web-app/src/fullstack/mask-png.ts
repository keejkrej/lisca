import { bytesToBase64 } from "./base64";

/** Browser-only PNG mask decode used by the Annotate subscription. */
export const decodeMaskPng = async (
  bytes: Uint8Array,
  width: number,
  height: number,
): Promise<Uint8Array> => {
  const image = await new Promise<HTMLImageElement>((resolve, reject) => {
    const target = new Image();
    target.addEventListener("load", () => resolve(target));
    target.addEventListener("error", () => reject(new Error("Failed to decode annotation mask")));
    target.src = `data:image/png;base64,${bytesToBase64(bytes)}`;
  });
  if (image.naturalWidth !== width || image.naturalHeight !== height) {
    throw new Error("Annotation mask dimensions do not match ROI frame");
  }
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext("2d");
  if (!context) throw new Error("Failed to prepare annotation mask canvas");
  context.drawImage(image, 0, 0);
  const data = context.getImageData(0, 0, width, height).data;
  const mask = new Uint8Array(width * height);
  for (let index = 0; index < mask.length; index += 1) mask[index] = data[index * 4] ?? 0;
  return mask;
};
