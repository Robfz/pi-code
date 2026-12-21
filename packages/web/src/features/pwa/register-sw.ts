import { registerSW } from "virtual:pwa-register";
import { toast } from "sonner";
import { syncPushSubscription } from "@/lib/push";

let registration: ServiceWorkerRegistration | undefined;

/** Checks for a new service worker; the toast offers it when there is one. No-op without one. */
export function checkForUpdate(): void {
  registration?.update().catch(() => {});
}

/**
 * Register the service worker (production builds only). A new version waits for the user to
 * reload from the toast, so an update never interrupts a conversation. The toast stays until
 * acted on, so it sits at the bottom (above the composer) instead of over the header buttons.
 * Browsers check for a new worker only on navigation, which a long-lived tab or installed app
 * rarely does, so the app also checks whenever it comes back: `focus` for a desktop window that
 * was visible all along, `visibilitychange` for a phone resuming it; and the live registry checks
 * when its stream comes back after being lost (`checkForUpdate`).
 */
export function registerServiceWorker(): void {
  if (!import.meta.env.PROD || !("serviceWorker" in navigator)) return;
  const update = registerSW({
    immediate: true,
    onNeedRefresh() {
      toast("A new version of Pi Code is available.", {
        id: "sw-update",
        duration: Number.POSITIVE_INFINITY,
        position: "bottom-center",
        action: { label: "Reload", onClick: () => void update(true) },
      });
    },
    onRegisteredSW(_url, registered) {
      // Keep the server's copy of this device's subscription current.
      syncPushSubscription().catch(() => {});
      if (!registered) return;
      registration = registered;
      const check = () => {
        if (document.visibilityState === "visible") checkForUpdate();
      };
      window.addEventListener("focus", check);
      document.addEventListener("visibilitychange", check);
    },
  });
}
