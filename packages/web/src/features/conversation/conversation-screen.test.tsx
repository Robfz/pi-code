import {
  initialLiveState,
  type RpcSessionState,
  type ServerEvent,
  type SessionEntry,
} from "@pi-code/protocol";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { DESKTOP_QUERY } from "@/lib/use-media-query";
import type { ConversationStore } from "@/store/conversation-store";
import { useDrafts } from "@/store/drafts";
import { stubMatchMedia } from "@/test/dom-stubs";
import { fixtureEvents, makeAgent } from "@/test/fixtures";
import { hydratedStore, renderWithStore, stubFetch } from "@/test/render";
import { ConversationScreen } from "./conversation-screen";

/** Apply events one by one until `stop` returns true for the event just applied. */
function playUntil(
  store: ConversationStore,
  events: ServerEvent[],
  cursor: { i: number },
  stop: (event: ServerEvent) => boolean,
) {
  act(() => {
    while (cursor.i < events.length) {
      const event = events[cursor.i] as ServerEvent;
      cursor.i++;
      store.getState().apply(event, cursor.i);
      if (stop(event)) break;
    }
  });
}

const isPi = (type: string) => (e: ServerEvent) => e.type === "pi" && e.event.type === type;

describe("ConversationScreen live rendering", () => {
  it("streams text, runs tools and ends with the committed transcript (tool-calls)", async () => {
    const store = hydratedStore();
    await renderWithStore(<ConversationScreen />, store);
    const events = fixtureEvents("tool-calls");
    const cursor = { i: 0 };

    playUntil(store, events, cursor, isPi("agent_start"));
    expect(screen.getByRole("textbox", { name: "Message" })).toHaveAttribute(
      "placeholder",
      "Steer or queue a message…",
    );
    expect(screen.getByRole("button", { name: "Stop" })).toBeInTheDocument();

    // The user message shows as pending until its entry is committed.
    playUntil(
      store,
      events,
      cursor,
      (e) => e.type === "pi" && e.event.type === "message_end" && e.event.message.role === "user",
    );
    const pending = within(screen.getByTestId("live-turn")).getByTestId("user-message");
    expect(pending).toHaveClass("opacity-70");

    playUntil(store, events, cursor, isPi("tool_execution_start"));
    const liveTool = screen.getAllByTestId("tool-call").at(-1);
    expect(liveTool).toHaveAttribute("data-status", "running");

    playUntil(store, events, cursor, () => false);
    expect(screen.queryByTestId("live-turn")).toBeNull();
    const transcript = screen.getByTestId("transcript");
    expect(
      within(transcript)
        .getAllByTestId("tool-call")
        .map((el) => el.dataset.tool),
    ).toEqual(["read", "edit"]);
    for (const el of within(transcript).getAllByTestId("tool-call")) {
      expect(el).toHaveAttribute("data-status", "done");
    }
    expect(screen.getByRole("button", { name: "Send" })).toBeInTheDocument();
    expect(screen.getAllByTestId("user-message")).toHaveLength(1);
    expect(screen.getByTestId("user-message")).not.toHaveClass("opacity-70");
  });

  it("shows the streaming assistant text before it is committed (plain-answer)", async () => {
    const store = hydratedStore();
    await renderWithStore(<ConversationScreen />, store);
    const events = fixtureEvents("plain-answer");
    const cursor = { i: 0 };
    playUntil(
      store,
      events,
      cursor,
      (e) =>
        e.type === "pi" &&
        e.event.type === "message_update" &&
        e.event.assistantMessageEvent.type === "text_delta",
    );
    const streaming = within(screen.getByTestId("live-turn")).getByTestId("assistant-text");
    expect(streaming.textContent?.length).toBeGreaterThan(0);
    playUntil(store, events, cursor, () => false);
    expect(screen.queryByTestId("live-turn")).toBeNull();
    expect(within(screen.getByTestId("transcript")).getAllByTestId("assistant-text")).toHaveLength(
      1,
    );
  });

  it("shows queued steering / follow-up messages (steer-followup)", async () => {
    const store = hydratedStore();
    await renderWithStore(<ConversationScreen />, store);
    const events = fixtureEvents("steer-followup");
    const cursor = { i: 0 };
    playUntil(
      store,
      events,
      cursor,
      (e) =>
        e.type === "pi" &&
        e.event.type === "queue_update" &&
        e.event.steering.length + e.event.followUp.length > 0,
    );
    expect(screen.getByTestId("queue")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Stop & edit/ })).toBeInTheDocument();
    playUntil(store, events, cursor, () => false);
    expect(screen.queryByTestId("queue")).toBeNull();
  });

  it("streams `!` command output until the entry is committed (bash-command)", async () => {
    const store = hydratedStore();
    await renderWithStore(<ConversationScreen />, store);
    const events = fixtureEvents("bash-command");
    const cursor = { i: 0 };
    playUntil(store, events, cursor, (e) => e.type === "bash_output");
    const live = screen.getByTestId("live");
    expect(within(live).getByTestId("bash-execution")).toHaveTextContent("running…");
    playUntil(store, events, cursor, () => false);
    expect(within(screen.getByTestId("live")).queryByTestId("bash-execution")).toBeNull();
    expect(within(screen.getByTestId("transcript")).getAllByTestId("bash-execution")).toHaveLength(
      3,
    );
  });

  it("shows extension dialogs from the stream as sheets (extension-dialog)", async () => {
    const store = hydratedStore();
    await renderWithStore(<ConversationScreen />, store);
    const events = fixtureEvents("extension-dialog");
    const cursor = { i: 0 };
    playUntil(
      store,
      events,
      cursor,
      (e) => e.type === "ui_request" && e.request.method === "select",
    );
    expect(screen.getByTestId("dialog-select")).toHaveTextContent("S0 pick a fruit");
    playUntil(store, events, cursor, (e) => e.type === "ui_resolved");
    expect(screen.queryByTestId("dialog-select")).toBeNull();
    playUntil(
      store,
      events,
      cursor,
      (e) => e.type === "ui_request" && e.request.method === "confirm",
    );
    expect(screen.getByTestId("dialog-confirm")).toHaveTextContent("You picked banana");
  });
});

