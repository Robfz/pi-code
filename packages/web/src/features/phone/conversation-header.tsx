import { WorkingDots } from "@/components/working-dots";
import {
  useConversationAgent,
  useConversationTitle,
} from "@/features/conversation/use-conversation-agent";
import { useConversationPlace } from "@/features/conversation/use-conversation-place";
import { useConversation } from "@/store/context";
import { selectWorking } from "@/store/selectors";
import { PhoneBackButton, PhoneHeader, PhoneTitle } from "./phone-header";
import { useSessionMenu } from "./session-sheet";

/**
 * The phone conversation's header (mockup screens B and C): back, the title over `repo · branch`
 * (the working dots before them while it runs), and ⋮. The title block and ⋮ open the session
 * sheet. `inert` while a scoped sheet covers it.
 */
export function PhoneConversationHeader({ inert }: { inert?: boolean | undefined }) {
  const conversation = useConversationAgent();
  const title = useConversationTitle(conversation.session);
  const place = useConversationPlace(conversation);
  const working = useConversation(selectWorking);
  const menu = useSessionMenu();
  const parts = [place.repo, place.branch].filter((part) => part !== undefined);
  return (
    <>
      <PhoneHeader inert={inert}>
        <PhoneBackButton fallback={{ to: "/" }} />
        <PhoneTitle
          title={title}
          subtitle={
            working || parts.length > 0 ? (
              <>
                {working && (
                  <span role="img" aria-label="Working" className="flex">
                    <WorkingDots />
                  </span>
                )}
                <span className="min-w-0 truncate">{parts.join(" · ")}</span>
              </>
            ) : undefined
          }
        >
          <button
            type="button"
            aria-label="Session details"
            className="absolute inset-0 rounded-12 outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
            onClick={menu.open}
          />
        </PhoneTitle>
        {menu.button}
      </PhoneHeader>
      {menu.sheet}
    </>
  );
}
