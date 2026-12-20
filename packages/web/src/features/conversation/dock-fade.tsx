/**
 * The fade under a floating composer dock (`dock-space`): `--dock-space` tall, from transparent into `to`, the
 * surface the dock floats over, across its top 1.5rem.
 */
export function DockFade({ to }: { to: string }) {
  return (
    <div
      aria-hidden
      className="pointer-events-none absolute inset-x-0 bottom-0 z-10 h-(--dock-space)"
      style={{ backgroundImage: `linear-gradient(to bottom, transparent, ${to} 1.5rem)` }}
    />
  );
}