describe("ConversationScreen branch switch", () => {
  const message = (id: string, parentId: string | null, role: "user" | "assistant") =>
    ({
      id,
      parentId,
      timestamp: new Date(0).toISOString(),
      type: "message",
      message:
        role === "user"
          ? { role, content: `Prompt ${id}`, timestamp: 0 }
          : { role, stopReason: "stop", content: [{ type: "text", text: `Reply ${id}` }] },
    }) as unknown as SessionEntry;

  it("returns to the bottom and follows live once the leaf moves to another branch", async () => {
    // a1 forks into u2 → a2 (the current branch) and u3 → a3.
    const entries = [
      message("u1", null, "user"),
      message("a1", "u1", "assistant"),
      message("u2", "a1", "user"),
      message("a2", "u2", "assistant"),
      message("u3", "a1", "user"),
      message("a3", "u3", "assistant"),
    ];
    const store = hydratedStore({ transcript: { entries, leafId: "a2" } });
    await renderWithStore(<ConversationScreen />, store);
    const scroller = screen.getByTestId("transcript-column").parentElement as HTMLElement;
    let height = 3000;
    Object.defineProperties(scroller, {
      scrollTop: { value: 0, writable: true, configurable: true },
      scrollHeight: { get: () => height, configurable: true },
      clientHeight: { value: 600, configurable: true },
    });
    const scrollTo = (top: number) => {
      scroller.scrollTop = top;
      fireEvent.scroll(scroller);
    };
    const moveLeaf = (leafId: string, appended: SessionEntry[] = []) =>
      act(() =>
        store
          .getState()
          .apply({ type: "entries_appended", entries: appended, leafId }, store.getState().seq + 1),
      );
    // Scrolled up: no longer following.
    scrollTo(2400);
    scrollTo(1000);

    // Along the branch: the reader stays where they are.
    moveLeaf("u4", [message("u4", "a2", "user")]);
    expect(scroller.scrollTop).toBe(1000);

    height = 2000;
    moveLeaf("a3");
    expect(scroller.scrollTop).toBe(2000);
    expect(screen.getByText("Reply a3")).toBeInTheDocument();
  });
});

