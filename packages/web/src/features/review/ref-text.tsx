import { REF_COLOR, splitRefs } from "@/lib/refs";
import { cn } from "@/lib/utils";
import { useOpenPr, useOpenReference } from "./open-reference";

const BUTTON_CLASS = cn("inline cursor-pointer text-left hover:underline", REF_COLOR);

/**
 * Plain text with its line references as blue buttons that open those lines, and its PR
 * references (`#<number>`) as blue buttons that open the PR's tab.
 */
export function RefText({ text }: { text: string }) {
  const open = useOpenReference();
  const openPr = useOpenPr();
  return splitRefs(text).map((part, index) => {
    if (part.kind === "text") return part.text;
    return (
      <button
        // biome-ignore lint/suspicious/noArrayIndexKey: the parts of one text, in order
        key={index}
        type="button"
        {...(part.kind === "line" ? { "data-code-ref": "" } : { "data-pr-ref": part.pr })}
        onClick={() => (part.kind === "line" ? open(part.match) : openPr(part.pr))}
        className={BUTTON_CLASS}
      >
        {part.text}
      </button>
    );
  });
}
