import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { git, makeLayoutRepo } from "../testing/layout-repo.ts";
import { layoutOf, mainOf } from "./layout.ts";

let root: string;

beforeEach(() => {
  root = realpathSync(mkdtempSync(join(tmpdir(), "pi-code-layout-")));
});

afterEach(() => {
  rmSync(root, { recursive: true, force: true });
});

describe("layoutOf", () => {
  it("classifies the main checkout, the container and linked worktrees", () => {
    const { repo, main } = makeLayoutRepo(root, "pi-code");
    const sibling = join(repo, "feature");
    const outside = join(root, "elsewhere", "spike");
    git(main, "worktree", "add", "-q", "-b", "feature", sibling);
    git(main, "worktree", "add", "-q", "-b", "spike", outside);

    expect(layoutOf(main)).toEqual({ repo, role: "main", main, worktrees: repo });
    expect(layoutOf(repo)).toEqual({ repo, role: "container", main, worktrees: repo });
    expect(layoutOf(sibling)).toEqual({ repo, role: "worktree", main, worktrees: repo });
    expect(layoutOf(outside)).toEqual({ repo, role: "worktree", main, worktrees: repo });
  });

  it("accepts a master checkout", () => {
    const { repo, main } = makeLayoutRepo(root, "r", { branches: ["master"], checkout: "master" });
    const wt = join(repo, "wt");
    git(main, "worktree", "add", "-q", "-b", "wt", wt);
    expect(main).toBe(join(repo, "master"));
    expect(layoutOf(main)).toEqual({ repo, role: "main", main, worktrees: repo });
    expect(layoutOf(repo)).toEqual({ repo, role: "container", main, worktrees: repo });
    expect(layoutOf(wt)).toEqual({ repo, role: "worktree", main, worktrees: repo });
    expect(layoutOf(join(repo, "gone"))).toEqual({
      repo,
      role: "worktree",
      main,
      worktrees: repo,
      missing: true,
    });
  });

  it("gives none when both main and master are checkouts", () => {
    const { repo, main } = makeLayoutRepo(root, "r");
    const master = join(repo, "master");
    git(repo, "clone", "-q", join(root, "r.git"), master);
    expect(layoutOf(main)).toBeUndefined();
    expect(layoutOf(master)).toBeUndefined();
    expect(layoutOf(repo)).toBeUndefined();
    expect(layoutOf(join(repo, "gone"))).toBeUndefined();
  });

  it("gives none for a main checkout inside another work tree", () => {
    const outer = join(root, "outer");
    mkdirSync(outer);
    git(outer, "init", "-q");
    const { repo, main } = makeLayoutRepo(outer, "r");
    expect(layoutOf(main)).toBeUndefined();
    expect(layoutOf(repo)).toBeUndefined();
  });

  it("marks a missing folder under a layout container, not under a plain folder", () => {
    const { repo, main } = makeLayoutRepo(root, "r");
    expect(layoutOf(join(repo, "old-spike"))).toEqual({
      repo,
      role: "worktree",
      main,
      worktrees: repo,
      missing: true,
    });
    const plain = join(root, "plain");
    mkdirSync(plain);
    expect(layoutOf(join(plain, "gone"))).toBeUndefined();
  });

  it("gives none for submodules and bare common dirs", () => {
    const { repo, main } = makeLayoutRepo(root, "r");
    // A submodule's git dir has no `commondir`.
    const modules = join(main, ".git", "modules", "sub");
    mkdirSync(modules, { recursive: true });
    const submodule = join(repo, "sub");
    mkdirSync(submodule);
    writeFileSync(join(submodule, ".git"), `gitdir: ${modules}\n`);
    expect(layoutOf(submodule)).toBeUndefined();

    // A worktree of a bare repo kept inside `main`: its common dir isn't named `.git`.
    const admin = join(main, "bare.git", "worktrees", "wt");
    mkdirSync(admin, { recursive: true });
    writeFileSync(join(admin, "commondir"), "../..\n");
    const wt = join(repo, "wt");
    mkdirSync(wt);
    writeFileSync(join(wt, ".git"), `gitdir: ${admin}\n`);
    expect(layoutOf(wt)).toBeUndefined();
  });

  it("resolves a relative gitdir and commondir", () => {
    const { repo, main } = makeLayoutRepo(root, "r");
    const admin = join(main, ".git", "worktrees", "rel");
    mkdirSync(admin, { recursive: true });
    writeFileSync(join(admin, "commondir"), "../..\n");
    const wt = join(repo, "rel");
    mkdirSync(wt);
    writeFileSync(join(wt, ".git"), "gitdir: ../main/.git/worktrees/rel\n");
    expect(layoutOf(wt)).toEqual({ repo, role: "worktree", main, worktrees: repo });
  });

  it("gives none for plain clones, checkout subfolders and relative paths", () => {
    const { main } = makeLayoutRepo(root, "r");
    const sub = join(main, "packages");
    mkdirSync(sub);
    expect(layoutOf(sub)).toBeUndefined();
    const plain = join(root, "dotfiles");
    git(root, "clone", "-q", join(root, "r.git"), plain);
    expect(layoutOf(plain)).toBeUndefined();
    expect(layoutOf(root)).toBeUndefined();
    expect(layoutOf("r/main")).toBeUndefined();
  });
});