describe("ConversationScreen width", () => {
  afterEach(() => vi.unstubAllGlobals());

  const CAP = ["mx-auto", "w-full", "max-w-[46rem]", "px-4", "lg:px-6"];
  const expectCapped = () => {
    for (const id of ["transcript-column", "composer-column"]) {
      expect(screen.getByTestId(id)).toHaveClass(...CAP);
      expect(screen.getByTestId(id).className).not.toMatch(/lg:px-32/);
    }
  };

  it("caps the transcript column and the floating composer dock on phone", async () => {
    stubMatchMedia(() => false);
    await renderWithStore(<ConversationScreen />, hydratedStore());
    expect(screen.getByTestId("transcript-column")).toHaveClass(...CAP);
    expect(screen.getByTestId("composer-column")).toHaveClass(
      "absolute",
      "mx-auto",
      "max-w-[46rem]",
      "px-4",
    );
  });

  it("caps them on desktop with the review pane closed and open", async () => {
    stubMatchMedia((query) => query === DESKTOP_QUERY);
    stubFetch((call) =>
      call.url === "/api/agents/a1/git/diff" ? [200, { oldRev: "abc1234", files: [] }] : undefined,
    );
    await renderWithStore(<ConversationScreen />, hydratedStore());
    expectCapped();
    // Under Window Controls Overlay the header reaches the window's edge, then clears the pane.
    const column = screen.getByRole("banner").parentElement;
    expect(column?.className).not.toMatch(/--titlebar-right/);
    expect(column?.parentElement?.className).not.toMatch(/--titlebar-right/);
    expect(document.querySelector('[data-testid="review-rail"], [data-rail-tab]')).toBeNull();
    await userEvent.setup().click(screen.getByRole("button", { name: "Toggle side pane" }));
    expect(await screen.findByRole("complementary", { name: "Review" })).toBeInTheDocument();
    expectCapped();
    expect(column).toHaveClass(
      "[--titlebar-right:calc(100vw-var(--titlebar-left,0px)-var(--conversation-width))]",
    );
  });
});

describe("ConversationScreen empty state", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("centres the composer on desktop until a message is sent, sliding it down", async () => {
    stubMatchMedia((query) => query === DESKTOP_QUERY);
    const store = hydratedStore();
    await renderWithStore(<ConversationScreen />, store);
    const spacer = screen.getByTestId("composer-spacer");
    expect(spacer).toHaveClass("grow");
    expect(spacer.className).not.toMatch(/transition/);
    act(() =>
      store.setState((s) => ({
        live: { ...s.live, pendingUser: { role: "user", content: "hi", timestamp: 0 } },
      })),
    );
    expect(spacer).toHaveClass("grow-0", "transition-[flex-grow]");
  });

  it("keeps the composer at the bottom on phone", async () => {
    stubMatchMedia(() => false);
    await renderWithStore(<ConversationScreen />, hydratedStore());
    expect(screen.queryByTestId("composer-spacer")).toBeNull();
  });
});

