import { registerSW } from "virtual:pwa-register";
import { toast } from "sonner";
import { syncPushSubscription } from "@/lib/push";

/**
 * Register the service worker (production builds only). A new version waits for the user to
 * reload from the toast, so an update never interrupts a conversation. The toast stays until
 * acted on, so it sits at the bottom (above the composer) instead of over the header buttons.
 * Browsers check for a new worker only on navigation, which a long-lived tab or installed app
 * rarely does, so the app also checks whenever it comes back: `focus` for a desktop window that
 * was visible all along, `visibilitychange` for a phone resuming it.
 */
export function registerServiceWorker(): void {
  if (!import.meta.env.PROD || !("serviceWorker" in navigator)) return;
  const update = registerSW({
    immediate: true,
    onNeedRefresh() {
      toast("A new version of pi-code is available.", {
        id: "sw-update",
        duration: Number.POSITIVE_INFINITY,
        position: "bottom-center",
        action: { label: "Reload", onClick: () => void update(true) },
      });
    },
    onRegisteredSW(_url, registration) {
      // Keep the server's copy of this device's subscription current.
      syncPushSubscription().catch(() => {});
      if (!registration) return;
      const check = () => {
        if (document.visibilityState === "visible") registration.update().catch(() => {});
      };
      window.addEventListener("focus", check);
      document.addEventListener("visibilitychange", check);
    },
  });
}
