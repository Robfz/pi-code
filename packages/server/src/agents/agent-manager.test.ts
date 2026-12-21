import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { AgentInfo, AgentStatus } from "@pi-code/protocol";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { createApp } from "../app.ts";
import { SessionCatalog } from "../catalog/sessions.ts";
import type { ErrorEnvelope } from "../errors.ts";
import { StreamHub } from "../live/stream-hub.ts";
import { PrService } from "../pr/pr-service.ts";
import { AGENTS_FILE, OpenAgentsStore, type StoredAgent } from "../store/open-agents.ts";
import { SidebarStateStore } from "../store/sidebar-state.ts";
import { git, makeLayoutRepo } from "../testing/layout-repo.ts";
import { fakePiCommand, isAlive } from "../testing/stub-process.ts";
import {
  AgentManager,
  type AgentManagerDeps,
  type AgentRecord,
  piCommand,
  type SpawnRequest,
} from "./agent-manager.ts";
import { runCommand } from "./commands.ts";
import type { AttentionTrigger } from "./pipeline.ts";

const MINI_PI = fileURLToPath(new URL("../testing/mini-pi.ts", import.meta.url));

const HOSTNAME = "mac.tail1234.ts.net";
const PORT = 4180;

let root: string;
let home: string;
let project: string;
let manager: AgentManager;
let records: Array<{ agentId: string; record: AgentRecord }>;
let app: ReturnType<typeof createApp>;

function makeManager(command: AgentManagerDeps["command"] = () => fakePiCommand("plain-answer")) {
  manager = new AgentManager({
    home,
    command,
    onRecord: (agent, record) => records.push({ agentId: agent.id, record }),
  });
  return manager;
}

beforeEach(() => {
  root = realpathSync(mkdtempSync(join(tmpdir(), "pi-code-mgr-")));
  home = join(root, "home");
  project = join(home, "project");
  mkdirSync(project, { recursive: true });
  records = [];
  makeManager();
  const catalog = new SessionCatalog({ agentDir: join(root, "agent") });
  const sidebar = new SidebarStateStore(join(root, "data"));
  const prService = new PrService({ dataDir: join(root, "data"), agents: () => manager });
  app = createApp({
    hostname: HOSTNAME,
    port: PORT,
    staticDir: root,
    manager,
    catalog,
    hub: new StreamHub({ manager, catalog, sidebar, prs: prService.store }),
    sidebar,
    prService,
    piVersion: async () => "test",
  });
});

afterEach(async () => {
  await manager.closeAll();
  rmSync(root, { recursive: true, force: true });
});

function waitForStatus(id: string, status: AgentStatus): Promise<AgentInfo> {
  const current = manager.get(id)?.info();
  if (current?.status === status) return Promise.resolve(current);
  return new Promise((resolve) => {
    const onAgent = (info: AgentInfo) => {
      if (info.id === id && info.status === status) {
        manager.off("agent", onAgent);
        resolve(info);
      }
    };
    manager.on("agent", onAgent);
  });
}

function api(method: string, path: string, body?: unknown) {
  return app.request(`http://${HOSTNAME}${path}`, {
    method,
    headers:
      method === "GET" ? {} : { origin: `https://${HOSTNAME}`, "content-type": "application/json" },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
  });
}

async function errorOf(res: Response): Promise<ErrorEnvelope["error"]> {
  return ((await res.json()) as ErrorEnvelope).error;
}

