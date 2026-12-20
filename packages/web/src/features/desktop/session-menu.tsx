import { EllipsisVerticalIcon } from "lucide-react";
import { Fragment } from "react";
import { RoundButton } from "@/components/round-button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuShortcut,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import {
  type SessionMenuItem,
  useSessionMenuItems,
} from "@/features/conversation/session-menu-items";
import { cn } from "@/lib/utils";

function Item({ item }: { item: SessionMenuItem }) {
  const Icon = item.icon;
  return (
    <DropdownMenuItem
      variant={item.danger ? "destructive" : "default"}
      disabled={item.disabled}
      onSelect={item.run}
      className="h-9 gap-3 rounded-8 px-2.5 text-sm"
    >
      <Icon
        aria-hidden
        className={cn("size-(--ic-row)", !item.danger && "text-muted-foreground")}
      />
      <span className="min-w-0 flex-1 truncate">{item.label}</span>
      {item.shortcut && <DropdownMenuShortcut>{item.shortcut}</DropdownMenuShortcut>}
    </DropdownMenuItem>
  );
}

/**
 * The desktop conversation header's ⋮ (mockup screen E): an anchored menu of the session actions
 * the phone's session sheet lists (`useSessionMenuItems`), the destructive ones (Delete) set
 * apart, then Stop run with its key while the run is active.
 */
export function SessionMenu() {
  const { items, stop } = useSessionMenuItems();
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <RoundButton aria-label="Session menu" title="Session menu">
          <EllipsisVerticalIcon />
        </RoundButton>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="end"
        sideOffset={6}
        data-testid="session-menu"
        className="w-72 rounded-16 p-1.5"
      >
        {items.map((item) => (
          <Fragment key={item.id}>
            {item.danger && <DropdownMenuSeparator />}
            <Item item={item} />
          </Fragment>
        ))}
        {stop && (
          <>
            <DropdownMenuSeparator />
            <Item item={stop} />
          </>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
