import { afterEach, describe, expect, it } from "vitest";
import { preventStrayFileDrops } from "./file-drop";

/** A drag event with a jsdom-less `DataTransfer` stand-in. */
function dragEvent(type: string, types: string[]) {
  const event = new Event(type, { bubbles: true, cancelable: true });
  const dataTransfer = { types, files: [], dropEffect: "copy" };
  Object.defineProperty(event, "dataTransfer", { value: dataTransfer });
  return { event, dataTransfer };
}

describe("preventStrayFileDrops", () => {
  let uninstall = () => {};
  afterEach(() => uninstall());

  it("refuses file drags and drops outside drop zones, and leaves other drags alone", () => {
    uninstall = preventStrayFileDrops();
    const over = dragEvent("dragover", ["Files"]);
    document.body.dispatchEvent(over.event);
    expect(over.event.defaultPrevented).toBe(true);
    expect(over.dataTransfer.dropEffect).toBe("none");

    const drop = dragEvent("drop", ["Files"]);
    document.body.dispatchEvent(drop.event);
    expect(drop.event.defaultPrevented).toBe(true);

    const text = dragEvent("drop", ["text/plain"]);
    document.body.dispatchEvent(text.event);
    expect(text.event.defaultPrevented).toBe(false);
  });

  it("keeps the drop effect of a zone that accepted the drag", () => {
    uninstall = preventStrayFileDrops();
    const zone = document.createElement("div");
    document.body.append(zone);
    zone.addEventListener("dragover", (event) => event.preventDefault());
    const over = dragEvent("dragover", ["Files"]);
    zone.dispatchEvent(over.event);
    expect(over.dataTransfer.dropEffect).toBe("copy");
    zone.remove();
  });
});