describe("layoutOf, <repo>.worktrees layout", () => {
  it("classifies the main checkout and its linked worktrees", () => {
    const { repo, main, worktrees } = makeLayoutRepo(root, "pi-code", { dotWorktrees: true });
    const inside = join(worktrees, "feature");
    const outside = join(root, "elsewhere", "spike");
    git(main, "worktree", "add", "-q", "-b", "feature", inside);
    git(main, "worktree", "add", "-q", "-b", "spike", outside);

    expect(main).toBe(repo);
    expect(worktrees).toBe(join(root, "pi-code.worktrees"));
    expect(layoutOf(main)).toEqual({ repo, role: "main", main, worktrees });
    expect(layoutOf(inside)).toEqual({ repo, role: "worktree", main, worktrees });
    expect(layoutOf(outside)).toEqual({ repo, role: "worktree", main, worktrees });
    expect(layoutOf(join(worktrees, "gone"))).toEqual({
      repo,
      role: "worktree",
      main,
      worktrees,
      missing: true,
    });
  });

  it("gives none for the worktrees folder, a missing folder beside it and a clone without one", () => {
    const { repo, worktrees } = makeLayoutRepo(root, "r", { dotWorktrees: true });
    expect(layoutOf(worktrees)).toBeUndefined();
    expect(layoutOf(join(root, "gone"))).toBeUndefined();
    expect(layoutOf(join(repo, "gone"))).toBeUndefined();
    rmSync(worktrees, { recursive: true });
    expect(layoutOf(repo)).toBeUndefined();
    expect(layoutOf(join(worktrees, "gone"))).toBeUndefined();
  });

  it("gives none for a checkout beside a symlinked worktrees folder", () => {
    const { repo, worktrees } = makeLayoutRepo(root, "r", { dotWorktrees: true });
    rmSync(worktrees, { recursive: true });
    mkdirSync(join(root, "store"));
    symlinkSync(join(root, "store"), worktrees);
    expect(layoutOf(repo)).toBeUndefined();
    expect(mainOf(repo)).toBeUndefined();
  });

  it("gives none for a linked worktree of a clone without a worktrees folder", () => {
    const { repo, worktrees } = makeLayoutRepo(root, "r", { dotWorktrees: true });
    rmSync(worktrees, { recursive: true });
    const wt = join(root, "spike");
    git(repo, "worktree", "add", "-q", "-b", "spike", wt);
    expect(layoutOf(wt)).toBeUndefined();
  });

  it("classifies a checkout inside another work tree", () => {
    const outer = join(root, "outer");
    mkdirSync(outer);
    git(outer, "init", "-q");
    const { repo, main, worktrees } = makeLayoutRepo(outer, "r", { dotWorktrees: true });
    const wt = join(worktrees, "wt");
    git(main, "worktree", "add", "-q", "-b", "wt", wt);
    expect(layoutOf(main)).toEqual({ repo, role: "main", main, worktrees });
    expect(layoutOf(wt)).toEqual({ repo, role: "worktree", main, worktrees });
    expect(mainOf(repo)).toBe(main);
  });

  it("keeps the container layout for a main checkout with a .worktrees sibling", () => {
    const { repo, main } = makeLayoutRepo(root, "r");
    mkdirSync(`${main}.worktrees`);
    expect(layoutOf(main)).toEqual({ repo, role: "main", main, worktrees: repo });
    expect(layoutOf(repo)).toEqual({ repo, role: "container", main, worktrees: repo });
    expect(layoutOf(join(`${main}.worktrees`, "gone"))).toBeUndefined();
  });
});

describe("mainOf", () => {
  it("gives the main checkout of either layout", () => {
    const container = makeLayoutRepo(root, "a");
    const dotted = makeLayoutRepo(root, "b", { dotWorktrees: true });
    expect(mainOf(container.repo)).toBe(container.main);
    expect(mainOf(container.main)).toBeUndefined();
    expect(mainOf(dotted.repo)).toBe(dotted.repo);
    expect(mainOf(dotted.worktrees)).toBeUndefined();
    mkdirSync(`${container.main}.worktrees`);
    expect(mainOf(container.main)).toBeUndefined();
    expect(mainOf(join(root, "c"))).toBeUndefined();
  });
});
