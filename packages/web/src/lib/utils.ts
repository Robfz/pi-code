import { type ClassValue, clsx } from "clsx";
import { extendTailwindMerge } from "tailwind-merge";

/**
 * The design tokens' utilities (`index.css`): `text-prose`, `text-step`, … are font sizes, not
 * colours, so `text-xs` replaces them and a colour doesn't; the radius, shadow and easing scales
 * add their own steps.
 */
const twMerge = extendTailwindMerge({
  extend: {
    theme: {
      text: ["prose", "step", "meta", "micro", "mono"],
      radius: ["8", "12", "16", "24"],
      shadow: ["float"],
      ease: ["standard"],
    },
  },
});

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}