describe("AgentManager + /api/agents (fake pi)", () => {
  it("opens an agent, lists it, closes it, and the child process is gone", async () => {
    const res = await api("POST", "/api/agents", { cwd: project });
    expect(res.status).toBe(201);
    const { agent } = (await res.json()) as { agent: AgentInfo };
    expect(agent).toMatchObject({
      cwd: project,
      status: "starting",
      isStreaming: false,
      attention: "none",
    });
    expect(agent.id).toMatch(/^[A-Za-z0-9_-]+$/);
    expect(Number.isNaN(Date.parse(agent.startedAt))).toBe(false);

    const ready = await waitForStatus(agent.id, "ready");
    expect(typeof ready.sessionId).toBe("string");
    expect(ready.sessionFile).toMatch(/\.jsonl$/);

    const list = await api("GET", "/api/agents");
    expect(list.status).toBe(200);
    expect(((await list.json()) as { agents: AgentInfo[] }).agents).toEqual([ready]);

    const one = await api("GET", `/api/agents/${agent.id}`);
    expect(((await one.json()) as { agent: AgentInfo }).agent).toEqual(ready);

    const pid = manager.get(agent.id)?.host.pid as number;
    expect(isAlive(pid)).toBe(true);

    const del = await api("DELETE", `/api/agents/${agent.id}`);
    expect(del.status).toBe(204);
    expect(isAlive(pid)).toBe(false);
    expect(manager.list()).toEqual([]);

    const gone = await api("GET", `/api/agents/${agent.id}`);
    expect(gone.status).toBe(404);
    expect((await errorOf(gone)).code).toBe("agent_not_found");
    expect((await api("DELETE", `/api/agents/${agent.id}`)).status).toBe(404);

    // The pipeline seam saw the status transitions, in order (session fields are reported
    // while starting, too).
    const transitions = records
      .filter((r) => r.agentId === agent.id && r.record.kind === "status")
      .map((r) => {
        const { status, sessionFile } = (r.record as { agent: AgentInfo }).agent;
        return { status, sessionFile };
      });
    const { sessionFile } = ready;
    expect(transitions).toEqual([
      { status: "starting", sessionFile: undefined },
      { status: "starting", sessionFile },
      { status: "ready", sessionFile },
      { status: "exited", sessionFile },
    ]);
  });

  it("forwards pi records to the record handler", async () => {
    const agent = await manager.open({ cwd: project });
    await waitForStatus(agent.id, "ready");
    const settled = new Promise<void>((r) =>
      agent.host.on("event", (e) => e.type === "agent_settled" && r()),
    );
    await agent.host.send({ type: "prompt", message: "hi" });
    await settled;
    const kinds = records
      .filter((r) => r.record.kind !== "status")
      .map((r) =>
        r.record.kind === "event" ? r.record.event.type : `ui:${String(r.record.kind)}`,
      );
    expect(kinds[0]).toBe("ui:ui_request");
    expect(kinds.at(-1)).toBe("agent_settled");
  });

  it("rejects cwds outside $HOME", async () => {
    const outside = join(root, "elsewhere");
    mkdirSync(outside);
    const link = join(home, "escape");
    symlinkSync(outside, link);
    for (const cwd of [outside, link, root, "/", join(home, "..", "elsewhere")]) {
      const res = await api("POST", "/api/agents", { cwd });
      expect(res.status, cwd).toBe(400);
      expect((await errorOf(res)).code, cwd).toBe("outside_home");
    }
    expect(manager.list()).toEqual([]);
  });

  it("rejects missing, relative and non-directory cwds", async () => {
    for (const cwd of [join(home, "missing"), "project", ""]) {
      const res = await api("POST", "/api/agents", { cwd });
      expect(res.status, cwd).toBe(400);
      expect((await errorOf(res)).code, cwd).toBe("invalid_body");
    }
    expect((await api("POST", "/api/agents", { cwd: 42 })).status).toBe(400);
  });

  it("accepts $HOME itself", async () => {
    const agent = await manager.open({ cwd: home });
    expect(agent.cwd).toBe(home);
  });

  it("keeps a crashed agent listed as exited with its stderr tail", async () => {
    makeManager(() => ({
      bin: process.execPath,
      args: ["-e", "process.stderr.write('fatal: nope\\n', () => process.exit(2))"],
    }));
    const agent = await manager.open({ cwd: project });
    const exited = await waitForStatus(agent.id, "exited");
    expect(exited).toMatchObject({ status: "exited", exitCode: 2, stderrTail: ["fatal: nope"] });
    expect(manager.list()).toEqual([exited]);
    await manager.close(agent.id);
    expect(manager.list()).toEqual([]);
  });

  it("closeAll stops every agent, leaving them listed as exited without announcing them closed", async () => {
    const a = await manager.open({ cwd: project });
    const b = await manager.open({ cwd: home });
    const pids = [a.host.pid as number, b.host.pid as number];
    const closed: string[] = [];
    manager.on("closed", (id) => closed.push(id));
    await manager.closeAll();
    expect(pids.map(isAlive)).toEqual([false, false]);
    expect(manager.list().map((info) => [info.id, info.status])).toEqual([
      [a.id, "exited"],
      [b.id, "exited"],
    ]);
    expect(closed).toEqual([]);
  });
});

