// Device descriptor strings can have NUL padding. Keep the C-visible prefix.
export function sanitizeDeviceText(value: string | null | undefined): string | undefined {
  if (value === undefined || value === null) return undefined;
  const end = value.indexOf('\u0000');
  const text = end < 0 ? value : value.substring(0, end);
  return text.length === 0 ? undefined : text;
}
