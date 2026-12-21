/**
 * The agents in the registry (design/01-server.md, AgentManager, "Restarts"), persisted to
 * `<dataDir>/agents.json` so a restarted server reopens them under the same ids.
 */
import { isAbsolute, join } from "node:path";
import type { AgentId } from "@pi-code/protocol";
import { readJsonFile, writeJsonFileAtomic } from "./json-file.ts";

export const AGENTS_FILE = "agents.json";

export interface StoredAgent {
  id: AgentId;
  cwd: string;
  sessionFile?: string;
}

function parseEntry(value: unknown): StoredAgent | undefined {
  if (typeof value !== "object" || value === null) return undefined;
  const { id, cwd, sessionFile } = value as Record<string, unknown>;
  if (typeof id !== "string" || id === "" || typeof cwd !== "string" || !isAbsolute(cwd)) {
    return undefined;
  }
  if (sessionFile === undefined) return { id, cwd };
  if (typeof sessionFile !== "string" || !isAbsolute(sessionFile)) return undefined;
  return { id, cwd, sessionFile };
}

/** The stored agents, in registry order. Writes are applied one at a time, atomically. */
export class OpenAgentsStore {
  private readonly path: string;
  private queue: Promise<unknown> = Promise.resolve();
  /** The file's JSON as last read or written, so an unchanged list isn't written again. */
  private saved: string | undefined;

  constructor(dataDir: string) {
    this.path = join(dataDir, AGENTS_FILE);
  }

  /** The stored agents, malformed entries left out; none when the file is missing or unreadable. */
  async load(): Promise<StoredAgent[]> {
    let data: unknown;
    try {
      data = await readJsonFile(this.path);
    } catch (e) {
      console.warn(`[agents] ignoring unreadable ${this.path}: ${(e as Error).message}`);
    }
    if (data !== undefined) this.saved = JSON.stringify(data);
    return Array.isArray(data) ? data.flatMap((value) => parseEntry(value) ?? []) : [];
  }

  /** Writes `agents`, after the writes before it, unless the file already holds them. */
  save(agents: readonly StoredAgent[]): Promise<void> {
    const json = JSON.stringify(agents);
    const run = this.queue.then(async () => {
      if (json === this.saved) return;
      await writeJsonFileAtomic(this.path, agents);
      this.saved = json;
    });
    this.queue = run.catch(() => {});
    return run;
  }

  /** Resolves once the writes so far are done. */
  async idle(): Promise<void> {
    await this.queue;
  }
}
