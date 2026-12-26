/**
 * The `pi` the e2e server runs (`PI_CODE_PI_BIN` points at a shell shim that execs this file):
 * replays the fake-pi fixture chosen for the conversation's project dir, or runs mini-pi there.
 *
 * The control file `$E2E_CONTROL_DIR/<basename of cwd>.json` holds `{ fixture, speed }`, or
 * `{ sessionsDir }` for mini-pi. Without one, `<basename of the parent>+<basename of cwd>.json` does,
 * else `<basename of the parent>+.json`, for every folder in the parent, also those made later. pi's own arguments (`--mode rpc --extension …
 * [--session …]`) go to mini-pi and not to the fake, which takes its first non-flag argument as
 * the fixture. `--version` answers right away (`/api/health`).
 *
 * Run by plain Node (type stripping): no TypeScript-only runtime syntax.
 */
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { FAKE_PI_PATH } from "../../test/fake-pi.ts";
import { sessionsDirFor } from "./sessions.ts";

export interface Control {
  /** Absolute path of the fixture to replay. */
  fixture: string;
  /** fake-pi `--speed`: 0 instant, 1 recorded spacing, N N× faster. */
  speed: number;
}

/** Runs `packages/server/src/testing/mini-pi.ts`, whose session files are real. */
export interface MiniControl {
  /** pi's sessions dir. */
  sessionsDir: string;
}

const MINI_PI = fileURLToPath(
  new URL("../../packages/server/src/testing/mini-pi.ts", import.meta.url),
);

/** Where the wrapper looks for the control of a project dir. */
export function controlFile(controlDir: string, cwd: string): string {
  return join(controlDir, `${basename(cwd)}.json`);
}

/**
 * Where the wrapper looks for the control of the folder `name` in `parent`, or without a name of
 * every folder there, when the folder's own name has none (`controlFile`).
 */
export function childControlFile(controlDir: string, parent: string, name = ""): string {
  return join(controlDir, `${basename(parent)}+${name}.json`);
}

/** The process to run for the control: its arguments and what it needs in the environment. */
function readControl(): { args: string[]; env?: NodeJS.ProcessEnv } {
  const dir = process.env.E2E_CONTROL_DIR;
  if (!dir) throw new Error("E2E_CONTROL_DIR is not set");
  const cwd = process.cwd();
  const own = controlFile(dir, cwd);
  const parent = dirname(cwd);
  const files = [own, childControlFile(dir, parent, basename(cwd)), childControlFile(dir, parent)];
  const file = files.find((file) => existsSync(file)) ?? own;
  const control = JSON.parse(readFileSync(file, "utf8")) as Partial<Control & MiniControl>;
  if (typeof control.sessionsDir === "string") {
    const sessions = sessionsDirFor(control.sessionsDir, cwd);
    mkdirSync(sessions, { recursive: true });
    return {
      args: [MINI_PI, ...process.argv.slice(2)],
      env: { ...process.env, MINI_PI_SESSION_DIR: sessions, MINI_PI_CLOCK: "real" },
    };
  }
  if (typeof control.fixture !== "string" || typeof control.speed !== "number") {
    throw new Error(`${file}: expected { fixture: string, speed: number }`);
  }
  return { args: [FAKE_PI_PATH, control.fixture, `--speed=${control.speed}`] };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.argv.includes("--version")) {
    console.log("0.0.0-e2e");
    process.exit(0);
  }
  let control: ReturnType<typeof readControl>;
  try {
    control = readControl();
  } catch (e) {
    // The agent shows as exited, with this line in its stderr tail.
    console.error(`[e2e pi] no fixture for ${process.cwd()}: ${(e as Error).message}`);
    process.exit(1);
  }
  const child = spawn(process.execPath, control.args, {
    stdio: "inherit",
    ...(control.env && { env: control.env }),
  });
  process.on("SIGTERM", () => child.kill("SIGTERM"));
  child.on("exit", (code, signal) => process.exit(code ?? (signal ? 1 : 0)));
}
