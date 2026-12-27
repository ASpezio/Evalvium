// JS_MARK: the sample is read, never imported.
export function normalize(value) {
  return Math.max(0, Math.min(1, value));
}
const percent = (value) => normalize(value) * 100;
