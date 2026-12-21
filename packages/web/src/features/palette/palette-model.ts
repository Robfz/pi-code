/**
 * The command palette's search (`docs/design/10-keyboard.md`, "Command palette"): conversations,
 * folders and commands matched by case-insensitive substrings, every whitespace-separated term of
 * the query in one of an item's texts.
 */

import { COMMANDS, type Command } from "@/features/keyboard/commands";
import {
  groupFolders,
  type SidebarFolder,
  type SidebarGroup,
  type SidebarRow,
} from "@/features/sidebar/sidebar-model";

/** The conversations shown for an empty query. */
export const RECENT_LIMIT = 8;
export const CONVERSATION_LIMIT = 50;
export const FOLDER_LIMIT = 20;

/**
 * The commands the palette runs: every one but its own toggle and go-to, whose position is the
 * key pressed.
 */
export const PALETTE_COMMANDS: readonly Command[] = COMMANDS.filter(
  ({ id }) => id !== "palette.toggle" && id !== "conversation.goTo",
);

export interface PaletteConversation {
  row: SidebarRow;
  /** Its folder's label (`repo/checkout` for a checkout's), shown in its meta. */
  folderLabel: string;
}

/** The overview's conversations and folders with their texts lower-cased. */
export interface PaletteIndex {
  /** Every conversation, the most recent first (`recency.at`), with its title and folder label. */
  conversations: { conversation: PaletteConversation; lowerTitle: string; lowerFolder: string }[];
  /** Plain folders and checkouts, in the sidebar's order. */
  folders: { folder: SidebarFolder; lowerLabel: string }[];
}

let lastIndex: { groups: readonly SidebarGroup[]; index: PaletteIndex } | undefined;

/**
 * The index of `groups` (`overviewGroups`), reused while `groups` is the same array, so the
 * palette's opens share it.
 */
export function paletteIndex(groups: readonly SidebarGroup[]): PaletteIndex {
  if (lastIndex?.groups === groups) return lastIndex.index;
  const folders = groups.flatMap(groupFolders);
  const conversations = folders
    .flatMap((folder) =>
      folder.rows.map((row) => ({
        conversation: { row, folderLabel: folder.label },
        lowerTitle: row.title.toLowerCase(),
        lowerFolder: folder.label.toLowerCase(),
      })),
    )
    .sort((a, b) => b.conversation.row.recency.at - a.conversation.row.recency.at);
  const index: PaletteIndex = {
    conversations,
    // A repo's container holds its legacy conversations; the sidebar selects only checkouts.
    folders: folders
      .filter((folder) => folder.kind !== "container")
      .map((folder) => ({ folder, lowerLabel: folder.label.toLowerCase() })),
  };
  lastIndex = { groups, index };
  return index;
}

/** The query's lower-cased, whitespace-separated terms. */
export function queryTerms(query: string): string[] {
  return query
    .toLowerCase()
    .split(/\s+/)
    .filter((term) => term !== "");
}

/** Every term is in one of `texts`. */
const matches = (terms: readonly string[], ...texts: string[]) =>
  terms.every((term) => texts.some((text) => text.includes(term)));

export interface PaletteResults {
  conversations: PaletteConversation[];
  folders: SidebarFolder[];
}

/**
 * The conversations and folders matching `query`: conversations on their title and folder label,
 * those matching on the title alone first, each part the most recent first; folders on their
 * label. An empty query gives the most recent conversations and no folders.
 */
export function searchPalette(index: PaletteIndex, query: string): PaletteResults {
  const terms = queryTerms(query);
  if (terms.length === 0) {
    return {
      conversations: index.conversations
        .slice(0, RECENT_LIMIT)
        .map(({ conversation }) => conversation),
      folders: [],
    };
  }
  const byTitle: PaletteConversation[] = [];
  const byFolder: PaletteConversation[] = [];
  for (const { conversation, lowerTitle, lowerFolder } of index.conversations) {
    if (byTitle.length === CONVERSATION_LIMIT) break;
    if (matches(terms, lowerTitle)) byTitle.push(conversation);
    else if (byFolder.length < CONVERSATION_LIMIT && matches(terms, lowerTitle, lowerFolder)) {
      byFolder.push(conversation);
    }
  }
  const folders: SidebarFolder[] = [];
  for (const { folder, lowerLabel } of index.folders) {
    if (folders.length === FOLDER_LIMIT) break;
    if (matches(terms, lowerLabel)) folders.push(folder);
  }
  return { conversations: [...byTitle, ...byFolder].slice(0, CONVERSATION_LIMIT), folders };
}

/** The commands whose title matches `query`, every one for an empty query. */
export function matchCommands(commands: readonly Command[], query: string): Command[] {
  const terms = queryTerms(query);
  return commands.filter((command) => matches(terms, command.title.toLowerCase()));
}
