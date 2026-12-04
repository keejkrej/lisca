/** The single LiSCA product every operation is served by. */
export type ProductId = "lisca";

/**
 * Which product servers mount a given operation. LiSCA ships one app, so every
 * operation is served by `lisca`.
 */
export function productsForOperation(_operationId: string): ProductId[] {
  return ["lisca"];
}

/** True when the operation's JSON payload embeds raw pixels (base64). */
export function isFramePayloadOperation(operationId: string): boolean {
  return operationId === "align.loadFrame" || operationId === "annotate.loadRoiFrame";
}

/** True when the operation's JSON payload embeds a mask PNG (base64). */
export function isMaskPayloadOperation(operationId: string): boolean {
  return operationId === "annotate.loadRoiFrameAnnotation";
}
