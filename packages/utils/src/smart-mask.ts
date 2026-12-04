/**
 * Apply a raw 0/1 Smart-segment kernel result to one annotation class.
 *
 * The kernel returns a binary plane. It must never replace a multi-class mask
 * wholesale: only the selected class is cleared and repainted. Pixels of other
 * classes, and pixels the kernel did not select, are left untouched.
 */
export function applyBinaryMask(mask: Uint8Array, binary: Uint8Array, value: number): Uint8Array {
  const next = mask.slice();
  const length = Math.min(next.length, binary.length);
  for (let index = 0; index < length; index += 1) {
    if (binary[index]) next[index] = value;
  }
  return next;
}

/** Largest class byte in a mask, read iteratively so a large mask cannot overflow the stack. */
export function maskMaxValue(mask: Uint8Array): number {
  let max = 0;
  for (let index = 0; index < mask.length; index += 1) {
    const value = mask[index] ?? 0;
    if (value > max) max = value;
  }
  return max;
}

/**
 * Clear the active class and apply a binary kernel result to it.
 *
 * This is the established Smart-segment behavior: previously painted pixels of
 * the active class are replaced by the new prediction, while every other class
 * and every unselected pixel survives.
 */
export function applySmartSegmentMask(
  mask: Uint8Array,
  binary: Uint8Array,
  value: number,
): Uint8Array {
  const cleared = mask.slice();
  for (let index = 0; index < cleared.length; index += 1) {
    if (cleared[index] === value) cleared[index] = 0;
  }
  return applyBinaryMask(cleared, binary, value);
}