describe("container folders", () => {
  /** A session file in `$HOME` whose header cwd is `cwd`. */
  function writeSession(name: string, cwd: string): string {
    const file = join(home, `${name}.jsonl`);
    const header = { type: "session", version: 3, id: name, timestamp: new Date(0), cwd };
    writeFileSync(file, `${JSON.stringify(header)}\n`);
    return file;
  }

  it("refuses a new conversation in a container, naming its main checkout", async () => {
    const repos = [
      makeLayoutRepo(home, "a"),
      makeLayoutRepo(home, "b", { branches: ["master"], checkout: "master" }),
    ];
    for (const { repo, main } of repos) {
      const res = await api("POST", "/api/agents", { cwd: repo });
      expect(res.status, repo).toBe(400);
      expect(await errorOf(res), repo).toEqual({
        code: "container_folder",
        message: `${repo} is a repo's container folder; start conversations in its main checkout, ${main}`,
        main,
      });
    }
    expect(manager.list()).toEqual([]);
  });

  it("opens the main checkout, a linked worktree and a plain folder", async () => {
    const container = makeLayoutRepo(home, "a");
    const dotted = makeLayoutRepo(home, "d", { dotWorktrees: true });
    const linked = join(container.repo, "wt");
    git(container.main, "worktree", "add", "-q", "-b", "wt", linked);
    for (const cwd of [container.main, dotted.main, linked, project]) {
      expect((await manager.open({ cwd })).cwd).toBe(cwd);
    }
  });

  it("resumes and restarts a container's existing conversations", async () => {
    makeManager(() => ({ bin: process.execPath, args: ["-e", "process.exit(1)"] }));
    const { repo } = makeLayoutRepo(home, "a");
    const { agent, existing } = await manager.openSession(writeSession("legacy", repo));
    expect(existing).toBe(false);
    expect(agent.cwd).toBe(repo);
    await waitForStatus(agent.id, "exited");
    expect((await manager.restart(agent.id)).status).toBe("starting");
  });
});

