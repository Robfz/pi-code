import { SquarePenIcon } from "lucide-react";
import { ProjectPicker } from "@/features/catalog/project-picker";
import { useNewConversationPicker } from "@/features/catalog/use-new-conversation-picker";
import { DesktopPanel } from "@/features/desktop/desktop-panel";
import { InboxScreen } from "@/features/phone/inbox-screen";
import { useIsDesktop } from "@/lib/use-media-query";

/**
 * Desktop `/`: the sidebar lists the conversations; the main panel invites to pick one or start
 * a new one (the project picker).
 */
function PickConversationScreen() {
  const [pickerOpen, setPickerOpen] = useNewConversationPicker();
  return (
    <DesktopPanel className="items-center justify-center gap-6 px-6 text-center">
      <h1 className="text-2xl leading-8 font-semibold tracking-tight">
        Pick a conversation or start a new one
      </h1>
      <button
        type="button"
        onClick={() => setPickerOpen(true)}
        className="flex h-(--btn) items-center gap-2 rounded-full bg-brand px-4 text-sm font-medium text-brand-foreground outline-none transition-colors duration-(--t-fast) hover:bg-brand/90 focus-visible:ring-2 focus-visible:ring-ring/50"
      >
        <SquarePenIcon aria-hidden className="size-(--ic-row)" /> New conversation
      </button>
      <ProjectPicker open={pickerOpen} onOpenChange={setPickerOpen} />
    </DesktopPanel>
  );
}

/** `/`: the inbox on phones, the pick-a-conversation screen on desktop. */
export function IndexScreen() {
  return useIsDesktop() ? <PickConversationScreen /> : <InboxScreen />;
}
