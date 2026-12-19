import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { BellIcon, BellOffIcon, ChevronLeftIcon, LoaderIcon } from "lucide-react";
import { useTheme } from "next-themes";
import type { ReactNode } from "react";
import { toast } from "sonner";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { useGoBack } from "@/features/phone/phone-header";
import { errorMessage, getHealth } from "@/lib/api";
import { PALETTE_LABEL, PALETTES } from "@/lib/palettes";
import {
  disablePush,
  enablePush,
  type PushState,
  type PushStatus,
  readPushStatus,
} from "@/lib/push";
import { queryKeys } from "@/lib/query-client";
import { cn } from "@/lib/utils";
import { PlaceholderScreen } from "@/routes/placeholder";
import { DENSITIES, DENSITY_LABEL, DIFF_FONT_SIZES, useUiPrefs } from "@/store/ui-prefs";

const PUSH_KEY = ["push-status"] as const;

const STATE_LABEL: Record<PushState, string> = {
  unsupported: "Unsupported",
  denied: "Blocked",
  enabled: "Enabled",
  disabled: "Off",
};

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-2">
      <h2 className="font-medium text-foreground">{title}</h2>
      {children}
    </section>
  );
}

function pushHint(status: PushStatus): string {
  switch (status.state) {
    case "unsupported":
      return (
        status.reason ??
        "This browser can't receive push notifications. On iPhone, add Pi Code to the Home Screen first."
      );
    case "denied":
      return "Notifications are blocked for this site. Allow them in the browser's site settings, then come back.";
    case "enabled":
      return "This device is notified when a run finishes, fails or needs input.";
    case "disabled":
      return "Get notified when a run finishes, fails or needs input.";
  }
}

function NotificationsSection() {
  const queryClient = useQueryClient();
  const status = useQuery({ queryKey: PUSH_KEY, queryFn: readPushStatus, staleTime: 0 });
  const setState = (state: PushState) => queryClient.setQueryData<PushStatus>(PUSH_KEY, { state });
  const enable = useMutation({
    mutationFn: enablePush,
    onSuccess: (state) => {
      setState(state);
      if (state === "enabled") toast.success("Notifications enabled");
    },
    onError: (error) => toast.error(errorMessage(error)),
  });
  const disable = useMutation({
    mutationFn: disablePush,
    onSuccess: (state) => {
      setState(state);
      toast.success("Notifications disabled");
    },
    onError: (error) => {
      toast.error(errorMessage(error));
      void queryClient.invalidateQueries({ queryKey: PUSH_KEY });
    },
  });
  const busy = enable.isPending || disable.isPending;

  return (
    <Section title="Notifications">
      {status.isPending && (
        <p className="flex items-center gap-2">
          <LoaderIcon className="size-4 animate-spin" /> Checking…
        </p>
      )}
      {status.isError && (
        <p role="alert" className="text-destructive">
          {errorMessage(status.error)}
        </p>
      )}
      {status.data && (
        <>
          <div className="flex items-center gap-2">
            <span>Status</span>
            <Badge
              data-testid="push-state"
              variant={status.data.state === "enabled" ? "default" : "outline"}
            >
              {STATE_LABEL[status.data.state]}
            </Badge>
          </div>
          <p>{pushHint(status.data)}</p>
          {status.data.state === "disabled" && (
            <Button
              className="self-start"
              disabled={busy}
              // Straight from the click: the permission prompt needs the user gesture.
              onClick={() => enable.mutate()}
            >
              {enable.isPending ? <LoaderIcon className="animate-spin" /> : <BellIcon />}
              Enable notifications
            </Button>
          )}
          {status.data.state === "enabled" && (
            <Button
              variant="outline"
              className="self-start"
              disabled={busy}
              onClick={() => disable.mutate()}
            >
              {disable.isPending ? <LoaderIcon className="animate-spin" /> : <BellOffIcon />}
              Disable notifications
            </Button>
          )}
        </>
      )}
    </Section>
  );
}