describe("persistence", () => {
  let sessions: string;
  let spawned: SpawnRequest[];
  let store: OpenAgentsStore;

  /** A manager persisting to `<root>/data`, running mini-pi with its sessions in `$HOME`. */
  function makeStoredManager(deps: Partial<AgentManagerDeps> = {}): AgentManager {
    sessions = join(home, "sessions");
    mkdirSync(sessions, { recursive: true });
    spawned = [];
    store = new OpenAgentsStore(join(root, "data"));
    manager = new AgentManager({
      home,
      command: (req) => {
        spawned.push(req);
        return {
          bin: process.execPath,
          args: [MINI_PI, ...(req.sessionFile ? ["--session", req.sessionFile] : [])],
          env: { ...process.env, MINI_PI_SESSION_DIR: sessions },
        };
      },
      store,
      ...deps,
    });
    return manager;
  }

  const file = () => join(root, "data", AGENTS_FILE);

  async function stored(): Promise<StoredAgent[]> {
    await store.idle();
    return JSON.parse(readFileSync(file(), "utf8")) as StoredAgent[];
  }

  function writeStored(entries: unknown): void {
    mkdirSync(join(root, "data"), { recursive: true });
    writeFileSync(file(), typeof entries === "string" ? entries : JSON.stringify(entries));
  }

  function writeSession(name: string, cwd = project): string {
    const path = join(sessions, `${name}.jsonl`);
    const header = { type: "session", version: 3, id: name, timestamp: new Date(0), cwd };
    writeFileSync(path, `${JSON.stringify(header)}\n`);
    return path;
  }

  it("writes the registry when an agent opens, changes session file and closes", async () => {
    makeStoredManager();
    const a = await manager.open({ cwd: project });
    const fresh = await waitForStatus(a.id, "ready");
    const resumed = writeSession("resumed");
    const { agent: b } = await manager.openSession(resumed);
    await waitForStatus(b.id, "ready");
    expect(await stored()).toEqual([
      { id: a.id, cwd: project, sessionFile: fresh.sessionFile },
      { id: b.id, cwd: project, sessionFile: resumed },
    ]);

    await runCommand(a, { type: "new_session" }, manager);
    const next = a.sessionFile;
    expect(next).not.toBe(fresh.sessionFile);
    expect((await stored())[0]).toEqual({ id: a.id, cwd: project, sessionFile: next });

    await manager.close(a.id);
    expect(await stored()).toEqual([{ id: b.id, cwd: project, sessionFile: resumed }]);
  });

  it("keeps the agents stored through closeAll; the next boot restores them under their ids", async () => {
    makeStoredManager();
    const a = await manager.open({ cwd: project });
    const { sessionFile } = await waitForStatus(a.id, "ready");
    const b = await manager.open({ cwd: home });
    await waitForStatus(b.id, "ready");
    const before = await stored();
    await manager.closeAll();
    expect(JSON.parse(readFileSync(file(), "utf8"))).toEqual(before);

    makeStoredManager();
    await manager.restore();
    expect(manager.list().map((info) => info.id)).toEqual([a.id, b.id]);
    expect(spawned[0]).toMatchObject({ cwd: project, sessionFile });
    expect((await waitForStatus(a.id, "ready")).sessionFile).toBe(sessionFile);
  });

  it("removes an agent a user closes while shutdown is under way", async () => {
    makeStoredManager();
    const a = await manager.open({ cwd: project });
    await waitForStatus(a.id, "ready");
    const b = await manager.open({ cwd: home });
    const { sessionFile } = await waitForStatus(b.id, "ready");
    const closing = manager.close(a.id);
    await manager.closeAll();
    await closing;
    expect(await stored()).toEqual([{ id: b.id, cwd: home, sessionFile }]);
  });

  it("keeps an exited agent stored, and the next boot restores it under its id", async () => {
    makeStoredManager();
    const a = await manager.open({ cwd: project });
    const { sessionFile } = await waitForStatus(a.id, "ready");
    process.kill(a.host.pid as number, "SIGKILL");
    await waitForStatus(a.id, "exited");
    expect(await stored()).toEqual([{ id: a.id, cwd: project, sessionFile }]);

    makeStoredManager();
    await manager.restore();
    expect(spawned).toEqual([{ cwd: project, sessionFile }]);
    expect((await waitForStatus(a.id, "ready")).sessionFile).toBe(sessionFile);
  });

  it("restores an agent whose new session pi hasn't written yet, at that path", async () => {
    makeStoredManager();
    const unwritten = join(sessions, "unwritten.jsonl");
    writeStored([{ id: "new", cwd: project, sessionFile: unwritten }]);
    await manager.restore();
    expect(spawned).toEqual([{ cwd: project, sessionFile: unwritten }]);
    expect((await waitForStatus("new", "ready")).sessionFile).toBe(unwritten);
    expect(await stored()).toEqual([{ id: "new", cwd: project, sessionFile: unwritten }]);
  });

  it("restores fresh agents and session files, skipping gone, repeated and failing entries", async () => {
    makeStoredManager();
    const outside = join(root, "elsewhere");
    mkdirSync(outside);
    const kept = writeSession("kept");
    writeStored([
      { id: "s1", cwd: project, sessionFile: kept },
      { id: "fresh", cwd: home },
      { id: "no-dir", cwd: project, sessionFile: join(sessions, "deleted", "s.jsonl") },
      { id: "not-session", cwd: project, sessionFile: join(sessions, "notes.txt") },
      { id: "no-cwd", cwd: join(home, "deleted") },
      { id: "copy", cwd: project, sessionFile: kept },
      { id: "fresh", cwd: project },
      { id: "outside", cwd: outside },
      42,
      { id: "s2", cwd: project, sessionFile: writeSession("other") },
    ]);
    await manager.restore();
    expect(manager.list().map((info) => info.id)).toEqual(["s1", "fresh", "s2"]);
    expect(spawned.map((req) => req.sessionFile)).toEqual([
      kept,
      undefined,
      join(sessions, "other.jsonl"),
    ]);
    expect((await stored()).map((entry) => entry.id)).toEqual(["s1", "fresh", "s2"]);
  });

  it("restores an agent awaiting trust without asking for input again", async () => {
    mkdirSync(join(project, ".pi"));
    writeFileSync(join(project, ".pi", "settings.json"), "{}");
    const triggers: AttentionTrigger[] = [];
    const trustDeps = {
      agentDir: join(root, "agent"),
      onTrigger: (trigger: AttentionTrigger) => triggers.push(trigger),
    };
    makeStoredManager(trustDeps);
    const a = await manager.open({ cwd: project });
    expect(triggers).toEqual([{ kind: "input", agentId: a.id, trustPrompt: { cwd: project } }]);
    await manager.closeAll();

    triggers.length = 0;
    makeStoredManager(trustDeps);
    await manager.restore();
    expect(manager.require(a.id).info()).toMatchObject({
      status: "awaiting_trust",
      attention: "input",
    });
    expect(triggers).toEqual([]);
  });

  it("treats a corrupt file as empty", async () => {
    makeStoredManager();
    writeStored("{nope");
    await manager.restore();
    expect(manager.list()).toEqual([]);
    expect(await stored()).toEqual([]);
  });
});

describe("piCommand", () => {
  it("builds the pi command line", () => {
    const cmd = piCommand("pi", "/ext/index.ts");
    expect(cmd({ cwd: "/x" })).toEqual({
      bin: "pi",
      args: ["--mode", "rpc", "--extension", "/ext/index.ts"],
    });
    expect(cmd({ cwd: "/x", sessionFile: "/s.jsonl" }).args.slice(-2)).toEqual([
      "--session",
      "/s.jsonl",
    ]);
  });
});
