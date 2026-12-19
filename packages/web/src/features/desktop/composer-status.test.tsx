import {
  initialLiveState,
  type LiveState,
  type RpcSessionState,
  type SessionStats,
} from "@pi-code/protocol";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ConversationScreen } from "@/features/conversation/conversation-screen";
import { useConversationUi } from "@/features/conversation/conversation-ui";
import { DESKTOP_QUERY } from "@/lib/use-media-query";
import { stubMatchMedia } from "@/test/dom-stubs";
import { hydratedStore, renderWithStore, stubFetch } from "@/test/render";

type Model = NonNullable<RpcSessionState["model"]>;

const model = {
  id: "claude-sonnet-4-5",
  name: "Claude Sonnet 4.5",
  api: "anthropic-messages",
  provider: "anthropic",
  baseUrl: "",
  reasoning: true,
  input: ["text", "image"],
  cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
  contextWindow: 200_000,
  maxTokens: 8192,
} as Model;

function state(patch: Partial<RpcSessionState> = {}): RpcSessionState {
  return {
    model,
    thinkingLevel: "medium",
    isStreaming: false,
    isCompacting: false,
    steeringMode: "all",
    followUpMode: "all",
    sessionId: "s1",
    sessionName: "Refactor auth",
    autoCompactionEnabled: true,
    messageCount: 4,
    pendingMessageCount: 0,
    ...patch,
  };
}

function stats(patch: Partial<SessionStats> = {}): SessionStats {
  return {
    sessionFile: "/home/me/.pi/sessions/s1.jsonl",
    sessionId: "s1",
    userMessages: 2,
    assistantMessages: 3,
    toolCalls: 5,
    toolResults: 5,
    totalMessages: 10,
    tokens: { input: 12_000, output: 3_400, cacheRead: 50_000, cacheWrite: 1_000, total: 66_400 },
    cost: 0.4567,
    contextUsage: { tokens: 90_000, contextWindow: 200_000, percent: 45 },
    ...patch,
  };
}

const status = () => screen.getByTestId("composer-status");

beforeEach(() => {
  stubMatchMedia((query) => query === DESKTOP_QUERY);
  useConversationUi.getState().reset();
});

afterEach(() => vi.unstubAllGlobals());

describe("desktop composer status", () => {
  it("sits in the composer card after Attach, before the model chip, with context and cost", async () => {
    stubFetch();
    await renderWithStore(
      <ConversationScreen />,
      hydratedStore({ state: state(), stats: stats(), gitStatus: { branch: "main", dirty: true } }),
    );
    const composer = screen.getByTestId("composer");
    const order = within(composer)
      .getAllByRole("button")
      .map((b) => b.getAttribute("aria-label") ?? b.textContent);
    expect(order.slice(0, 3)).toEqual([
      "Attach file",
      "Session stats: 45% context, cost $0.457",
      "Claude Sonnet 4.5 · Medium",
    ]);
    expect(status()).toHaveTextContent("45% context·$0.457");
    expect(within(status()).getByTestId("context-bar").firstElementChild).toHaveStyle({
      width: "45%",
    });
    // It keeps its width; the model chip truncates first.
    expect(status().parentElement).toHaveClass("flex-[1_0_auto]");
    // No status line under the composer; the branch is the header's.
    expect(screen.queryByTestId("status-bar")).toBeNull();
    expect(composer).not.toHaveTextContent("main");
  });

  it("opens the stats sheet", async () => {
    stubFetch();
    await renderWithStore(
      <ConversationScreen />,
      hydratedStore({ state: state(), stats: stats() }),
    );
    await userEvent.setup().click(status());
    expect(useConversationUi.getState().sheet).toEqual({ agentId: "a1", kind: "stats" });
  });

  it("stays visible while the run is active", async () => {
    stubFetch();
    const live = initialLiveState();
    await renderWithStore(
      <ConversationScreen />,
      hydratedStore({
        state: state(),
        stats: stats(),
        live: { ...live, run: { ...live.run, active: true, startedAt: 0 } },
      }),
    );
    expect(screen.getByRole("button", { name: "Stop" })).toBeInTheDocument();
    expect(status()).toBeVisible();
  });

  it("shows subagent spend next to the cost once a subagent call exists", async () => {
    stubFetch();
    const live: LiveState = {
      ...initialLiveState(),
      tools: {
        t1: {
          toolName: "spawn",
          args: {},
          status: "running",
          partialResult: { details: { mode: "single", results: [{ usage: { cost: 0.12 } }] } },
        },
      },
    };
    await renderWithStore(
      <ConversationScreen />,
      hydratedStore({ state: state(), stats: stats(), live }),
    );
    expect(status()).toHaveTextContent("$0.457 (sa $0.120)");
    expect(status()).toHaveAccessibleName(
      "Session stats: 45% context, cost $0.457, subagents $0.120",
    );
  });

  it("is null-safe before stats arrive and while the context is unknown", async () => {
    stubFetch();
    await renderWithStore(<ConversationScreen />, hydratedStore());
    expect(status()).toHaveTextContent(/^Context \?$/);
    expect(within(status()).queryByTestId("context-bar")).toBeNull();
  });

  it.each([
    [45, "bg-muted-foreground"],
    [85, "bg-status-error"],
  ])("fills the context meter at %i%% with %s, never amber", async (percent, tone) => {
    stubFetch();
    await renderWithStore(
      <ConversationScreen />,
      hydratedStore({
        state: state(),
        stats: stats({ contextUsage: { tokens: 0, contextWindow: 200_000, percent } }),
      }),
    );
    const fill = within(status()).getByTestId("context-bar").firstElementChild;
    expect(fill).toHaveClass(tone);
    expect(fill).not.toHaveClass("bg-status-input");
  });

  it("shows the extension status chips in a row above the composer", async () => {
    stubFetch();
    const live: LiveState = { ...initialLiveState(), statuses: { mcp: "MCP: 2 servers" } };
    await renderWithStore(<ConversationScreen />, hydratedStore({ live }));
    const chips = screen.getByTestId("status-chips");
    expect(chips).toHaveTextContent("MCP: 2 servers");
    expect(
      chips.compareDocumentPosition(screen.getByTestId("composer")) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
  });
});
