import { useMemo, useState } from "react";
import { StatusDot } from "@/components/agent-status";
import {
  Command,
  CommandDialog,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
  CommandShortcut,
} from "@/components/ui/command";
import { RowMeta } from "@/features/catalog/inbox-filter-ui";
import { useOpenConversation } from "@/features/catalog/open-conversation";
import { CommandKeys, useKeyboard, usePalette } from "@/features/keyboard/keyboard-provider";
import { useSelectFolder } from "@/features/sidebar/select-folder";
import { rowOpenable } from "@/features/sidebar/sidebar-model";
import { useOverviewGroups } from "@/features/sidebar/use-overview";
import { ListingGroupIcon, MissingMark } from "@/features/worktrees/worktree-actions";
import { agentStatus } from "@/lib/agent-status";
import { formatRelative } from "@/lib/time";
import { RELATIVE_TIME_TICK_MS, useNow } from "@/lib/use-now";
import { useLive } from "@/store/context";
import { matchCommands, PALETTE_COMMANDS, paletteIndex, searchPalette } from "./palette-model";

/**
 * The command palette ("Search or jump", `docs/design/10-keyboard.md`): `palette.toggle` (⌘K P,
 * ⌘P in the app window, ⇧⌘P in a tab) and the sidebar's Search button open it. Mounted under
 * `KeyboardProvider`, which holds its open state, on every route and size.
 */
export function CommandPalette() {
  const { open, setOpen } = usePalette();
  const [query, setQuery] = useState("");
  const [wasOpen, setWasOpen] = useState(open);
  // Cleared on opening: the dialog keeps its content mounted through the exit animation, so a
  // quick reopen would otherwise show the last query.
  if (open !== wasOpen) {
    setWasOpen(open);
    if (open) setQuery("");
  }
  return (
    <CommandDialog
      open={open}
      onOpenChange={setOpen}
      title="Search or jump"
      description="Conversations, folders and commands"
      className="sm:max-w-xl"
    >
      <PaletteContent query={query} setQuery={setQuery} close={() => setOpen(false)} />
    </CommandDialog>
  );
}

/**
 * The palette's search and its three groups: Conversations, Folders and Commands, each item doing
 * what its sidebar row or key does. Rendered only while the dialog is shown, so a closed palette
 * doesn't follow the overview.
 */
function PaletteContent({
  query,
  setQuery,
  close,
}: {
  query: string;
  setQuery(query: string): void;
  close(): void;
}) {
  const index = paletteIndex(useOverviewGroups());
  const results = useMemo(() => searchPalette(index, query), [index, query]);
  const branches = useLive((s) => s.branches);
  const now = useNow(RELATIVE_TIME_TICK_MS);
  const keyboard = useKeyboard();
  const { registered } = usePalette();
  const conversation = useOpenConversation();
  const pendingKey = conversation.pending?.key;
  const folders = useSelectFolder();
  // Off while a folder's request runs, as in the sidebar: `open` ignores picks during a restart
  // or resume.
  const busy = folders.busy;
  const commands = matchCommands(
    PALETTE_COMMANDS.filter(({ id }) => registered.has(id)),
    query,
  );

  return (
    <Command shouldFilter={false} label="Search or jump">
      <CommandInput
        aria-label="Search or jump"
        placeholder="Search or jump…"
        value={query}
        onValueChange={setQuery}
      />
      <CommandList className="max-h-[min(26rem,60vh)]">
        <CommandEmpty>No matches.</CommandEmpty>
        {results.conversations.length > 0 && (
          <CommandGroup heading="Conversations">
            {results.conversations.map(({ row, folderLabel }) => {
              const status = agentStatus(row.agent, row.key === pendingKey);
              return (
                <CommandItem
                  key={row.key}
                  value={`conversation:${row.key}`}
                  disabled={busy || !rowOpenable(row)}
                  onSelect={() => {
                    close();
                    conversation.open(row);
                  }}
                >
                  <StatusDot status={status} />
                  <span className="min-w-0 flex-1 truncate">{row.title}</span>
                  <span className="max-w-[45%] shrink-0 truncate text-xs text-muted-foreground">
                    <RowMeta row={row} status={status} folder={folderLabel} branches={branches} />
                  </span>
                  <CommandShortcut className="tracking-normal tabular-nums">
                    {formatRelative(row.recency.at, now)}
                  </CommandShortcut>
                </CommandItem>
              );
            })}
          </CommandGroup>
        )}
        {results.folders.length > 0 && (
          <CommandGroup heading="Folders">
            {results.folders.map((folder) => (
              <CommandItem
                key={folder.cwd}
                value={`folder:${folder.cwd}`}
                disabled={busy}
                onSelect={() => {
                  close();
                  folders.select(folder);
                }}
              >
                <span className="flex w-4 shrink-0 justify-center">
                  <ListingGroupIcon kind={folder.kind === "folder" ? "folder" : "worktree"} />
                </span>
                <span className="min-w-0 truncate" title={folder.cwd}>
                  {folder.label}
                </span>
                {folder.missing && (
                  <span className="text-xs text-faint-foreground">
                    <MissingMark />
                  </span>
                )}
              </CommandItem>
            ))}
          </CommandGroup>
        )}
        {commands.length > 0 && (
          <CommandGroup heading="Commands">
            {commands.map((command) => (
              <CommandItem
                key={command.id}
                value={`command:${command.id}`}
                onSelect={() => {
                  close();
                  keyboard.run(command.id);
                }}
              >
                <span className="min-w-0 flex-1 truncate">{command.title}</span>
                <CommandShortcut className="tracking-normal">
                  <CommandKeys id={command.id} />
                </CommandShortcut>
              </CommandItem>
            ))}
          </CommandGroup>
        )}
      </CommandList>
    </Command>
  );
}
