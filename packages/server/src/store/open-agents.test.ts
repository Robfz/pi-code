import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AGENTS_FILE, OpenAgentsStore } from "./open-agents.ts";

let root: string;
let data: string;

beforeEach(() => {
  root = realpathSync(mkdtempSync(join(tmpdir(), "pi-code-open-agents-")));
  data = join(root, "data");
});

afterEach(() => {
  vi.restoreAllMocks();
  rmSync(root, { recursive: true, force: true });
});

const file = () => join(data, AGENTS_FILE);
const saved = (): unknown => JSON.parse(readFileSync(file(), "utf8"));

function writeFile(text: string): void {
  mkdirSync(data, { recursive: true });
  writeFileSync(file(), text);
}

describe("OpenAgentsStore", () => {
  it("loads nothing without a file, and reads back what it saved", async () => {
    const store = new OpenAgentsStore(data);
    expect(await store.load()).toEqual([]);
    const agents = [
      { id: "a", cwd: "/home/u/p", sessionFile: "/home/u/s.jsonl" },
      { id: "b", cwd: "/home/u" },
    ];
    await store.save(agents);
    expect(saved()).toEqual(agents);
    expect(await new OpenAgentsStore(data).load()).toEqual(agents);
  });

  it("leaves out malformed entries: relative paths, missing or empty ids", async () => {
    writeFile(
      JSON.stringify([
        { id: "ok", cwd: "/p" },
        { id: "rel-cwd", cwd: "p" },
        { id: "rel-session", cwd: "/p", sessionFile: "s.jsonl" },
        { id: "bad-session", cwd: "/p", sessionFile: 3 },
        { id: "", cwd: "/p" },
        { cwd: "/p" },
        null,
        "x",
        { id: "ok2", cwd: "/q", sessionFile: "/q/s.jsonl", extra: true },
      ]),
    );
    expect(await new OpenAgentsStore(data).load()).toEqual([
      { id: "ok", cwd: "/p" },
      { id: "ok2", cwd: "/q", sessionFile: "/q/s.jsonl" },
    ]);
  });

  it("reads an unreadable file or a non-list as empty, warning only for the former", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    writeFile("{nope");
    expect(await new OpenAgentsStore(data).load()).toEqual([]);
    expect(warn).toHaveBeenCalledTimes(1);
    writeFile(JSON.stringify({ id: "a", cwd: "/p" }));
    expect(await new OpenAgentsStore(data).load()).toEqual([]);
    expect(warn).toHaveBeenCalledTimes(1);
  });

  it("applies saves in call order", async () => {
    const store = new OpenAgentsStore(data);
    const first = store.save([{ id: "a", cwd: "/p" }]);
    const second = store.save([{ id: "b", cwd: "/p" }]);
    await Promise.all([first, second]);
    expect(saved()).toEqual([{ id: "b", cwd: "/p" }]);
  });

  it("skips a save of the list the file already holds", async () => {
    const agents = [{ id: "a", cwd: "/p" }];
    writeFile(JSON.stringify(agents));
    const store = new OpenAgentsStore(data);
    await store.load();
    // Rewritten behind the store's back: an unchanged list isn't written again.
    writeFile("[]");
    await store.save(agents);
    expect(saved()).toEqual([]);
    await store.save([]);
    await store.save(agents);
    expect(saved()).toEqual(agents);
  });

  it("idle waits for the writes so far", async () => {
    const store = new OpenAgentsStore(data);
    void store.save([{ id: "a", cwd: "/p" }]);
    await store.idle();
    expect(saved()).toEqual([{ id: "a", cwd: "/p" }]);
  });
});
