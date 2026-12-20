import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { BashExecutionView } from "./bash-execution";

const bash = (output: string, result: { exitCode?: number; cancelled?: boolean } = {}) => ({
  command: "make",
  output,
  exitCode: result.exitCode,
  cancelled: result.cancelled ?? false,
  truncated: false,
});

const trigger = () => screen.getByRole("button", { name: /\$ make/ });

describe("BashExecutionView", () => {
  it("open while running", () => {
    render(<BashExecutionView bash={bash("building\n")} running />);
    expect(trigger()).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByText("building")).toBeInTheDocument();
  });

  it("collapsed once it succeeds", () => {
    render(<BashExecutionView bash={bash("built\n", { exitCode: 0 })} />);
    expect(trigger()).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByText("built")).toBeNull();
  });

  it.each([
    ["failed", { exitCode: 2 }],
    ["cancelled", { cancelled: true }],
  ])("open when %s with short output", (_, result) => {
    render(<BashExecutionView bash={bash("boom\n", result)} />);
    expect(trigger()).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByText("boom")).toBeInTheDocument();
  });

  it("collapsed when it fails with more than 12 lines", () => {
    const output = Array.from({ length: 13 }, (_, i) => `error ${i + 1}`).join("\n");
    render(<BashExecutionView bash={bash(output, { exitCode: 2 })} />);
    expect(trigger()).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByText(/error 1/)).toBeNull();
  });
});
