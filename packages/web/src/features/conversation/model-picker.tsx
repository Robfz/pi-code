import type { RpcSessionState, ThinkingLevel } from "@pi-code/protocol";
import { useQuery } from "@tanstack/react-query";
import { Command as CommandPrimitive } from "cmdk";
import { ChevronDownIcon, LoaderIcon, SearchIcon, SparklesIcon } from "lucide-react";
import { useState } from "react";
import { DotSep } from "@/components/dot-sep";
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandItem,
  CommandList,
} from "@/components/ui/command";
import { Kbd } from "@/components/ui/kbd";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { errorMessage, rpc } from "@/lib/api";
import { queryKeys } from "@/lib/query-client";
import { useIsDesktop } from "@/lib/use-media-query";
import { useConversation } from "@/store/context";
import { groupModels, ThinkingLevelControl, useOpenSheet } from "./action-sheets";
import { ContextRing } from "./context-meter";
import { useSessionActions } from "./session-actions";

type Model = NonNullable<RpcSessionState["model"]>;

/** "No thinking" for `off`, "XHigh" for `xhigh`, otherwise the level capitalized. */
export function thinkingLabel(level: ThinkingLevel): string {
  if (level === "off") return "No thinking";
  if (level === "xhigh") return "XHigh";
  return level.charAt(0).toUpperCase() + level.slice(1);
}

const modelName = (model: Model) => model.name || model.id;

/** `{model name} · {level}`, or the name alone for models without reasoning. */
export function pickerLabel(
  model: Model | undefined,
  level: ThinkingLevel | undefined,
): { name: string; level?: string } {
  if (!model) return { name: "Select model" };
  if (!model.reasoning || level === undefined) return { name: modelName(model) };
  return { name: modelName(model), level: thinkingLabel(level) };
}

/** The desktop popover: searchable models by provider, then the thinking level. */
function ModelMenu({ onChosen }: { onChosen(): void }) {
  const agentId = useConversation((s) => s.agentId);
  const current = useConversation((s) => s.state?.model);
  const actions = useSessionActions();
  const models = useQuery({
    queryKey: queryKeys.models(agentId),
    queryFn: () => rpc(agentId, { type: "get_available_models" }),
    staleTime: 60_000,
  });
  const currentValue = current ? `${current.provider}/${current.id}` : undefined;
  return (
    <>
      <Command
        label="Search models"
        defaultValue={currentValue}
        className="rounded-none! bg-transparent p-0"
      >
        <div className="flex h-10 items-center gap-2 border-b px-3 text-faint-foreground">
          <SearchIcon className="size-3.5 shrink-0" />
          <CommandPrimitive.Input
            placeholder="Search models"
            className="min-w-0 flex-1 bg-transparent text-sm text-foreground outline-none placeholder:text-faint-foreground"
          />
          <Kbd>esc</Kbd>
        </div>
        <CommandList aria-label="Models" className="max-h-[340px] px-[5px] pt-1 pb-1.5">
          {models.isPending && (
            <p className="flex items-center gap-2 px-2 py-3 text-xs text-muted-foreground">
              <LoaderIcon className="size-3.5 animate-spin" /> Loading…
            </p>
          )}
          {models.isError && (
            <p role="alert" className="px-2 py-3 text-xs text-destructive">
              {errorMessage(models.error)}
            </p>
          )}
          {models.data && (
            <CommandEmpty className="py-6 text-xs text-muted-foreground">No models.</CommandEmpty>
          )}
          {groupModels(models.data?.models ?? []).map(([provider, list]) => (
            <CommandGroup
              key={provider}
              heading={provider}
              className="p-0 **:[[cmdk-group-heading]]:px-2 **:[[cmdk-group-heading]]:pt-2 **:[[cmdk-group-heading]]:pb-[3px] **:[[cmdk-group-heading]]:font-normal **:[[cmdk-group-heading]]:text-faint-foreground"
            >
              {list.map((model) => {
                const value = `${model.provider}/${model.id}`;
                return (
                  <CommandItem
                    key={value}
                    value={value}
                    keywords={[model.name]}
                    data-checked={value === currentValue}
                    onSelect={() => {
                      onChosen();
                      if (value !== currentValue) void actions.setModel(model.provider, model.id);
                    }}
                    className="h-8 rounded-8 py-0 text-subtle-foreground data-selected:bg-accent"
                  >
                    <span className="min-w-0 flex-1 truncate">{modelName(model)}</span>
                  </CommandItem>
                );
              })}
            </CommandGroup>
          ))}
        </CommandList>
      </Command>
      {current?.reasoning && (
        <div className="border-t px-3 pt-2.5 pb-3">
          <div className="mb-2 flex justify-between gap-3 text-xs text-muted-foreground">
            <span>Thinking</span>
            <span className="min-w-0 truncate text-faint-foreground">{modelName(current)}</span>
          </div>
          <ThinkingLevelControl />
        </div>
      )}
    </>
  );
}

/**
 * The composer's model and thinking chip (`docs/design/09-ui-overhaul.md`, "Model picker"), the
 * first thing in the composer's row to truncate: a popover on desktop, the model sheet on phone.
 * On phone, which has no composer status, it leads with the context ring.
 */
export function ModelPicker() {
  const desktop = useIsDesktop();
  const ready = useConversation((s) => s.hydrated && s.agent.status === "ready");
  const model = useConversation((s) => s.state?.model);
  const level = useConversation((s) => s.state?.thinkingLevel);
  const percent = useConversation((s) => s.stats?.contextUsage?.percent);
  const openSheet = useOpenSheet();
  const [open, setOpen] = useState(false);
  const label = pickerLabel(model, level);
  const modelLabel = label.level ? `${label.name} · ${label.level}` : label.name;
  const context =
    percent === null || percent === undefined
      ? "context unknown"
      : `${Math.round(percent)}% context used`;

  const trigger = (
    <button
      type="button"
      aria-label={desktop ? modelLabel : `${modelLabel}, ${context}`}
      title="Model and thinking"
      disabled={!ready}
      onClick={desktop ? undefined : () => openSheet("model")}
      className="relative inline-flex h-(--chip-h) min-w-0 items-center gap-2 rounded-full bg-chip px-3 text-meta whitespace-nowrap text-subtle-foreground outline-none transition-colors duration-(--t-fast) after:absolute after:inset-x-0 after:-inset-y-1 hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/50 disabled:pointer-events-none disabled:opacity-50 aria-expanded:bg-accent aria-expanded:text-foreground [&_svg]:size-(--ic-meta) [&_svg]:shrink-0 [&_svg]:text-muted-foreground"
    >
      {desktop ? <SparklesIcon aria-hidden /> : <ContextRing percent={percent} />}
      <span className="min-w-0 truncate">{label.name}</span>
      {label.level && (
        <>
          <DotSep />
          <span className="shrink-0">{label.level}</span>
        </>
      )}
      <ChevronDownIcon aria-hidden />
    </button>
  );

  if (!desktop) return trigger;
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>{trigger}</PopoverTrigger>
      <PopoverContent
        side="top"
        align="end"
        sideOffset={8}
        data-testid="model-picker"
        className="w-[300px] gap-0 overflow-hidden rounded-16 border-0 p-0 shadow-float ring-0"
      >
        <ModelMenu onChosen={() => setOpen(false)} />
      </PopoverContent>
    </Popover>
  );
}
