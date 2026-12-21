import type { RepoLayout, SessionSummary } from "@pi-code/protocol";
import { describe, expect, it } from "vitest";
import { buildSidebarGroups } from "@/features/sidebar/sidebar-model";
import { makeAgent } from "@/test/fixtures";
import {
  CONVERSATION_LIMIT,
  FOLDER_LIMIT,
  matchCommands,
  PALETTE_COMMANDS,
  paletteIndex,
  queryTerms,
  RECENT_LIMIT,
  searchPalette,
} from "./palette-model";

function session(patch: Partial<SessionSummary> & { file: string }): SessionSummary {
  return {
    id: patch.file,
    cwd: "/home/me/project",
    createdAt: "2026-01-01T00:00:00.000Z",
    updatedAt: "2026-01-01T00:00:00.000Z",
    ...patch,
  };
}

const at = (hour: number) => `2026-01-02T${String(hour).padStart(2, "0")}:00:00.000Z`;

const R = "/home/me/pi-code";
const layout = (role: RepoLayout["role"]): RepoLayout => ({
  repo: R,
  role,
  main: `${R}/main`,
  worktrees: R,
});

const index = paletteIndex(
  buildSidebarGroups({
    agents: [
      makeAgent({
        id: "live",
        cwd: "/home/me/dotfiles",
        sessionName: "Tidy zsh",
        startedAt: at(9),
      }),
    ],
    sessions: [
      session({
        file: "c",
        cwd: R,
        name: "Layout notes",
        lastPromptAt: at(1),
        layout: layout("container"),
      }),
      session({
        file: "m",
        cwd: `${R}/main`,
        name: "Release checklist",
        lastPromptAt: at(5),
        layout: layout("main"),
      }),
      session({
        file: "w",
        cwd: `${R}/spike`,
        name: "Spike the parser",
        lastPromptAt: at(7),
        layout: layout("worktree"),
      }),
      session({
        file: "d",
        cwd: "/home/me/dotfiles",
        name: "Parser for pi-code configs",
        lastPromptAt: at(3),
      }),
    ],
  }),
);

const keys = (query: string) => searchPalette(index, query).conversations.map(({ row }) => row.key);
const folderLabels = (query: string) =>
  searchPalette(index, query).folders.map((folder) => folder.label);

describe("paletteIndex", () => {
  it("lists every conversation the most recent first, with its folder's label", () => {
    expect(
      index.conversations.map(({ conversation }) => [
        conversation.row.key,
        conversation.folderLabel,
      ]),
    ).toEqual([
      ["live", "dotfiles"],
      ["w", "pi-code/spike"],
      ["m", "pi-code/main"],
      ["d", "dotfiles"],
      ["c", "pi-code"],
    ]);
  });

  it("is reused while the groups are the same array", () => {
    const groups = buildSidebarGroups({ agents: [], sessions: [session({ file: "s" })] });
    expect(paletteIndex(groups)).toBe(paletteIndex(groups));
    expect(paletteIndex([...groups])).not.toBe(paletteIndex(groups));
  });

  it("lists plain folders and checkouts, not a repo's container", () => {
    expect(index.folders.map(({ folder }) => [folder.label, folder.kind])).toEqual([
      ["pi-code/main", "main"],
      ["pi-code/spike", "worktree"],
      ["dotfiles", "folder"],
    ]);
  });
});

describe("searchPalette", () => {
  it("gives the most recent conversations and no folders for an empty query", () => {
    expect(keys("")).toEqual(["live", "w", "m", "d", "c"]);
    expect(folderLabels("  ")).toEqual([]);
  });

  it("matches substrings of the title or folder label, ignoring case", () => {
    expect(keys("ZSH")).toEqual(["live"]);
    expect(keys("checklist")).toEqual(["m"]);
    expect(keys("spike")).toEqual(["w"]);
    expect(folderLabels("spike")).toEqual(["pi-code/spike"]);
    expect(keys("nothing like it")).toEqual([]);
  });

  it("needs every term, each in the title or the folder label", () => {
    expect(keys("release pi-code")).toEqual(["m"]);
    expect(keys("release dotfiles")).toEqual([]);
    expect(folderLabels("pi code")).toEqual(["pi-code/main", "pi-code/spike"]);
    expect(folderLabels("pi main")).toEqual(["pi-code/main"]);
  });

  it("ranks title matches before folder-only ones, each the most recent first", () => {
    // "d" names pi-code in its title; the others only in their folder.
    expect(keys("pi-code")).toEqual(["d", "w", "m", "c"]);
    expect(keys("parser")).toEqual(["w", "d"]);
  });

  it("caps conversations and folders", () => {
    const many = paletteIndex(
      buildSidebarGroups({
        agents: [],
        sessions: Array.from({ length: 80 }, (_, n) =>
          session({ file: `s${n}`, cwd: `/home/me/folder-${n}`, name: `Task ${n}` }),
        ),
      }),
    );
    expect(searchPalette(many, "").conversations).toHaveLength(RECENT_LIMIT);
    expect(searchPalette(many, "task").conversations).toHaveLength(CONVERSATION_LIMIT);
    expect(searchPalette(many, "folder").folders).toHaveLength(FOLDER_LIMIT);
  });

  it("keeps an older title match past the cap's worth of newer folder-only ones", () => {
    const many = paletteIndex(
      buildSidebarGroups({
        agents: [],
        sessions: [
          ...Array.from({ length: CONVERSATION_LIMIT + 10 }, (_, n) =>
            session({
              file: `s${n}`,
              cwd: "/home/me/task",
              name: `Chore ${n}`,
              lastPromptAt: at(9),
            }),
          ),
          session({ file: "old", cwd: "/home/me/other", name: "Task list", lastPromptAt: at(1) }),
        ],
      }),
    );
    const found = searchPalette(many, "task").conversations.map(({ row }) => row.key);
    expect(found).toHaveLength(CONVERSATION_LIMIT);
    expect(found[0]).toBe("old");
  });
});

describe("commands", () => {
  it("leaves out the palette's own toggle and go-to", () => {
    const ids = PALETTE_COMMANDS.map(({ id }) => id);
    expect(ids).not.toContain("palette.toggle");
    expect(ids).not.toContain("conversation.goTo");
    expect(ids).toContain("conversation.new");
  });

  it("matches titles by every term, every command for an empty query", () => {
    expect(matchCommands(PALETTE_COMMANDS, "")).toEqual(PALETTE_COMMANDS);
    expect(matchCommands(PALETTE_COMMANDS, "CONV next").map(({ id }) => id)).toEqual([
      "conversation.next",
    ]);
    expect(matchCommands(PALETTE_COMMANDS, "sidebar zzz")).toEqual([]);
  });
});

describe("queryTerms", () => {
  it("splits on whitespace, lower-cased", () => {
    expect(queryTerms("  Fix\tthe  LOGIN ")).toEqual(["fix", "the", "login"]);
    expect(queryTerms("   ")).toEqual([]);
  });
});
