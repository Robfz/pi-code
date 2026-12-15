import { formatFileBlock, initialLiveState, type LiveState } from "@pi-code/protocol";
import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { toast } from "sonner";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useReviewStore } from "@/features/review/review-state";
import { DESKTOP_QUERY } from "@/lib/use-media-query";
import { useDrafts } from "@/store/drafts";
import { stubMatchMedia } from "@/test/dom-stubs";
import { formatPrBlock, makeAgent, makePr } from "@/test/fixtures";
import { hydratedStore, renderWithStore, stubFetch } from "@/test/render";
import { Composer } from "./composer";
import { QueueDisplay } from "./queue-display";

vi.mock("sonner", async (importOriginal) => {
  const actual = await importOriginal<typeof import("sonner")>();
  return { ...actual, toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn() }) };
});

function live(patch: Partial<LiveState>): LiveState {
  return { ...initialLiveState(), ...patch };
}

const rpcBodies = (calls: { url: string; body: unknown }[]) =>
  calls.filter((c) => c.url === "/api/agents/a1/rpc").map((c) => c.body);

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("Composer", () => {
  it("has a round Attach file button and a Send button enabled by a draft", async () => {
    stubFetch();
    await renderWithStore(<Composer />, hydratedStore());
    expect(screen.getByRole("button", { name: "Attach file" })).toHaveClass("rounded-full");
    expect(screen.getByTitle("Model and thinking")).toBeInTheDocument();
    const send = screen.getByRole("button", { name: "Send" });
    expect(send).toHaveClass("rounded-full", "disabled:bg-chip");
    expect(send).toBeDisabled();
    await userEvent.setup().type(screen.getByRole("textbox", { name: "Message" }), "hi");
    expect(send).toBeEnabled();
    expect(screen.queryByRole("button", { name: "Stop" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Queue" })).toBeNull();
  });

  it("sends a prompt when idle and clears the text", async () => {
    const { calls } = stubFetch(() => [200, { data: undefined }]);
    await renderWithStore(<Composer />, hydratedStore());
    const user = userEvent.setup();
    const box = screen.getByRole("textbox", { name: "Message" });
    expect(screen.getByRole("button", { name: "Send" })).toBeDisabled();
    await user.type(box, "hello pi");
    await user.click(screen.getByRole("button", { name: "Send" }));
    await waitFor(() =>
      expect(rpcBodies(calls)).toEqual([{ type: "prompt", message: "hello pi" }]),
    );
    expect(box).toHaveValue("");
  });

  it("calls onSubmit on a non-empty submit only", async () => {
    stubFetch(() => [200, { data: undefined }]);
    const onSubmit = vi.fn();
    await renderWithStore(<Composer onSubmit={onSubmit} />, hydratedStore());
    const user = userEvent.setup();
    const box = screen.getByRole("textbox", { name: "Message" });
    await user.type(box, "   {Enter}");
    expect(onSubmit).not.toHaveBeenCalled();
    await user.type(box, "hi{Enter}");
    expect(onSubmit).toHaveBeenCalledTimes(1);
  });

  it("Enter sends on desktop, Shift+Enter inserts a newline", async () => {
    const { calls } = stubFetch();
    await renderWithStore(<Composer />, hydratedStore());
    const user = userEvent.setup();
    const box = screen.getByRole("textbox", { name: "Message" });
    await user.type(box, "line 1{Shift>}{Enter}{/Shift}line 2");
    expect(box).toHaveValue("line 1\nline 2");
    await user.keyboard("{Enter}");
    await waitFor(() =>
      expect(rpcBodies(calls)).toEqual([{ type: "prompt", message: "line 1\nline 2" }]),
    );
  });

  it("Enter inserts a newline on touch devices", async () => {
    const { calls } = stubFetch();
    vi.stubGlobal("matchMedia", (query: string) => ({ matches: query === "(pointer: coarse)" }));
    await renderWithStore(<Composer />, hydratedStore());
    const user = userEvent.setup();
    const box = screen.getByRole("textbox", { name: "Message" });
    await user.type(box, "a{Enter}b");
    expect(box).toHaveValue("a\nb");
    expect(rpcBodies(calls)).toEqual([]);
  });

  it("restores the text when sending fails", async () => {
    stubFetch(() => [409, { error: { code: "agent_exited", message: "agent exited" } }]);
    await renderWithStore(<Composer />, hydratedStore());
    const user = userEvent.setup();
    const box = screen.getByRole("textbox", { name: "Message" });
    await user.type(box, "keep me{Enter}");
    await waitFor(() => expect(box).toHaveValue("keep me"));
  });

  it("is disabled until pi is ready", async () => {
    await renderWithStore(
      <Composer />,
      hydratedStore({ agent: makeAgent({ status: "starting" }) }),
    );
    expect(screen.getByRole("textbox", { name: "Message" })).toBeDisabled();
  });

  describe("while running", () => {
    const running = () => hydratedStore({ live: live({ run: { active: true } }) });

    it("shows Stop alone with an empty draft", async () => {
      stubFetch();
      await renderWithStore(<Composer />, running());
      expect(screen.getByRole("button", { name: "Stop" })).toBeEnabled();
      expect(screen.queryByRole("button", { name: "Queue" })).toBeNull();
      expect(screen.queryByRole("button", { name: "Steer" })).toBeNull();
      expect(screen.queryByRole("button", { name: "Send" })).toBeNull();
    });

    it("shows Queue, Stop and Steer, in that order, once the draft has text", async () => {
      stubFetch();
      await renderWithStore(<Composer />, running());
      await userEvent.setup().type(screen.getByRole("textbox", { name: "Message" }), "x");
      const queue = screen.getByRole("button", { name: "Queue" });
      const stop = screen.getByRole("button", { name: "Stop" });
      const steer = screen.getByRole("button", { name: "Steer" });
      expect(queue.compareDocumentPosition(stop) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      expect(stop.compareDocumentPosition(steer) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    });

    it("shows Queue and Steer for an attachment alone and sends it with each", async () => {
      const { calls } = stubFetch();
      await renderWithStore(<Composer />, running());
      const attach = () =>
        act(() =>
          useDrafts
            .getState()
            .setAttachments("a1", [{ key: "f1", name: "a.txt", kind: "text", text: "A" }]),
        );
      attach();
      const user = userEvent.setup();
      await user.click(screen.getByRole("button", { name: "Queue" }));
      await waitFor(() => expect(screen.queryByRole("button", { name: "Queue" })).toBeNull());
      attach();
      await user.click(screen.getByRole("button", { name: "Steer" }));
      await waitFor(() =>
        expect(rpcBodies(calls)).toEqual([
          {
            type: "prompt",
            message: formatFileBlock({ name: "a.txt", text: "A" }),
            streamingBehavior: "followUp",
          },
          {
            type: "prompt",
            message: formatFileBlock({ name: "a.txt", text: "A" }),
            streamingBehavior: "steer",
          },
        ]),
      );
    });

    it("steers and queues with streamingBehavior", async () => {
      const { calls } = stubFetch();
      await renderWithStore(<Composer />, running());
      const user = userEvent.setup();
      const box = screen.getByRole("textbox", { name: "Message" });
      expect(screen.queryByRole("button", { name: "Send" })).toBeNull();

      await user.type(box, "go left");
      await user.click(screen.getByRole("button", { name: "Steer" }));
      await user.type(box, "then this");
      await user.click(screen.getByRole("button", { name: "Queue" }));
      await user.type(box, "enter steers{Enter}");
      await user.type(box, "alt queues{Alt>}{Enter}{/Alt}");
      await waitFor(() =>
        expect(rpcBodies(calls)).toEqual([
          { type: "prompt", message: "go left", streamingBehavior: "steer" },
          { type: "prompt", message: "then this", streamingBehavior: "followUp" },
          { type: "prompt", message: "enter steers", streamingBehavior: "steer" },
          { type: "prompt", message: "alt queues", streamingBehavior: "followUp" },
        ]),
      );
    });

    it("Stop aborts", async () => {
      const { calls } = stubFetch();
      await renderWithStore(<Composer />, running());
      await userEvent.setup().click(screen.getByRole("button", { name: "Stop" }));
      await waitFor(() => expect(rpcBodies(calls)).toEqual([{ type: "abort" }]));
      expect(screen.queryByRole("button", { name: /Stop & edit/ })).toBeNull();
    });

    it("Stop & edit, at the end of the queue display, clears the queue, aborts, and restores the queued texts", async () => {
      const { calls } = stubFetch((call) => {
        const body = call.body as { type?: string } | undefined;
        if (body?.type === "clear_queue") {
          return [200, { data: { steering: ["steer me"], followUp: ["later"] } }];
        }
        return undefined;
      });
      const store = hydratedStore({
        live: live({
          run: { active: true },
          queue: { steering: ["steer me"], followUp: ["later"] },
        }),
      });
      await renderWithStore(
        <>
          <QueueDisplay />
          <Composer />
        </>,
        store,
      );
      expect(screen.getByTestId("queue")).toHaveTextContent("Steersteer me");
      expect(screen.getByTestId("queue")).toHaveTextContent("Queuedlater");
      const user = userEvent.setup();
      const box = screen.getByRole("textbox", { name: "Message" });
      await user.type(box, "draft");
      const stopAndEdit = screen.getByRole("button", { name: /Stop & edit/ });
      expect(screen.getByTestId("queue").nextElementSibling).toBe(stopAndEdit);
      await user.click(stopAndEdit);
      await waitFor(() =>
        expect(rpcBodies(calls)).toEqual([{ type: "clear_queue" }, { type: "abort" }]),
      );
      expect(box).toHaveValue("steer me\n\nlater\n\ndraft");
    });

    it("shows a queued PR prompt by its label, not its block", async () => {
      const block = formatPrBlock({
        number: 12,
        title: "Speed up",
        state: "open",
        url: "u",
        update: false,
        text: "Pull request o/r#12",
      });
      await renderWithStore(
        <QueueDisplay />,
        hydratedStore({
          live: live({
            run: { active: true },
            queue: { steering: [`${block}Give me an overview`], followUp: [] },
          }),
        }),
      );
      expect(screen.getByTestId("queue")).toHaveTextContent("Steer#12 Speed up");
      expect(screen.getByTestId("queue")).not.toHaveTextContent("<pr");
    });
  });

  describe("sending a message naming PRs", () => {
    beforeEach(() => {
      vi.mocked(toast.error).mockClear();
    });

    /**
     * The composer of a desktop (or phone) conversation whose sends succeed (unless `sendStatus`
     * says otherwise); opening PR 999 fails as not a PR, 998 with a `gh` failure, 997 with a
     * network error, any other number opens, PR `held` only once `release` is called.
     */
    async function renderSending({ desktop = true, sendStatus = 200, held = 0 } = {}) {
      stubMatchMedia((query) => desktop && query === DESKTOP_QUERY);
      let release = () => {};
      const released = new Promise<void>((resolve) => {
        release = resolve;
      });
      const { calls } = stubFetch(async (call) => {
        if (call.url === "/api/agents/a1/rpc") {
          return sendStatus === 200
            ? [200, { data: undefined }]
            : [sendStatus, { error: { code: "agent_exited", message: "pi has exited" } }];
        }
        if (call.url === "/api/agents/a1/prs") {
          const { number } = call.body as { number: number };
          if (number === held) await released;
          if (number === 997) throw new TypeError("Failed to fetch");
          if (number === 998) return [502, { error: { code: "gh_failed", message: "gh failed" } }];
          return number === 999
            ? [404, { error: { code: "pr_not_found", message: "no such pull request" } }]
            : [200, { pr: makePr({ number }) }];
        }
        return undefined;
      });
      const store = hydratedStore({ agent: makeAgent({ sessionFile: "/s/one.jsonl" }) });
      await renderWithStore(<Composer />, store);
      const box = screen.getByRole("textbox", { name: "Message" });
      return {
        box,
        calls,
        store,
        release,
        /** The `/rpc` calls but the slash menu's `get_commands`. */
        sent: () =>
          rpcBodies(calls).filter((body) => (body as { type: string }).type !== "get_commands"),
        /** The PR numbers opened, in order. */
        opens: () =>
          calls
            .filter((call) => call.url === "/api/agents/a1/prs")
            .map((call) => (call.body as { number: number }).number),
        review: () => useReviewStore.getState().reviews.a1,
        /** The PRs marked as being opened. */
        opening: () => useReviewStore.getState().opening.a1 ?? [],
      };
    }

    it("sends the text as typed, then opens each PR once, in order, and the pane on the last", async () => {
      const { box, calls, opens, review } = await renderSending();
      await userEvent.setup().type(box, "Compare #7 with #12, then #7{Enter}");
      await waitFor(() => expect(review()).toMatchObject({ paneOpen: true, tab: "pr:12" }));
      expect(box).toHaveValue("");
      expect(rpcBodies(calls)).toEqual([
        { type: "prompt", message: "Compare #7 with #12, then #7" },
      ]);
      expect(opens()).toEqual([7, 12]);
      // The send comes first.
      expect(calls.findIndex((call) => call.url === "/api/agents/a1/rpc")).toBeLessThan(
        calls.findIndex((call) => call.url === "/api/agents/a1/prs"),
      );
    });

    it("opens the pane on the last PR's tab at once, each PR loading until it opens", async () => {
      const { box, opens, review, opening, release } = await renderSending({ held: 7 });
      await userEvent.setup().type(box, "Compare #7 with #12{Enter}");
      await waitFor(() => expect(opens()).toEqual([7]));
      expect(review()).toMatchObject({ paneOpen: true, tab: "pr:12" });
      expect(opening()).toEqual([7, 12]);
      release();
      await waitFor(() => expect(opening()).toEqual([]));
      expect(opens()).toEqual([7, 12]);
      expect(review()).toMatchObject({ paneOpen: true, tab: "pr:12" });
    });

    it("reads only the typed text: not attached files, nor a /skill: command's name", async () => {
      const { box, sent, opens, review } = await renderSending();
      act(() =>
        useDrafts
          .getState()
          .setAttachments("a1", [{ key: "f1", name: "notes.md", kind: "text", text: "See #3" }]),
      );
      await userEvent.setup().type(box, "/skill:fix#4 check #7{Enter}");
      await waitFor(() => expect(review()).toMatchObject({ paneOpen: true, tab: "pr:7" }));
      expect(sent()).toEqual([
        {
          type: "prompt",
          message: `/skill:fix#4 ${formatFileBlock({ name: "notes.md", text: "See #3" })}check #7`,
        },
      ]);
      expect(opens()).toEqual([7]);
    });

    it("opens the PRs of an extension or template command", async () => {
      const { box, sent, opens, review } = await renderSending();
      await userEvent.setup().type(box, "/commit #7{Enter}");
      await waitFor(() => expect(review()).toMatchObject({ paneOpen: true, tab: "pr:7" }));
      expect(sent()).toEqual([{ type: "prompt", message: "/commit #7" }]);
      expect(opens()).toEqual([7]);
    });

    it("skips a number that isn't a PR silently, focusing the last PR that opened", async () => {
      const { box, opens, review } = await renderSending();
      await userEvent.setup().type(box, "#7, #999 and #8{Enter}");
      await waitFor(() => expect(review()).toMatchObject({ paneOpen: true, tab: "pr:8" }));
      expect(opens()).toEqual([7, 999, 8]);
      expect(toast.error).not.toHaveBeenCalled();
      expect(box).toHaveValue("");
    });

    it.each([
      ["a gh failure", 998],
      ["a network error", 997],
    ])("ends the opens silently at %s, focusing the last PR that opened", async (_, failing) => {
      const { box, opens, review, opening } = await renderSending();
      await userEvent.setup().type(box, `#7, #${failing} and #8{Enter}`);
      await waitFor(() => expect(review()).toMatchObject({ paneOpen: true, tab: "pr:7" }));
      await act(async () => {});
      expect(opens()).toEqual([7, failing]);
      expect(opening()).toEqual([]);
      expect(toast.error).not.toHaveBeenCalled();
    });

    it("stops opening once the agent moves to another session", async () => {
      const { box, store, opens, review, opening, release } = await renderSending({ held: 2 });
      await userEvent.setup().type(box, "Compare #1 #2 #3{Enter}");
      await waitFor(() => expect(opens()).toEqual([1, 2]));
      act(() => store.setState({ agent: makeAgent({ sessionFile: "/s/two.jsonl" }) }));
      release();
      await waitFor(() => expect(opening()).toEqual([]));
      expect(opens()).toEqual([1, 2]);
      // Left on the last PR's tab, which shows Changes once the PR isn't opening.
      expect(review()).toMatchObject({ paneOpen: true, tab: "pr:3" });
    });

    it("opens nothing for a message without PRs, a built-in command or a bash command", async () => {
      const { box, sent, opens, review } = await renderSending();
      const user = userEvent.setup();
      await user.type(box, "no refs here{Enter}");
      await user.type(box, "!echo #7{Enter}");
      await user.type(box, "/name #7{Enter}");
      await waitFor(() =>
        expect(sent()).toEqual([
          { type: "prompt", message: "no refs here" },
          { type: "bash", command: "echo #7" },
          { type: "set_session_name", name: "#7" },
        ]),
      );
      await act(async () => {});
      expect(opens()).toEqual([]);
      expect(review()).toBeUndefined();
    });

    it("opens the tabs on phones without moving to them", async () => {
      const { box, opens, review, opening, release } = await renderSending({
        desktop: false,
        held: 7,
      });
      await userEvent.setup().type(box, "Look at #7{Enter}");
      await waitFor(() => expect(opens()).toEqual([7]));
      expect(opening()).toEqual([7]);
      release();
      await waitFor(() => expect(opening()).toEqual([]));
      expect(review()).toBeUndefined();
    });

    it("opens nothing when the send fails", async () => {
      const { box, opens, review } = await renderSending({ sendStatus: 409 });
      await userEvent.setup().type(box, "Look at #7{Enter}");
      await waitFor(() => expect(box).toHaveValue("Look at #7"));
      expect(opens()).toEqual([]);
      expect(review()).toBeUndefined();
    });
  });

  it("applies set_editor_text requests that arrive after mount, not the one in the snapshot", async () => {
    const store = hydratedStore({ live: live({ editorText: { text: "old", nonce: 3 } }) });
    await renderWithStore(<Composer />, store);
    const box = screen.getByRole("textbox", { name: "Message" });
    expect(box).toHaveValue("");
    act(() => {
      store.getState().apply(
        {
          type: "ui_request",
          request: {
            type: "extension_ui_request",
            id: "e1",
            method: "set_editor_text",
            text: "from pi",
          },
          receivedAt: 1,
        },
        1,
      );
    });
    expect(box).toHaveValue("from pi");
  });
});
