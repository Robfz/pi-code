/**
 * Lets the oracle import the web client's modules, which import each other as `@/…` or without the extension,
 * as their bundler resolves them. Import it first, and them with `await import`.
 */
import { registerHooks } from "node:module";

const WEB = new URL("../../web/src/", import.meta.url).href;
registerHooks({
  resolve: (specifier, context, next) => {
    // Hooks of React aren't called here, so what they need of the component tree is left out.
    if (specifier === "@/store/context") {
      return next("data:text/javascript,export const useConversation = undefined;", context);
    }
    if (specifier.startsWith("@/")) return next(`${WEB}${specifier.slice(2)}.ts`, context);
    const extensionless = /^\.\.?\/[^.]*$/.test(specifier) && context.parentURL?.startsWith(WEB);
    return next(extensionless ? `${specifier}.ts` : specifier, context);
  },
});
