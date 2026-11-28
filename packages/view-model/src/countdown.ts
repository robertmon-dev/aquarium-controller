export function remainingSeconds(
  expiresInS: number | null,
  anchorMs: number,
  nowMs: number,
): number | null {
  if (expiresInS === null) return null;

  const deadlineMs = anchorMs + expiresInS * 1000;
  const left = Math.max(0, Math.ceil((deadlineMs - nowMs) / 1000));

  return Math.min(expiresInS, left);
}
