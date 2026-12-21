/**
 * The commands shortcuts run (`docs/design/10-keyboard.md`, "Keymap"), listed by the help screen
 * in this order and run from the command palette. Their keys are in `keymap.ts`.
 */

export type CommandId =
  | "palette.toggle"
  | "conversation.new"
  | "conversation.previous"
  | "conversation.next"
  | "conversation.goTo"
  | "sidebar.toggle"
  | "help.toggle";

export interface Command {
  id: CommandId;
  title: string;
  section: "Conversations" | "View" | "Help";
}

export const COMMANDS: readonly Command[] = [
  { id: "palette.toggle", title: "Search or jump", section: "Conversations" },
  { id: "conversation.new", title: "New conversation", section: "Conversations" },
  { id: "conversation.previous", title: "Previous conversation", section: "Conversations" },
  { id: "conversation.next", title: "Next conversation", section: "Conversations" },
  { id: "conversation.goTo", title: "Go to conversation 1–9", section: "Conversations" },
  { id: "sidebar.toggle", title: "Toggle sidebar", section: "View" },
  { id: "help.toggle", title: "Keyboard shortcuts", section: "Help" },
];
