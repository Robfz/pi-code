import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FileTextIcon } from "lucide-react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { CollapsibleRow } from "./collapsible-row";

const tail = (root: HTMLElement) => root.querySelector('[data-slot="row-tail"]') as HTMLElement;

describe("CollapsibleRow", () => {
  it("toggles by click, Enter and Space, reflected in aria-expanded", async () => {
    const user = userEvent.setup();
    render(
      <CollapsibleRow icon={<FileTextIcon />} label="Read notes.txt">
        <p>the body</p>
      </CollapsibleRow>,
    );
    const trigger = screen.getByRole("button", { name: /Read notes\.txt/ });
    expect(trigger).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByText("the body")).toBeNull();

    await user.click(trigger);
    expect(trigger).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByText("the body")).toBeInTheDocument();

    await user.keyboard("{Enter}");
    expect(trigger).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByText("the body")).toBeNull();

    await user.keyboard(" ");
    expect(trigger).toHaveAttribute("aria-expanded", "true");
  });

  it("follows a controlled open state and reports toggles", async () => {
    const onOpenChange = vi.fn();
    function Controlled() {
      const [open, setOpen] = useState(true);
      return (
        <>
          <button type="button" onClick={() => setOpen(false)}>
            close
          </button>
          <CollapsibleRow
            label="Row"
            open={open}
            onOpenChange={(next) => {
              onOpenChange(next);
              setOpen(next);
            }}
          >
            <p>the body</p>
          </CollapsibleRow>
        </>
      );
    }
    const user = userEvent.setup();
    render(<Controlled />);
    const trigger = screen.getByRole("button", { name: "Row" });
    expect(trigger).toHaveAttribute("aria-expanded", "true");
    await user.click(screen.getByRole("button", { name: "close" }));
    expect(trigger).toHaveAttribute("aria-expanded", "false");
    await user.click(trigger);
    expect(onOpenChange).toHaveBeenCalledWith(true);
    expect(trigger).toHaveAttribute("aria-expanded", "true");
  });

  it("always shows the tail and the chevron, not only on hover", () => {
    const { container } = render(
      <CollapsibleRow label="Row" tail="1.2s">
        <p>the body</p>
      </CollapsibleRow>,
    );
    expect(tail(container)).toHaveTextContent("1.2s");
    expect(tail(container).className).not.toMatch(/opacity/);
    expect(tail(container).querySelector("svg")).not.toBeNull(); // the chevron
  });

  it("is a 44px step line on phones, inset like the cards' contents; nested rows aren't", () => {
    const { rerender } = render(
      <CollapsibleRow label="Row">
        <p>the body</p>
      </CollapsibleRow>,
    );
    expect(screen.getByRole("button", { name: "Row" })).toHaveClass(
      "min-h-(--row-1)",
      "px-(--inset)",
      "text-step",
    );
    rerender(
      <CollapsibleRow nested label="Row">
        <p>the body</p>
      </CollapsibleRow>,
    );
    const nested = screen.getByRole("button", { name: "Row" });
    expect(nested).toHaveClass("min-h-8", "max-lg:after:-inset-y-1.5");
    expect(nested).not.toHaveClass("px-(--inset)");
  });

  it("a row without a body has no chevron and doesn't toggle", async () => {
    const { container } = render(
      <CollapsibleRow icon={<FileTextIcon />} label="Read" tail="3ms" />,
    );
    expect(screen.queryByRole("button")).toBeNull();
    expect(container.querySelector("[aria-expanded]")).toBeNull();
    expect(tail(container)).toHaveTextContent("3ms");
    expect(tail(container).querySelector("svg")).toBeNull();
    await userEvent.setup().click(screen.getByText("Read"));
    expect(container.querySelector('[data-state="open"]')).toBeNull();
  });

  it("shows `collapsed` content only while collapsed", async () => {
    render(
      <CollapsibleRow label="Row" collapsed={<p>preview</p>}>
        <p>the body</p>
      </CollapsibleRow>,
    );
    expect(screen.getByText("preview")).toBeInTheDocument();
    await userEvent.setup().click(screen.getByRole("button", { name: "Row" }));
    expect(screen.queryByText("preview")).toBeNull();
  });
});
