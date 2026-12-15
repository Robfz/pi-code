import type { OpenPrBody } from "@pi-code/protocol";
import { Hono } from "hono";
import { validator } from "hono/validator";
import type { AgentManager } from "../agents/agent-manager.ts";
import { ApiError } from "../errors.ts";
import type { PrService } from "../pr/pr-service.ts";

/** A PR number: a positive integer, as `#<number>` names it. */
function isPrNumber(value: unknown): value is number {
  return Number.isSafeInteger(value) && (value as number) > 0;
}

function parseOpenBody(value: unknown): OpenPrBody {
  if (typeof value === "object" && value !== null && !Array.isArray(value)) {
    const { number } = value as Record<string, unknown>;
    if (Object.keys(value).every((key) => key === "number") && isPrNumber(number)) {
      return { number };
    }
  }
  throw new ApiError("invalid_body", "expected { number: positive integer }");
}

/** The `:number` path parameter. Throws `invalid_body`. */
export function prNumberParam(raw: string): number {
  const number = /^[1-9][0-9]*$/.test(raw) ? Number(raw) : Number.NaN;
  if (!isPrNumber(number)) throw new ApiError("invalid_body", `not a PR number: ${raw}`);
  return number;
}

/**
 * PR review's routes (design/10-pr-review.md), mounted at `/api/agents`: the PRs open in the
 * agent's conversation. Chained so the route types reach `AppType`.
 */
export function prRoutes(manager: AgentManager, service: PrService) {
  return new Hono()
    .post(
      "/:id/prs",
      validator("json", (value) => parseOpenBody(value)),
      async (c) => {
        const agent = manager.require(c.req.param("id"));
        return c.json({ pr: await service.openPr(agent, c.req.valid("json").number) }, 200);
      },
    )
    .post("/:id/prs/poll", async (c) => {
      await service.poll(manager.require(c.req.param("id")));
      return c.body(null, 204);
    })
    .post("/:id/prs/:number/refresh", async (c) => {
      const agent = manager.require(c.req.param("id"));
      const number = prNumberParam(c.req.param("number"));
      return c.json({ pr: await service.refreshPr(agent, number) }, 200);
    })
    .delete("/:id/prs/:number", async (c) => {
      const agent = manager.require(c.req.param("id"));
      await service.closePr(agent, prNumberParam(c.req.param("number")));
      return c.body(null, 204);
    });
}
