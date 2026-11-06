export function withoutStyle(props: Record<string, unknown>): Record<string, unknown> {
  const { style: _style, ...rest } = props;
  return rest;
}