describe("ConversationScreen file drop", () => {
  afterEach(() => vi.unstubAllGlobals());

  // A model that takes images.
  const state = {
    model: { id: "m", name: "m", provider: "p", reasoning: false, input: ["text", "image"] },
    thinkingLevel: "off",
  } as RpcSessionState;
  const files = () => [
    new File(["# Notes"], "notes.md"),
    new File([new Uint8Array([137, 80, 78, 71])], "shot.png", { type: "image/png" }),
  ];
  // jsdom has no DataTransfer.
  const transfer = (types = ["Files"]) => ({ files: files(), types, dropEffect: "none" });
  const zone = () => screen.getByTestId("conversation-column");
  const overlay = () => screen.queryByText("Drop files to attach");
  const attached = () => useDrafts.getState().drafts.a1?.attachments ?? [];

  const render = async (status: "ready" | "starting" = "ready") => {
    stubFetch();
    // jsdom can't decode images: report a small bitmap.
    vi.stubGlobal(
      "createImageBitmap",
      vi.fn(async () => ({ width: 640, height: 480, close() {} })),
    );
    await renderWithStore(
      <ConversationScreen />,
      hydratedStore({ agent: makeAgent({ status }), state }),
    );
  };

  it("attaches files dropped on the conversation, with an overlay while they're dragged", async () => {
    await render();
    const dataTransfer = transfer();
    const transcript = screen.getByTestId("transcript-column");
    fireEvent.dragEnter(zone(), { dataTransfer });
    expect(overlay()).toBeInTheDocument();
    // Moving onto a child: it's entered before the zone is left.
    fireEvent.dragEnter(transcript, { dataTransfer });
    fireEvent.dragLeave(zone(), { dataTransfer });
    expect(overlay()).toBeInTheDocument();
    expect(fireEvent.dragOver(transcript, { dataTransfer })).toBe(false);
    expect(dataTransfer.dropEffect).toBe("copy");
    expect(fireEvent.drop(transcript, { dataTransfer })).toBe(false);
    expect(overlay()).toBeNull();
    await waitFor(() => expect(attached().map((a) => a.name)).toEqual(["notes.md", "shot.png"]));
    const list = screen.getByRole("list", { name: "Attachments" });
    expect(within(list).getByRole("img", { name: "shot.png" })).toBeInTheDocument();
  });

  it("hides the overlay when the drag leaves", async () => {
    await render();
    const dataTransfer = transfer();
    fireEvent.dragEnter(zone(), { dataTransfer });
    fireEvent.dragLeave(zone(), { dataTransfer });
    expect(overlay()).toBeNull();
  });

  it("ignores drags that carry no files", async () => {
    await render();
    const dataTransfer = transfer(["text/plain"]);
    fireEvent.dragEnter(zone(), { dataTransfer });
    expect(overlay()).toBeNull();
    expect(fireEvent.dragOver(zone(), { dataTransfer })).toBe(true);
    expect(fireEvent.drop(zone(), { dataTransfer })).toBe(true);
    expect(attached()).toEqual([]);
  });

  it("refuses files until the composer takes input", async () => {
    await render("starting");
    const dataTransfer = transfer();
    fireEvent.dragEnter(zone(), { dataTransfer });
    expect(overlay()).toBeNull();
    expect(fireEvent.dragOver(zone(), { dataTransfer })).toBe(false);
    expect(dataTransfer.dropEffect).toBe("none");
    expect(fireEvent.drop(zone(), { dataTransfer })).toBe(false);
    await act(async () => {});
    expect(attached()).toEqual([]);
  });
});

/**
 * Where sequential focus navigation goes from `from`, as a browser does it: the next (or
 * previous) focusable element in document order, skipping inert subtrees (jsdom and user-event
 * don't) and Radix's focus guards.
 */
function tabStop(from: Element, shift = false): Element | undefined {
  const stops = [
    ...document.querySelectorAll("a[href], button, input, select, textarea, [tabindex]"),
  ].filter(
    (el) =>
      el === from ||
      (el instanceof HTMLElement &&
        el.tabIndex >= 0 &&
        !el.matches(":disabled, [data-radix-focus-guard]") &&
        !el.closest("[inert]")),
  );
  return stops[stops.indexOf(from) + (shift ? -1 : 1)];
}

