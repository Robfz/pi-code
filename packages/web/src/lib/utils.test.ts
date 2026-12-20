import { describe, expect, it } from "vitest";
import { cn } from "./utils";

describe("cn", () => {
  it.each([
    // Token sizes are sizes: a later size replaces them, a colour doesn't.
    [["text-prose", "text-sm"], "text-sm"],
    [["text-step", "text-meta"], "text-meta"],
    [["text-micro", "text-muted-foreground"], "text-micro text-muted-foreground"],
    [["text-mono", "text-diff-add-text"], "text-mono text-diff-add-text"],
    [["text-prose", "text-status-error-text"], "text-prose text-status-error-text"],
    // Radius, shadow and easing steps replace their kind.
    [["rounded-16", "rounded-8"], "rounded-8"],
    [["rounded-md", "rounded-24"], "rounded-24"],
    [["shadow-sm", "shadow-float"], "shadow-float"],
    [["ease-in", "ease-standard"], "ease-standard"],
  ])("merges %j into %j", (classes, merged) => {
    expect(cn(...classes)).toBe(merged);
  });
});