function DensitySection() {
  const density = useUiPrefs((s) => s.density);
  const setDensity = useUiPrefs((s) => s.setDensity);
  return (
    <Section title="Transcript density">
      <p>How much of each turn conversations show.</p>
      <div className="flex flex-wrap gap-2">
        {DENSITIES.map((level) => (
          <Button
            key={level}
            size="sm"
            variant={density === level ? "default" : "outline"}
            aria-pressed={density === level}
            onClick={() => setDensity(level)}
          >
            {DENSITY_LABEL[level].name}
          </Button>
        ))}
      </div>
    </Section>
  );
}

function DiffFontSizeSection() {
  const size = useUiPrefs((s) => s.diffFontSize);
  const setSize = useUiPrefs((s) => s.setDiffFontSize);
  return (
    <Section title="Diff text size">
      <p>Font size of code in diffs and the file viewer (the review panel changes it too).</p>
      <div className="flex flex-wrap gap-2">
        {DIFF_FONT_SIZES.map((option) => (
          <Button
            key={option}
            size="sm"
            variant={size === option ? "default" : "outline"}
            aria-pressed={size === option}
            onClick={() => setSize(option)}
          >
            {option}px
          </Button>
        ))}
      </div>
    </Section>
  );
}

function ThemeSection() {
  const { theme, setTheme } = useTheme();
  return (
    <Section title="Theme">
      <div className="flex flex-wrap gap-2">
        {(["system", "dark", "light"] as const).map((option) => (
          <Button
            key={option}
            size="sm"
            variant={theme === option ? "default" : "outline"}
            aria-pressed={theme === option}
            onClick={() => setTheme(option)}
          >
            {option[0]?.toUpperCase()}
            {option.slice(1)}
          </Button>
        ))}
      </div>
    </Section>
  );
}

/** Colour roles a palette's swatch shows, read from its own `data-palette` scope. */
const SWATCH = ["bg-brand", "bg-link", "bg-status-done", "bg-ultraspawn"];

function PaletteSection() {
  const palette = useUiPrefs((s) => s.palette);
  const setPalette = useUiPrefs((s) => s.setPalette);
  return (
    <Section title="Palette">
      <div className="flex flex-wrap gap-2">
        {PALETTES.map((option) => (
          <Button
            key={option}
            size="sm"
            variant={palette === option ? "default" : "outline"}
            aria-pressed={palette === option}
            onClick={() => setPalette(option)}
          >
            <span
              data-palette={option}
              data-icon="inline-start"
              aria-hidden
              className="flex gap-0.5 rounded-full bg-background p-1 ring-1 ring-border"
            >
              {SWATCH.map((color) => (
                <span key={color} className={cn("size-1.5 rounded-full", color)} />
              ))}
            </span>
            {PALETTE_LABEL[option]}
          </Button>
        ))}
      </div>
    </Section>
  );
}

function AboutSection() {
  const health = useQuery({ queryKey: queryKeys.health, queryFn: getHealth, retry: false });
  return (
    <Section title="About">
      <p>
        Pi Code — the pi coding agent on your phone.
        {health.data?.piVersion && (
          <>
            {" "}
            Server runs pi <span className="font-mono">{health.data.piVersion}</span>.
          </>
        )}
      </p>
    </Section>
  );
}

/**
 * Desktop's back: to the page Settings was opened from (it has no place in the sidebar to return
 * to); `/` when there is none, as when the app opens on Settings. Phones have the phone header's.
 */
function BackButton() {
  const { canGoBack, goBack } = useGoBack({ to: "/" });
  if (canGoBack) {
    return (
      <Button variant="ghost" size="icon" aria-label="Back" onClick={goBack}>
        <ChevronLeftIcon />
      </Button>
    );
  }
  return (
    <Button variant="ghost" size="icon" asChild>
      <Link to="/" aria-label="Back">
        <ChevronLeftIcon />
      </Link>
    </Button>
  );
}

export function SettingsScreen() {
  return (
    <PlaceholderScreen title="Settings" back={<BackButton />}>
      <div className="flex flex-col gap-6 pb-8">
        <NotificationsSection />
        <DensitySection />
        <DiffFontSizeSection />
        <ThemeSection />
        <PaletteSection />
        <AboutSection />
      </div>
    </PlaceholderScreen>
  );
}
