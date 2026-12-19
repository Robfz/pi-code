/** The " · " between the parts of a meta or status line, in the faint text colour. */
export function DotSep() {
  return (
    <span aria-hidden className="-mx-1 text-faint-foreground">
      ·
    </span>
  );
}