describe("ConversationScreen desktop scoped sheets", () => {
  // Stand-ins for the sidebar, before the conversation in document order, and for what follows.
  let before: HTMLButtonElement;
  let after: HTMLButtonElement;
  const render = async (store: ReturnType<typeof hydratedStore>) => {
    stubMatchMedia((query) => query === DESKTOP_QUERY);
    await renderWithStore(<ConversationScreen />, store);
    before = document.createElement("button");
    before.textContent = "Before";
    document.body.prepend(before);
    after = document.createElement("button");
    after.textContent = "After";
    document.body.append(after);
  };
  afterEach(() => {
    before.remove();
    after.remove();
    vi.unstubAllGlobals();
  });

  /** The first and last focusable elements of `sheet`. */
  const edges = (sheet: HTMLElement) => {
    const inside = [...sheet.querySelectorAll<HTMLElement>("button, input, textarea")];
    return [inside[0] as HTMLElement, inside.at(-1) as HTMLElement] as const;
  };

  it("dialog: the covered column is inert; Escape outside the sheet doesn't answer", async () => {
    const { calls } = stubFetch(() => [204, null]);
    const uiBodies = () =>
      calls.filter((c) => c.url === "/api/agents/a1/ui-responses").map((c) => c.body);
    const store = hydratedStore({
      live: {
        ...initialLiveState(),
        dialogs: [
          {
            request: {
              type: "extension_ui_request",
              id: "d1",
              method: "confirm",
              title: "T",
              message: "m",
            },
            receivedAt: Date.now(),
          },
        ],
      },
    });
    await render(store);
    const sheet = await screen.findByTestId("dialog-confirm");
    const composer = screen.getByRole("textbox", { name: "Message" });
    for (const covered of [
      composer,
      screen.getByTestId("transcript-column"),
      screen.getByTestId("composer-column"),
      document.querySelector("header"),
    ]) {
      expect(covered?.closest("[inert]")).not.toBeNull();
    }
    expect(sheet.closest("[inert]")).toBeNull();

    // Focus leaving the sheet skips the covered controls, either way.
    const [first, last] = edges(sheet);
    expect(tabStop(last)).toBe(after);
    expect(tabStop(first, true)).toBe(before);

    // Escape where focus can't be in a browser (the inert composer), or outside, isn't for it.
    const user = userEvent.setup();
    composer.focus();
    await user.keyboard("{Escape}");
    before.focus();
    await user.keyboard("{Escape}");
    expect(screen.getByTestId("dialog-confirm")).toBeInTheDocument();
    expect(uiBodies()).toEqual([]);

    // Escape in the sheet cancels; the column is live again.
    first.focus();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(uiBodies()).toEqual([{ id: "d1", cancelled: true }]));
    await waitFor(() => expect(screen.queryByTestId("dialog-confirm")).toBeNull());
    expect(composer.closest("[inert]")).toBeNull();
  });

  it("trust sheet: the covered column is inert and focus leaving the sheet skips it", async () => {
    stubFetch(() => [204, null]);
    const store = hydratedStore({ agent: makeAgent({ status: "awaiting_trust" }) });
    await render(store);
    const sheet = await screen.findByTestId("trust-sheet");
    expect(screen.getByTestId("composer-column")).toHaveAttribute("inert");
    const [first, last] = edges(sheet);
    expect(tabStop(last)).toBe(after);
    expect(tabStop(first, true)).toBe(before);
    act(() =>
      store.getState().apply({ type: "agent_status", agent: makeAgent({ status: "ready" }) }, 1),
    );
    await waitFor(() => expect(screen.queryByTestId("trust-sheet")).toBeNull());
    expect(screen.getByTestId("composer-column")).not.toHaveAttribute("inert");
  });
});
