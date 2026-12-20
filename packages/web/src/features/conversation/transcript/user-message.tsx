import {
  type PrBlock,
  type SkillBlock,
  splitUserMessage,
  type UserMessage,
} from "@pi-code/protocol";
import { BotIcon, FileTextIcon, GitPullRequestIcon, SparklesIcon } from "lucide-react";
import { useState } from "react";
import { CollapsibleRow } from "@/components/collapsible-row";
import { Markdown } from "@/components/markdown";
import { RefText } from "@/features/review/ref-text";
import { baseName, contentImages, contentText, imageSrc } from "@/lib/content";
import { cn } from "@/lib/utils";

/**
 * A `<pr>` block (a PR's context in a message of a session from an earlier pi-code version) as a
 * card: `#N title`, state.
 */
function PrCard({ pr }: { pr: PrBlock }) {
  return (
    <CollapsibleRow
      nested
      data-testid="pr-card"
      icon={<GitPullRequestIcon />}
      label={
        <>
          <span className="shrink-0 font-mono text-link">#{pr.number}</span>
          <span title={pr.title} className="truncate">
            {pr.title}
          </span>
          <span className="shrink-0 text-meta text-muted-foreground">
            {pr.update ? `updated · ${pr.state}` : pr.state}
          </span>
        </>
      }
    >
      <pre className="mb-1 max-h-64 overflow-auto rounded-12 bg-card px-3 py-2 font-mono text-mono whitespace-pre-wrap">
        {pr.text}
      </pre>
    </CollapsibleRow>
  );
}

/**
 * An expanded `/skill:name` command as a row that expands to the skill's text. Ultraspawn's skill
 * takes the look of ultraspawn tool rows.
 */
function SkillCard({ skill }: { skill: SkillBlock }) {
  const ultraspawn = skill.name === "ultraspawn";
  const Icon = ultraspawn ? BotIcon : SparklesIcon;
  return (
    <CollapsibleRow
      nested
      data-testid="skill-invocation"
      icon={<Icon className={cn(ultraspawn && "text-ultraspawn")} />}
      label={
        <span title={skill.location} className={cn("truncate", ultraspawn && "text-ultraspawn")}>
          /skill:{skill.name}
        </span>
      }
    >
      <div className="mb-1 max-h-64 overflow-auto rounded-12 bg-card px-3 py-2">
        <Markdown text={skill.content} />
      </div>
    </CollapsibleRow>
  );
}

/**
 * A bubble on the column's right edge (`docs/design/09-ui-overhaul.md`, "User message"), as wide
 * as its text up to `--bubble-max`: image thumbnails, then a leading `<skill>` block (an expanded `/skill:name`)
 * as a skill card, then leading `<file>` blocks (attached text files) as collapsed rows that
 * expand to the file's content, then leading `<pr>` blocks (PR review's context) as PR cards,
 * then the text (content may be a string or a content array). Line and PR references in the text
 * are clickable.
 */
export function UserMessageView({
  message,
  pending = false,
}: {
  message: Pick<UserMessage, "content">;
  pending?: boolean;
}) {
  const { skill, files, prs, body } = splitUserMessage(contentText(message.content));
  const images = contentImages(message.content);
  const [zoomed, setZoomed] = useState<number | null>(null);
  return (
    <div
      data-testid="user-message"
      className={cn(
        "ml-auto flex w-fit max-w-(--bubble-max) min-w-0 flex-col gap-2 rounded-24 rounded-tr-8 bg-user-message px-4 py-3 text-prose text-foreground",
        pending && "opacity-70 motion-safe:animate-enter",
      )}
    >
      {images.length > 0 && (
        <div className="flex flex-wrap gap-1.5">
          {images.map((image, index) => (
            <button
              // biome-ignore lint/suspicious/noArrayIndexKey: images have no id
              key={index}
              type="button"
              onClick={() => setZoomed(zoomed === index ? null : index)}
              aria-label={`Image ${index + 1}`}
            >
              <img
                src={imageSrc(image)}
                alt={`Attachment ${index + 1}`}
                className={cn(
                  "rounded-12 object-cover",
                  zoomed === index ? "max-h-96 w-full object-contain" : "size-20",
                )}
              />
            </button>
          ))}
        </div>
      )}
      {skill && <SkillCard skill={skill} />}
      {files.map((file, index) => (
        <CollapsibleRow
          // biome-ignore lint/suspicious/noArrayIndexKey: file blocks have no id
          key={index}
          nested
          data-testid="file-attachment"
          icon={<FileTextIcon />}
          label={
            <span title={file.name} className="truncate">
              {baseName(file.name)}
            </span>
          }
        >
          <pre className="mb-1 max-h-64 overflow-auto rounded-12 bg-card px-3 py-2 font-mono text-mono">
            {file.text}
          </pre>
        </CollapsibleRow>
      ))}
      {prs.map((pr, index) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: PR blocks have no id
        <PrCard key={index} pr={pr} />
      ))}
      {body !== "" && (
        <div className="whitespace-pre-wrap break-words">
          <RefText text={body} />
        </div>
      )}
    </div>
  );
}
