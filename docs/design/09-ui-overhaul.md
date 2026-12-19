# UI overhaul

The web client's look and feel: tokens, typography, motion, the transcript (turns, tool rows, thinking, exploration groups, diff and file cards, density), the composer and its model picker. Decisions and rationale: [`../../maps/2026-10-10-ui-overhaul.md`](../../maps/2026-10-10-ui-overhaul.md). Where this document overlaps `03-web-client.md` or `05-desktop.md`, it takes precedence.

The visual reference is the mockup [`mockups/redesign.html`](mockups/redesign.html) (open it in a browser; keys 1–6 switch screens, P the palette, T the theme). Its comments document the token system and the alignment lines. The app takes its tokens, its palettes' accent family, its transcript components (bubble, prose, step lines, diff and file cards, live line, turn footer), its composer card and pill, and its phone shell (inbox, round-button headers, floating composer dock, session sheet, review page; [Phone shell](#phone-shell)); the mockup's desktop shell (sidebar, header, review pane) isn't built, and desktop keeps its own. Where the mockup and this document differ, this document wins.

## Design tokens

`src/index.css` defines the primitives on `:root`, phone values first and the desktop's from 64rem (Tailwind's `lg`, `DESKTOP_QUERY` in `lib/use-media-query.ts`), the shells' one breakpoint. Components read the variables, so a shared component has no phone and desktop branches of its own.

| Token | Phone | Desktop | Tailwind |
|---|---|---|---|
| Body: prose, user bubble, composer text (`--fs-body` / `--lh-body`) | 17 / 24px | 16 / 24px | `text-prose` |
| Step lines (`--fs-step` / `--lh-step`) | 15 / 20px | 14 / 20px | `text-step` |
| UI: buttons, menus, card headers | 14 / 20px | 14 / 20px | `text-sm` (Tailwind's own) |
| Meta: durations, chips, the turn footer (`--fs-meta` / `--lh-meta`) | 13 / 16px | 13 / 16px | `text-meta` |
| Micro: paths, diff counts (`--fs-micro` / `--lh-micro`) | 12 / 16px | 12 / 16px | `text-micro` |
| Mono: code, commands, file names (`--fs-mono` / `--lh-mono`) | 12.5 / 20px | 12.5 / 20px | `text-mono` |
| Round buttons (`--btn`), one-line rows (`--row-1`) | 44px | 36px | `size-(--btn)`, `min-h-(--row-1)` |
| Chips (`--chip-h`) | 36px | 32px | `h-(--chip-h)` |
| Two-line rows' padding (`--row-pad-y`, `--row-pad-x`): the phone inbox's rows only | 12, 16px | — | `py-(--row-pad-y) px-(--row-pad-x)` |
| Header height (`--header-h`): a round button with 12px above and below; the phone header | 68px | 60px | `h-(--header-h)` |
| Composer corner (`--composer-radius`), button padding (`--composer-pad`) | 24px, 4px | 16px, 8px | |
| Transcript rhythm: within a turn (`--tx-gap`), beside a step line (`--tx-step-gap`), between turns (`--tx-turn-gap`) | 20, 12, 32px | 12, 4, 24px | |
| Longest user bubble (`--bubble-max`) | the column less 44px | the same, at most 560px | `max-w-(--bubble-max)` |

Line boxes are multiples of 4. Every other size keeps to the 4px grid.

- **Radii:** 8, 12, 16 and 24px and full (`--r-8` … `--r-24`; `rounded-8`, `rounded-12`, `rounded-16`, `rounded-24`, `rounded-full`), nothing else in the transcript and composer. A surface nested in a padded one takes the outer radius less the padding (the files card's rows: 16 − 8).
- **Icons by context:** 20px in round buttons (`--ic-btn`), 16px in rows, steps and cards (`--ic-row`), 14px in chips and meta (`--ic-meta`).
- **Line anatomy:** a step line is inset by `--inset` (16px), its icon column 16px and the gap after it 12px (`--lead-span`, 28px), so icons sit 16px and labels 44px (`--label-col`) from the column's edge, the same lines as a card's header icon and text.
- **Touch targets:** rows and round buttons in the transcript and composer are at least 44px tall below 64rem; smaller controls (nested rows inside cards, the footer's Copy, the model chip, an attachment's remove button) extend their hit area to 44px with an empty `::after`, without changing their look (`PHONE_HIT_AREA`, `components/collapsible-row.tsx`, for the 32px ones). An open row's body paints over its trigger's extended area.
- **Motion:** `--ease` (`cubic-bezier(0.2, 0.7, 0.2, 1)`, `ease-standard`), `--t-fast` 150ms for hover fills, `--t-enter` 220ms for entrances, disclosures and chevrons.
- **Floating surfaces** (the composer, the slash menu, the model popover) take `--float-shadow` (`shadow-float`): a soft drop shadow, plus a hairline ring in light; dark has no ring.

The density preference ([Density](#density)) works on top: Balanced is the default the tokens are drawn for.

## Tokens

Neutral pairs hue-free surfaces with a subtle blue accent. The accent (`--brand`) marks what can be acted on or is live: the send button with a draft, the working dots, the Review changes button. Liveness also uses the shimmer, which sweeps from muted to foreground. Status colour is only for status and diffs. The other palettes ([Palettes](#palettes)) recolour the same tokens.

`src/index.css` sets shadcn's variables and adds the variables shadcn lacks (marked *new*), each exposed to Tailwind through `@theme inline` (`--color-<name>: var(--<name>)`). shadcn's `--accent` stays the hover fill; the accent colour is `--brand`. The tables below are neutral's values.

### Neutrals

| Role | Variables | Light | Dark |
|---|---|---|---|
| Page | `--background` | `oklch(0.992 0 0)` | `oklch(0.16 0 0)` |
| Docked sidebar | `--sidebar` | `oklch(0.956 0 0)` | `oklch(0.186 0 0)` |
| Review pane and its sticky file headers | `--surface-side` *new* | `oklch(1 0 0)` | `oklch(0.142 0 0)` |
| Title bars of the main column, the review pane and the docked sidebar | `--chrome-main`, `--chrome-side`, `--chrome-sidebar` *new* | `var(--background)`, `var(--surface-side)`, `var(--sidebar)` | same |
| Shared chrome: the installed app's window controls (`theme-color`) | `--surface-chrome` *new* | `var(--sidebar)` | `var(--sidebar)` |
| Surface: code blocks, the review pane's diffs | `--card` | `oklch(1 0 0)` | `oklch(0.142 0 0)` |
| Filled cards on the page: tool bodies, diff and file cards | `--fill` *new* | `foreground` at 4% over the page | `foreground` at 7% over the page |
| Raised surface: selected segment | `--secondary`, `--muted` | `oklch(0.95 0 0)` | `oklch(0.215 0 0)` |
| Popover, the composer card | `--popover` | `oklch(1 0 0)` | `oklch(0.2 0 0)` |
| User message bubble | `--user-message` *new* | `oklch(0.947 0.02 255)` | `oklch(0.25 0.022 255)` |
| Hover | `--accent` | `oklch(0.3 0 0 / 0.05)` | `oklch(0.96 0 0 / 0.045)` |
| Active sidebar row | `--sidebar-accent` | `oklch(0.55 0 0 / 0.09)` | `oklch(0.7 0 0 / 0.13)` |
| Hairline | `--border`, `--sidebar-border` | `oklch(0.3 0 0 / 0.11)` | `oklch(0.96 0 0 / 0.085)` |
| Strong hairline: popovers, inputs | `--input` | `oklch(0.3 0 0 / 0.17)` | `oklch(0.96 0 0 / 0.14)` |
| Chip and quiet fill: inline code, the model chip, quiet buttons, segmented track, the phone's round buttons | `--chip` *new* | `oklch(0.3 0 0 / 0.065)` | `oklch(0.96 0 0 / 0.075)` |
| Phone backdrop: behind the phone headers, the inbox and the transcript panel | `--canvas` *new* | `foreground` at 5% over the page | the page with 30% black |
| Phone cards on the backdrop: the inbox's tiles and groups | `--panel` *new* | the page | `foreground` at 4% over the page |
| Foreground | `--foreground` and every `--*-foreground` above | `oklch(0.21 0 0)` | `oklch(0.93 0 0)` |
| Secondary text: commands, sidebar rows | `--subtle-foreground` *new* | `oklch(0.32 0 0)` | `oklch(0.82 0 0)` |
| Muted: meta, labels | `--muted-foreground` | `oklch(0.49 0 0)` | `oklch(0.66 0 0)` |
| Faint: row icons, directories, timers, placeholders | `--faint-foreground` *new* | `oklch(0.63 0 0)` | `oklch(0.5 0 0)` |
| Solid foreground: primary buttons | `--primary`, `--sidebar-primary` / `--primary-foreground` | `oklch(0.21 0 0)` / `oklch(0.992 0 0)` | `oklch(0.93 0 0)` / `oklch(0.16 0 0)` |
| Focus ring | `--ring`, `--sidebar-ring` | `oklch(0.49 0 0)` | `oklch(0.66 0 0)` |

### Accent

| Token | Meaning | Light | Dark |
|---|---|---|---|
| `--brand` *new* | The accent fill: Send and Steer with a draft, the working dots | `oklch(0.52 0.085 255)` | `oklch(0.62 0.085 255)` |
| `--brand-foreground` *new* | Icons and text on `--brand` | `oklch(0.99 0.005 250)` | `oklch(0.99 0.005 250)` |
| `--brand-text` *new* | Accent as text (Review changes), 4.5:1 on the page and cards | `oklch(0.52 0.085 255)` | `oklch(0.7 0.085 255)` |
| `--brand-soft` *new* | Accent tint: the composer's focus ring | `--brand` at 12% | `--brand` at 20% |

`--brand-soft` is derived in `index.css` for every palette; the other three each palette sets, and its user bubble (`--user-message`) is a faint tint of the accent's hue.

### Colour

Status colours come in two shades: the fill (`--status-input`, `--status-done`, `--status-error`) for dots, bars, line backgrounds and icons, and a text shade (`--status-*-text`) that reaches 4.5:1 on the page, on cards and on filled cards (`--fill`, where diff counts sit) in every palette, light and dark. Soft tints (`--status-*-soft`) back alerts and icon discs. Amber means only "needs input".

| Token | Meaning | Light | Dark |
|---|---|---|---|
| `--link` *new* | Links, line references | `oklch(0.55 0.15 250)` | `oklch(0.7 0.1125 250)` |
| `--status-working` *new* | Working (neutral) | `var(--foreground)` | `var(--foreground)` |
| `--status-input` *new* | Needs input | `oklch(0.72 0.16 65)` | `oklch(0.8 0.15 75)` |
| `--status-input-text` *new* | Needs input, as text | `oklch(0.545 0.126 65)` | `oklch(0.8 0.15 75)` |
| `--status-error` *new*, `--destructive` | Failed, errors | `oklch(0.58 0.21 25)` | `oklch(0.69 0.19 22)` |
| `--status-error-text` *new* | Failed, as text | `oklch(0.56 0.21 25)` | `oklch(0.69 0.19 22)` |
| `--status-done` *new* | Finished | `oklch(0.62 0.14 160)` | `oklch(0.76 0.15 160)` |
| `--status-done-text` *new* | Finished, as text | `oklch(0.52 0.122 160)` | `oklch(0.76 0.15 160)` |
| `--status-input-soft`, `--status-done-soft`, `--status-error-soft` *new* | Tints: alerts, icon discs | the fill at 16% (error 14%) | the fill at 20% (error 18%) |
| `--status-idle` *new* | Idle | `var(--faint-foreground)` | `var(--faint-foreground)` |
| `--status-online` *new* | Connection live (the header's dot only) | `oklch(0.66 0.17 145)` | `oklch(0.74 0.17 145)` |
| `--diff-add` *new* | Added lines' bar and operator | `var(--status-done)` | `var(--status-done)` |
| `--diff-del` *new* | Deleted lines' bar and operator | `var(--status-error)` | `var(--status-error)` |
| `--diff-add-text`, `--diff-del-text` *new* | `+n`, `−m` in diff and file cards | `var(--status-done-text)`, `var(--status-error-text)` | same |
| `--diff-add-bg`, `--diff-del-bg` *new* | Diff viewer's changed line backgrounds | `diff-add` / `diff-del` at 10% over `--card` | same |
| `--diff-add-highlight`, `--diff-del-highlight` *new* | Diff viewer's changed words | `diff-add` / `diff-del` at 28% over `--card` | same |

The diff line backgrounds are tokens so a palette can set rows no tint of `diff-add` / `diff-del` reaches (Cursor's). Other tints use Tailwind opacity modifiers, not more tokens: the plain-patch fallback's lines `bg-diff-add/10` and `bg-diff-del/10`, the line-reference chip `bg-link/12`, the composer's selection `selection:bg-link/25`.

No component uses raw palette classes (`emerald-*`, `amber-*`, `red-*`, `green-*`, `blue-*`, `sky-*`); colour comes from these tokens:

| Where | Token |
|---|---|
| `+n −m` in diff and file cards | `diff-add-text` / `diff-del-text` |
| Review `+n −m`, diff viewer line backgrounds and bars, review "A" | `diff-add` / `diff-del` |
| `+n −m` in a tool row's meta, review "M", the status bar's and the side-pane toggle's dirty dots | `muted-foreground` |
| Needs input: sidebar dots, inbox status dots, the inbox's Needs you count and "Waiting for you" | `status-input` (dots), `status-input-text` (text and icons) |
| The context bar from 80% | `status-error` |
| A failed tool's verb, a non-zero exit code, run and assistant errors | `status-error-text` (errors on `status-error-soft`) |
| Review "R", the tree's user marker | `muted-foreground`, `foreground` |
| Subagent card "done" | `status-done` |
| Line references (`REF_COLOR`), links in tool bodies | `link` |
| Sidebar marks, inbox status dots, `/sessions` badges, attention | the status vocabulary (below) |
| Connection indicator | live: `status-online` dot; connecting, reconnecting: pulsing `status-idle` dot with its label; offline: `status-error` dot with its label |

### Syntax

Code blocks and the diff viewer share ten tokens: `--syntax-fg`, `-keyword`, `-string`, `-function`, `-comment`, `-number`, `-property`, `-variable`, `-type`, `-punctuation`. Neutral's are Vitesse Light, lightness-tuned to 4.5:1 on `--card` (3:1 for comments and punctuation), and Vitesse Dark.

### Palettes

Two independent choices, both in Settings: the theme (System, Dark, Light; next-themes puts `.dark` on `<html>`) and the palette, persisted as `palette` in `store/ui-prefs.ts` (`lib/palettes.ts`). Every palette has a light and a dark variant, so System keeps working.

| Palette | Light / dark | Primary, ring | Accent (`--brand`) | Ultraspawn |
|---|---|---|---|---|
| Neutral (default) | the tables above | foreground | muted blue | purple |
| Galaxy | cool off-white / navy-black | One UI blue, deepened for white text | `#3e91ff` | violet |
| macOS | system Light / Dark | systemBlue (fill deepened to selectedContentBackground) | systemBlue | systemPurple |
| Catppuccin | Latte / Mocha | mauve | mauve | pink |
| Tokyo Night | Day / Night | blue | blue | magenta |
| Cursor | the Cursor app's light / dark | foreground (ring blue) | blue | GitHub merged purple |
| Aurora | Polar day / Arctic night | spruce / aurora green | the primary | aurora magenta |
| Sumi | ink on washi / washi on ink stone | ai (indigo) | the primary | murasaki |
| Deco | porcelain / midnight | champagne gold (ring antique gold in light) | the primary | amethyst |
| Volt | daylight / graphite | electric lime (ring olive-lime in light) | the primary | magenta |
| Dusk | pale lavender / twilight | sunset coral (ring deeper coral in light) | the primary | orchid |

Aurora, Sumi, Deco, Volt, Dusk and Galaxy are our own designs; the others follow published themes.

- **Where.** `data-palette` on `<html>`, set by the app and, before first paint, by an inline script in `index.html` reading the saved preference. Palettes other than neutral live in `src/palettes.css`, imported after `index.css`. Selectors match `<html>` or any element inside it, so the Settings swatches (dots in `brand`, `link`, `status-done`, `ultraspawn` inside their own `data-palette`) show each palette's colours without repeating them. A palette's dark block sets every token its light block does: the light block ties with neutral's `.dark` in specificity and wins by order.
- **Surfaces.** Every palette lays out its regions as Cursor does (below), with popovers above the page; hover, hairlines, inputs, chips and the scrollbar are the palette's text colour at neutral's opacities. macOS follows the system: hue-free greys (page `#FFFFFF` / `#1E1E1E`), text at AppKit's label alphas flattened onto the page, and hairlines at its separator alpha (black / white at 0.1); its light page is already white, so its side surface and cards there are the page's white. Cursor is hue-free too, its surfaces taken from the app: page `#F9F9F9` / `#181818`, sidebar `#EDEDED` / `#1E1E1E`, and side surface and cards its review pane (`#FFFFFF` / `#141414`). The original palettes tint every surface faintly: Aurora snow / night sky (blue-violet, ≈275 / 280), Sumi warm washi / ink stone (≈85, near-grey), Deco blue porcelain / midnight navy (≈250 / 256), Volt cool white / graphite (≈250, near-grey), Dusk pale lavender / twilight purple (≈300 / 302).
  - **Regions.** Three UI regions each have their own surface, as in an IDE: the main content on `--background`, the docked sidebar on `--sidebar`, and the review pane and its sticky file headers on `--surface-side`, which `--card` (code blocks, tool bodies, the composer) shares. Every palette relates them as Cursor does, stepping the lightness L of its own page in the page's hue and keeping each surface's chroma: in light the sidebar is L − 0.036 and the side surface and cards L + 0.018, at most white (white has no chroma, and just under white chroma shrinks to stay in sRGB), so the sidebar sits under the page and the review pane over it; in dark the sidebar is L + 0.026 and the side surface and cards L − 0.018, so the sidebar sits over the page and the review pane under it. Each title bar takes its region's surface: `--chrome-main` (the conversation header, `ScreenHeader`) is the page, `--chrome-side` (`ScreenHeader` in the review pane, its tab bar) the side surface, and `--chrome-sidebar` (the docked sidebar's titlebar row) the sidebar, set once in `index.css` for every palette. The shared chrome, `--surface-chrome`, is the sidebar's: the installed app's title bar follows it through `theme-color` (`lib/theme-color.ts`, [web client](03-web-client.md)), so the window controls at the top left sit on the sidebar; with the docked sidebar collapsed it takes `--chrome-main`, matching the conversation header beside them. The surfaces alone set regions apart: title bars, the sidebar's top block, the Changes toolbar and file list have no bottom border; the hairlines left are the sidebar's right edge, the review pane's left edge and one between diff files.
- **Galaxy** follows Samsung's One UI: a navy-black page (`#0b0c12`) under a faint indigo glow (`--page-glow`, painted by the app shell's `bg-page`, and let through by a transparent main title bar, `--chrome-main`), raised navy-grey cards (`#1d1e28`; unlike the other palettes its cards sit above the page in dark), and a navy-tinted user bubble; in light a cool off-white page (`#f6f6fa`) with white cards. The accent is `#3e91ff` in both modes, its text shade deeper blue in light. With the docked sidebar collapsed, the window's chrome (`--surface-chrome`) takes the page's colour, since the title bar beside it has none.
- **Accent family.** Every palette, light and dark, sets `--brand`, `--brand-foreground` and `--brand-text`, and the text shades of its status colours (`--status-*-text`); `src/lib/palettes.test.ts` checks it. The accent is the palette's signature colour: its primary, or a blue where the primary is the foreground (Neutral, Cursor). Text shades keep the fill's hue and move its lightness until they reach 4.5:1 on the page, on cards and on `--fill`.
- **Primary.** Neutral's primary is the foreground. macOS fills `--primary` with systemBlue deepened to selectedContentBackground (`#0063E1` / `#0058D0`) so white text reads on it, and rings with systemBlue itself (`#0088FF` / `#0091FF`). The others tint `--primary`, `--ring` and `--sidebar-primary` with their signature colour, with `--primary-foreground` from the palette's base. Deco, Volt and Dusk keep a luminous primary in both modes (gold, lime, coral) and put their darkest ink on it instead of white; in light, where a bright ring would not show on the page, `--ring` is a deeper shade of the same hue (about 3.7:1 or more on the page) and `--sidebar-primary` stays bright. Semantics hold across palettes: needs input is yellow (systemOrange in macOS), errors red, done green or teal, online green, links blue or cyan, ultraspawn purple or pink. The original palettes keep the link off the primary: ice blue under Aurora's green, hanada (pale indigo-blue) under Sumi's ai, sapphire under Deco's gold, electric cyan under Volt's lime, sky blue under Dusk's coral. Sumi names its semantics after dyes (shu errors, matcha done, kincha needs input); Deco's are jewel tones (ruby errors, jade done, emerald online, amethyst ultraspawn); Volt's done is mint-teal and Dusk's errors raspberry, so neither reads as the primary.
- **Syntax** follows each palette's own editor theme (Catppuccin: mauve keywords, green strings, blue functions; Tokyo Night: magenta keywords, green strings, blue functions). macOS instead takes Apple's cool system colours, softened for code and with no warm hues: indigo keywords, lavender-purple types, mint strings, teal properties, cyan functions, blue numbers, a slate-grey comment, plain text for variables and the secondary label grey for punctuation. The original palettes: Aurora only the aurora's hues (violet keywords, magenta types, green strings, teal functions, ice-blue numbers and properties); Sumi mostly ink with muted dyes (ai keywords, murasaki types, matcha strings, kincha properties, iron-teal functions, shu numbers); Deco jewel tones (gold keywords, amethyst types, jade strings, champagne properties, sapphire functions, garnet numbers, slate-navy comments); Volt lime keywords, magenta types, mint strings, lavender properties, cyan functions, amber numbers, cool-grey comments; Dusk the sunset's spectrum (coral keywords, lilac types, golden strings, rose-violet properties, sky-blue functions, apricot numbers, mauve-grey comments). Keyword / type, string / property and function / number stay at least 0.08 apart in OKLab.
- **Contrast.** Values start from each palette's official colours (the originals' own picks); lightness moves where needed so that text, muted and subtle text, links, errors, ultraspawn, accent and status text and syntax reach 4.5:1 on the page and on cards (comments 3:1), as does `--primary-foreground` on `--primary`, and faint text matches neutral's ratio (about 3.4:1 light, 3.2:1 dark). Where a palette's body text sits near 4.5:1 (Tokyo Night Day), it moves to about 6:1 so muted and subtle text fit under it.

## Typography

The system font for UI and prose: SF Pro on Apple devices, whose text and display optical sizes read better at prose sizes than Geist, and Geist Sans (`@fontsource-variable/geist`) elsewhere; JetBrains Mono (`@fontsource-variable/jetbrains-mono`, upright and italic) for code, commands and search patterns, with Geist Mono (`@fontsource-variable/geist-mono`) as its fallback. File paths in tool rows are sans. Text renders with grayscale antialiasing (`antialiased` on `body`). Geist and the mono fonts are bundled, so text outside Apple devices looks the same everywhere. The service worker precaches their Latin subsets and caches the others (Latin Extended, Cyrillic, Greek, Vietnamese, symbols) on first use; offline, a subset never loaded falls back to the system font.

```css
--font-sans: -apple-system, BlinkMacSystemFont, "Geist Variable", ui-sans-serif, sans-serif;
--font-mono: "JetBrains Mono Variable", "Geist Mono Variable", ui-monospace, monospace;
```

Mono text keeps JetBrains Mono's ligatures (`=>`, `!==`, `->`, from its default-on `calt` feature) and has no letter-spacing: browsers turn ligatures off under any non-zero letter-spacing, so mono text is never tracked, and `code, kbd, pre, samp` reset `letter-spacing` to `normal` inside tracked text such as headings.

The type scale is in [Design tokens](#design-tokens): `text-prose` (17px on phones, 16px from 64rem), `text-step` (15 / 14px), `text-sm` (14px, Tailwind's own), `text-meta` (13px), `text-micro` (12px) and `text-mono` (12.5px), each with a line box on the 4px grid. `cn` (`lib/utils.ts`) knows them as font sizes, so a colour class never drops one. Markdown headings are relative to the text around them (1.33em, 1.13em, 1em). `text-[11px]` doesn't occur. Paragraphs are spaced 0.8em; list markers are faint; in assistant prose a top-level list's text sits on the step lines' label column (44px in).

## Icons

Icons are sized by context ([Design tokens](#design-tokens)): 20px in round buttons, 16px in rows, steps and cards, 14px in chips and meta. Lucide icons draw with a 1.5 stroke (in the 24-unit viewBox), set by one rule in `index.css` on `.lucide[stroke-width="2"]`, the library's default. Icons at 12px and below draw at 1.75, since a 1.5 stroke falls under a pixel there: a `size-2`, `size-2.5`, `size-3` or `size-[11px]` class, a badge's icons and unsized icons in `xs` / `icon-xs` buttons. An explicit `strokeWidth` prop other than 2 keeps its value: Send and Steer's `ArrowUp` uses 2.25. Icons from Streamdown and the diff viewer aren't lucide and keep their own drawing.

## Motion

- **Shimmer.** One utility, `shimmer`: a `background-clip: text` gradient (`muted-foreground` 0–40%, `foreground` 50%, `muted-foreground` 60–100%, 300% wide) sweeping across the text in a 1.6s linear loop. It marks live text only: running verbs, the live-status phrase, "Thinking", "Exploring".
- **Working dots.** `WorkingDots` (`components/working-dots.tsx`): three 4px `brand` dots bobbing in turn (`animate-dot`, 1.1s), exactly one 16px icon column wide. They replace the icon of whatever is live: a running tool row, a live thinking row, a running exploration group, the live-status row.
- **Entrance.** What the live turn adds (steps, cards, its footer) and a pending user message fade in and rise 6px (220ms on `--ease`): the message with `animate-enter`, the turn's additions with `enter-on-mount`, a transition from `@starting-style`, so what a turn already showed when it went live (a run continuing the last turn) doesn't fade in again. A pending message's committed copy replaces it without fading again.
- **Collapsible.** Opening and closing animates the height in 220ms on `--ease` (`tw-animate-css`'s `collapsible-down` / `collapsible-up` on `--radix-collapsible-content-height`); the chevron rotates 90° in the same time.
- **Reduced motion.** Under `prefers-reduced-motion: reduce` the shimmer is static `foreground` text, the working dots stand still, nothing fades in and collapsibles open without animation.
- Spinners are neutral (`muted-foreground`), used only for Working in dense lists and the status bar.

## Code and links

- Shiki highlights with one theme for light and dark (`lib/code-highlighter.ts`) whose colours are the `--syntax-*` tokens as `var()` strings, its scopes following Vitesse's; switching palette or theme restyles code without highlighting again. The diff viewer, always unified, highlights with the same Shiki theme (`components/diff/shiki-highlighter.ts`), and `components/diff/diff-theme.css` maps highlight.js classes onto the same tokens for the languages only highlight.js knows; it sits on `--card` rows (`--fill` inside a transcript diff card) with hairline borders and the `--diff-*-bg` / `--diff-*-highlight` line backgrounds; wrapped diff lines break between words where they can and hang, their continuation rows 2ch past where the line's code starts. The line-number gutter takes its row's background (`--card` for context, the code's `--diff-add-bg` / `--diff-del-bg` on changed lines) and stays sticky on the left; added and deleted lines carry a 3px `diff-add` / `diff-del` bar at the gutter's left edge. Context line numbers are dimmed to half opacity. In selectable diffs, on desktop fine pointers, the hovered line's number cell shows an add-to-chat button: an 18px `link` square with a 5px radius and a 12px white lucide `message-square-plus` (a mask), straddling the cell's right edge and centred on the line's first row. It is the cell's own `::before` / `::after`, so clicking or dragging it does what clicking the line number does; there is no tooltip, and it is hidden on selected lines and during a drag. Hunk rows (collapsed context, with the expand buttons) are an inset strip, 4px from the row's top and bottom and 8px from its sides, with an 8px radius, filled `foreground` at 5% over `--card`, with `muted-foreground` text on one line, cut with an ellipsis at the strip's end.
- Code blocks (Streamdown's `[data-streamdown="code-block"]`) sit on `--card` with a 12px radius and no border, under a 32px header (no rule below it) holding the language (12px muted) and a copy button; the body is `text-mono` (12.5 / 20px), inset 16px, scrolling horizontally.
- Inline code is told apart by its face: mono at 0.82em on a faint `--chip` tint, 8px radius.
- Tables have one hairline frame with an 8px radius (Streamdown's scroller, without its outer card) and their full height, scrolling only sideways when wide; cells are at the surrounding text's size.
- Links are `text-link`, underlined on hover.
- Line references in assistant text are mono chips in `text-link` on `bg-link/12`; in user messages and the composer's mirror they are `text-link` text (the mirror must keep the textarea's metrics).

## Layout

The transcript and the composer area share one column: `mx-auto w-full max-w-[46rem]` (736px), with `px-4` below 1024px and `px-6` from 1024px, on phone and desktop alike. With the review pane open the column fits the space left beside it. The header spans the full width up to the activity rail. Turns are `--tx-turn-gap` apart (32px on phones, 24px on desktop), as is a user message from what follows it; within a turn, blocks beside step lines are `--tx-step-gap` apart and the files card `--tx-gap` below the text.

Desktop title bars (the conversation header, every `ScreenHeader`) are 40px rows under the top safe area, with 12px inline padding; the activity rail's empty top cell and the docked sidebar's titlebar row take the same 40px, so the row runs level across the window, and the collapsed sidebar's toggle sits 4px from the top, level with the header's 32px buttons. Under Window Controls Overlay they take `env(titlebar-area-height, 2.5rem)` instead.

The docked sidebar is 280px wide, its scroll area inset 12px. Conversation rows are 28px tall; top-level group headers (Active, folders, repos) sit 20px below the group above, nested checkout headers 6px. In Active rows the title has priority over the project label after it: the label (12px `muted-foreground`) is at most 30% of the row and shrinks first, truncating down to 40px, before the title truncates.

With a fine pointer (`pointer-fine:`), a row's age and its `×` share one trailing slot (at least 24px wide): the age shows by default, and the `×` covers it, the age hidden, while the row is hovered, holds keyboard focus (`:focus-visible` inside it) or is the current row. The `×` stays focusable while hidden, so Tab reaches it from the row. On coarse pointers the `×` sits after the age on every row.

On desktop the activity rail is a 44px column at the right edge (`--surface-chrome`, with a `border-l` hairline below its title-bar cell): an empty cell the height of the header row, then 32px ghost icon buttons (Changes, Files, Tree) in `muted-foreground`; the one whose tab the review pane shows sits on `--sidebar-accent` in `foreground`, like the active sidebar row. Tooltips open to the left. Details in [`07-code-review.md`](07-code-review.md), "Desktop pane".

### Conversation outline

On desktop, `ConversationOutline` (`features/conversation/conversation-outline.tsx`) lists the conversation's prompts in the transcript's right margin, like a docs site's "On this page":

- **Items:** one button per prompt of the active branch, the pending one last: the first non-blank line of its text after attached `<file>` blocks (`promptTitle`), 12px `muted-foreground`, truncated with the line as `title`. Prompts without text (images only) are left out; with fewer than two items there is no outline. No heading.
- **Look:** 14rem wide, 1rem past the column's outer edge, behind a left `--border` hairline. The current item is `foreground` with a `foreground` accent on the hairline; the others turn `foreground` on hover.
- **Placement:** absolutely positioned beside the transcript column, inside the scroller, so the wheel over it scrolls the transcript. It sticks 2rem below the scroller's top and is at most the scroller's height less 4rem (`100cqh`), scrolling on its own past that and keeping the current item in view.
- **When:** the scroller is a size container on desktop (`@container-size`) and the outline shows from 78rem of its width (`@min-[78rem]`), where the margin holds it beside the 46rem column; so the review pane, by narrowing the transcript, hides it. Not rendered on phone: containment would make the scroller the containing block of the phone's fixed selection bar.
- **Current:** the last prompt whose top is above a third of the scroller's height; once scrolled to the end, the last one whose top is in view. A passive scroll listener and a `ResizeObserver` on the scroller measure in an animation frame, skipped while the outline is hidden (`checkVisibility()`), binary-searching the prompts' tops (`data-prompt-id` on each user message).
- **Jump:** a click smooth-scrolls (instantly under reduced motion) so the prompt's top sits 16px below the scroller's top, through `useStickToBottom`'s `scrollTo`: an upward jump stops following live at once, as a scroll up does; a jump that stays at the bottom keeps following.
- **Accessibility:** `<nav aria-label="Conversation outline">` holding a list of buttons; the current one has `aria-current="true"`.

## Status vocabulary

One word and one colour per state, everywhere. Among agent states green is only Finished (`status-done`); the connection's own green, `status-online` (a purer, yellower hue), marks the header's live dot and nothing else. `agentStatus(agent, pending)` (`lib/agent-status.ts`) takes the first match:

| Status | When | Colour | Sidebar mark | `/sessions` badge icon |
|---|---|---|---|---|
| Needs input | `attention: "input"`, or `status: "awaiting_trust"` | `status-input` | dot | `MessageCircleQuestion` |
| Working | the row's resume or restart is in flight, `status: "starting"`, or `isStreaming` | `status-working` | spinner | spinner |
| Failed | `attention: "failed"` | `status-error` | dot | `CircleX` |
| Finished | `attention: "finished"` | `status-done` | dot | `CircleCheck` |
| Closed | no agent (a session row), or `status: "exited"` | — | none | `CircleDashed` (muted) |
| Idle | otherwise: pi runs, nothing to report | `status-idle` | dot | `Circle` (muted) |

`components/agent-status.tsx` renders it:

- **`StatusMark`** (sidebar, dense): the spinner or a 7px dot, labelled with the word (`aria-label` and `title`); it is the row's only status or attention mark. A collapsed sidebar group's header shows its hidden rows' marks ([`05-desktop.md`](05-desktop.md), "Sidebar").
- **`StatusBadge`** (`/sessions`, roomy): icon plus the word, on session rows held by an agent.
- **`StatusDot`** (the phone inbox's rows, the session sheet): the mark in a 16px lead column: an 8px `brand` dot pulsing a halo (`halo`: a disc behind the dot scaled and faded, on the compositor; still under reduced motion) for Working, an 8px `status-input` dot with a 4px `status-input-soft` halo for Needs input, a `status-error` dot for Failed, a 12px `status-done` check for Finished (so green and amber are never the only difference), a hollow `faint-foreground` ring for Idle and Closed.
- **Phone conversation header:** the working dots before `repo · branch` while the agent works; the session sheet reads "Working · 2m 13s".
- **Conversation header** (from 640px): "Working · 2m 13s" in `shimmer` beside the connection dot in the same cases, timed from the run's `agent_start` (`selectWorking`, `selectRunStartedAt`).

## Transcript

### Turns

The transcript is a list of turns. `selectTurns` (`store/turns.ts`, memoized on the active branch) splits the active branch at each user message; entries before the first one form a turn without a user message.

```ts
interface Turn {
  id: string;                 // the user entry's id; "start" for the leading turn
  user?: UserMessageEntry;
  steps: Step[];
}

type Step =
  | { kind: "text"; key: string; text: string }            // non-empty assistant text block
  | { kind: "thinking"; key: string; text: string; redacted: boolean; startedAt?: number; endedAt?: number }
  | { kind: "tool"; key: string; toolCallId: string; toolName: string; args: unknown }
  | { kind: "stop"; key: string; message: AssistantMessage } // error, aborted or truncated notice
  | { kind: "entry"; key: string; entry: SessionEntry };    // anything else entryView describes
```

- Tool results produce no step; `ToolCallSlot` pairs each call with its result by `toolCallId`.
- `entryView(entry)` (`transcript/entry-view.ts`) says which other entries show and as what (`!cmd` runs, displayed custom messages, compaction and branch summaries, model and thinking level changes); `selectTurns` makes their steps and `renderEntry` renders them from it.
- A rebuilt turn whose entries are the same objects as before keeps its identity, so a commit re-renders only the turn it lands in.
- **The live turn** is the last turn while `live.run.active`. Its steps (`useLiveSteps`, `transcript/live-steps.ts`) continue with the streaming message's blocks (thinking blocks carrying `startedAt` / `endedAt`, tool calls with their raw `argsText`) and the orphan tool runs. A `pendingUser` starts a new live turn with that message at 70% opacity. Committed turns render as memoized `TurnView`s; only the live turn subscribes to live state, so token deltas re-render only it.
- **The final text** is the run of text steps after the turn's last thinking or tool step. A turn ending in a tool call has none.
- `!cmd` runs in flight render after the turns. A `!cmd` row shows its command, then its exit code when non-zero (`status-error`).

### User message

A bubble on the column's right edge: `--user-message` (a faint tint of the palette's accent) without a border, 24px radius with an 8px top-right corner, 12px × 16px padding, `text-prose`; as wide as its text, at most `--bubble-max` (the column less 44px, so the longest starts on the step lines' label column; at most 560px on desktop). Image thumbnails (12px radius) and attached-file rows sit inside it. Assistant replies are bare `text-prose`, no bubble.

### Collapsible

`CollapsibleRow` (`components/collapsible-row.tsx`), on Radix Collapsible (`components/ui/collapsible.tsx`), is the transcript's only disclosure; the sidebar's group headers use the same Radix Collapsible and motion ([`05-desktop.md`](05-desktop.md), "Sidebar"); `<details>` doesn't occur.

- **Step line:** a borderless row `--row-1` tall (44px on phones, 36px on desktop), the full column width, inset 16px (`--inset`), at `text-step` in `muted-foreground`: a 16px icon column in `faint-foreground`, the label, then on the right the tail (a `text-meta` duration) and a 16px chevron, always shown. Hovered (where the pointer can hover) and pressed it fills `--accent` with a 12px radius.
- **Nested** (`nested`): inside a card or bubble (attachments, subagent calls, sub-sections of tool bodies) a row is 32px tall (28px on desktop) at `text-sm`, without the inset; its hit area still reaches 44px on phones.
- **Content:** animated as in Motion. Bodies span the column; a body of text (thinking) starts on the label column.
- A row without a body has no chevron and doesn't toggle.
- Users: tool rows, exploration groups, thinking, the "Worked" row, user attachments, summary dividers, `!cmd` output, and, nested, the sub-sections inside tool bodies (web results, subagent output, generic arguments, MCP results, custom messages).

### Tool rows

`ToolRow` (`tools/tool-row.tsx`) renders every tool call, nested subagent calls included:

```
[icon] Verb  target  meta                                  1.2s ›
```

- **Icon:** 16px lucide, `faint-foreground`; the working dots while the call runs or streams (an ultraspawn row keeps its icon).
- **Status:** `toolStatus` (`store/tool-status.ts`): the committed result's, else the live run's, else streaming while the assistant streams the arguments. A call with none of these is running while the run is active if it's in the live turn (the branch's last turn, or the streaming message once a pending user message starts a new one); one left unanswered in an earlier turn (an aborted message) is done. Exploration groups and the live-status row use the same function.
- **Verb:** weight 500, `subtle-foreground`. Running or streaming: present tense with `shimmer`. Done: past tense, quiet. Failed: the icon becomes `CircleAlert` in `status-error` and the verb turns `status-error-text` ("Edit failed").
- **Target:** a path is its basename in `subtle-foreground` followed by its directory in `faint-foreground` (directory hidden below 1024px; relative to the conversation's folder when inside it); a command or pattern is `text-mono` in `muted-foreground`, a command's leading `cd <dir> &&` (or `;`) left out of it: the dir shows before the command in `faint-foreground`, relative to the conversation's folder, and not at all when it is that folder; other text is `foreground`. Truncated with an ellipsis.
- **Meta:** `muted-foreground`, tabular numbers, `+n −m` included (colour is kept for diff and file cards). A failed call appends the first line of its error.
- **Duration:** `faint-foreground` `text-meta` in the tail: committed calls use `toolResult.durationMs`, live ones `ToolRun.durationMs`, running ones the elapsed time since `ToolRun.startedAt`; none when unknown.
- **Body:** the renderer's `Body` in a filled card: `--fill`, 16px radius, 12 × 16px padding, without nested boxes. `read` code fills it edge to edge (no inner frame or header; the copy button shows on hover); `bash` is one terminal surface in `text-mono`: the command after a faint `$`, the output in `subtle-foreground`, then `exit N` (faint, `status-error-text` when non-zero). A finished call with neither a result nor a partial result (never executed) has no body. A call with a curator URL shows its Review button under the row while collapsed, on the label column.
- **Open by default:** in Detailed; in Balanced only `bash` and the fallback renderer, while they run (`expandWhileRunning`), so a passing command ends collapsed. A failed call stays collapsed, its error's first line in the meta.
- **Diff cards:** a finished `edit` or `write` with a patch isn't a row but a diff card ([Diff cards](#diff-cards)); the renderer says so through `diff()`.

Each renderer describes its row through `label()`:

```ts
interface ToolLabel {
  icon: LucideIcon;
  verb: string;                                       // from props.status
  target?: { kind: "path" | "code" | "text"; text: string };
  meta?: ReactNode;
}

interface ToolRenderer {
  label(props: ToolRendererProps): ToolLabel;
  Body: ComponentType<ToolRendererProps>;
  /** Balanced: expanded while running. bash and the fallback renderer only. */
  expandWhileRunning?: boolean;
  /** A finished call's change to a file (edit, write): shown as a diff card instead of a row. */
  diff?(props: ToolRendererProps): { patch: string; path: string } | undefined;
}
```

| Tool | Icon | Running | Done | Failed | Target | Meta |
|---|---|---|---|---|---|---|
| `read` | `FileText` | Reading | Read | Read failed | path | `:a-b` when `offset`/`limit` are given |
| `bash` | `SquareTerminal` | Running | Ran | Command failed | command, first line, without a leading `cd <dir> &&` | `exit N` when non-zero |
| `grep` | `TextSearch` | Searching | Searched | Search failed | `/pattern/` | `· N matches` |
| `find` | `FileSearch` | Finding | Found | Find failed | pattern | `· N files` |
| `ls` | `FolderOpen` | Listing | Listed | List failed | directory path | `· N entries` |
| `edit` | `FilePen` | Editing | Edited | Edit failed | path | `+n −m` |
| `write` | `FilePlus` | Writing | Wrote | Write failed | path | `· N lines` |
| `spawn` | `Bot` | Running | Ran | Agents failed | `N agents` | progress (`step 2 running`, `2/3 done`…) |
| `web_search` | `Globe` | Searching web | Searched web | Web search failed | `"query"`, or `N queries` | `· N sources` |
| `fetch_content` | `Link` | Fetching | Fetched | Fetch failed | the page title, else the URL, or `N URLs` | |
| `source_check` | `Globe` | Checking | Checked | Check failed | the claim | `· N sources` |
| `get_search_content` | `Globe` | Getting content | Got content | Get content failed | title, URL or selector | |
| `mcp` and MCP namespace tools | `Plug` | Calling | Called | Call failed | `server · tool` (mono) | |
| anything else | `Wrench` | tool name | tool name | `<name>` failed | first string argument | |

`spawn` lists its agents in the body, divided by hairlines rather than boxed; each agent's nested tool calls are nested `ToolRow`s without a body, labelled from their arguments and, when the agent's messages hold their result, its state.

### Diff cards

`DiffCard` (`tools/file-edits.tsx`) shows a finished, successful `edit` (its `details.patch`) or `write` (its content as an all-added patch):

- **Card:** `--fill`, 16px radius. The header, `--row-1` tall and inset 16px: the tool's icon (16px, `muted-foreground`), the file's basename (`text-mono`, weight 500), its directory relative to the conversation's folder (`text-micro`, faint, truncated), and on the right `+n −m` (`text-micro` mono in `diff-add-text` / `diff-del-text`, a zero side left out).
- **Patch:** the selectable diff viewer, flush with the card, its rows on `--fill` and its changed lines tinted over it (`diff-add` / `diff-del` at 12%) with the 3px bar; long lines wrap and hang. As a long session holds one card per edit, it is mounted only while the card is within a screen of the transcript's view (`useNearViewport`, one shared `IntersectionObserver` on the transcript's scroller) or while a phone line selection is pending, which unmounting would clear; otherwise a block of its last height stands in (before it first mounts, a row per line and per hunk header). A pending phone line selection survives opening and closing the preview, whose lines are the full patch's.
- **Spacing:** the turn (`StepView`) spaces a step holding a diff card as it spaces text, and keeps the block gap between the two; the card itself carries no margins.
- **Preview:** a patch of more than 12 lines shows its first 8 (`previewPatch`, `components/diff/parse-patch.ts`, which cuts the hunk and recounts its header), then a "Show full diff · N lines ›" row (label on the label column, `text-meta` muted) that opens the rest in place and becomes "Show less". Detailed opens it from the start; toggling it follows the density rule for rows. No review view shows one call's patch (the Changes tab shows the working tree), so it opens inline.

### Thinking

- **Live** (a streaming block not yet done): a row with the working dots reading "Thinking" with `shimmer`; while collapsed, one faint line under it, on the label column, shows the latest line of the thought, truncated.
- **Done:** a `Lightbulb` row, "Thought" with the muted meta "for 12s" when the duration is known: the streaming block's `startedAt` and `endedAt`, else `thinkingMs` for a committed block (whole seconds, at least 1s; `1m 4s` from a minute). Otherwise "Thought".
- **Body:** `text-sm` `muted-foreground`, not italic, on the label column and ending where the tail does.
- **Redacted:** "Thought (redacted)", no body. An empty, finished block renders nothing.

### Exploration groups

`groupSteps(steps)` (`features/conversation/transcript/grouping.ts`) folds exploration into one row:

- **Exploration calls:** `read`, `grep`, `find`, `ls`, `web_search`, `fetch_content`, `source_check`, `get_search_content`.
- Two or more consecutive exploration calls form a group, with the thinking steps between two of them. A lone call stays a plain row; thinking before the first call or after the last stays outside.
- Anything else ends the group: visible text, any other tool (`edit`, `write`, `bash`, `spawn`, `mcp`, others), entries and stop notices. A failed exploration call breaks out as its own row.
- **Done:** `Compass` icon, "Explored" with the muted meta "3 files, 2 searches, 1 web search": `read` counts files, `grep` and `find` searches, `ls` listings, `web_search` and `source_check` web searches, `fetch_content` and `get_search_content` pages; zero counts are left out.
- **Running** (a child running or streaming): the working dots and "Exploring · Reading foo.ts" with `shimmer`, from the running child's verb and short target (basename, pattern or query).
- The body holds the children's rows, indented 28px so their icons sit on the group's label column. A collapsed group shows its children's curator Review buttons under it. The group's key is its first child's, so it keeps its open state while it grows.

### Density

One persisted preference, `density: "compact" | "balanced" | "detailed"` (`store/ui-prefs.ts`, storage key `pi-code:ui-prefs`, version 2), default Balanced. Version 0's `toolsExpanded: true` migrates to Detailed, `false` to Balanced; version 1's experimental region-surface palettes migrate to the palettes they extended (neutral, macOS, Deco).

| | Compact | Balanced | Detailed |
|---|---|---|---|
| Finished turn | User message; one "Worked for 2m 14s" row (collapsed) holding the turn's thinking, tool and non-final text steps; the final text and the remaining steps; footer | Every step; exploration grouped; every row collapsed | Every step; no grouping; every row expanded, thinking included |
| Live turn | User message, the streaming text, the live-status row | As finished; running `bash` and fallback-renderer rows expanded while running, collapsed when done | As finished |
| Diff cards | In the "Worked" row | A preview of a long patch | The whole patch |
| Footer | Without the duration | Full | Full |

- **"Worked" row:** `ListChecks` icon, the verb in `muted-foreground` at weight 500, the turn duration (see Turn footer; "Worked" alone without one). Expanded, it shows the folded steps as Balanced does. A turn with nothing to fold has no "Worked" row.
- **Local override:** toggling a row keeps its state until the density changes, which resets every row.
- **Header:** a density dropdown: `ListCollapse` icon, the current level's name (from 1024px) and a chevron. The menu, "Transcript density", lists Compact ("Finished turns fold into ‘Worked for …’"), Balanced ("Every step, exploration grouped") and Detailed ("No grouping, everything expanded"), the current one checked.
- **Settings:** a "Transcript density" section with the same three choices.

### Live-status row

The last line of the live turn, a step line: the working dots, a `shimmer` phrase and, on the right where the rows' durations end (the chevron's slot left empty), a faint elapsed timer: "Running pnpm test … 42s". It shows while the run is active or a compaction or retry is pending, and:

- in Compact, always;
- in Balanced and Detailed, only when no row above shimmers: no tool call running or streaming (by `toolStatus`), and no live thinking block.

The phrase is the first match of: "Compacting context"; "Retrying 2/3 · {errorMessage}"; "Thinking" (a live thinking block); the running tool's present verb and short target ("Reading foo.ts"); "Working". `selectLiveActivity` (`store/tool-status.ts`) picks the case, with the running call for the tool case; `LiveStatusRow` words it through the tool renderers. The timer counts from `live.run.startedAt`, every second, and is absent without it. A run error shows under the turn as an alert in `status-error-text` on `status-error-soft`, 12px radius.

### Changed files

Under each finished turn that changed files (never the live turn), above the footer, a card (`FilesCard`, `transcript/turn-footer.tsx`): `--fill`, 16px radius, 8px padding, so its rows' contents sit on the same 16 / 44px lines as a diff card's.

- **Files:** the distinct paths of the turn's successful `edit` (counts from `details.patch`) and `write` (line count as additions) calls, in the order first changed (`TurnStats.files.list`).
- **Header:** `GitCompare`, "Changed files" (weight 600), the folder every file shares when they share one (`text-micro`, faint), and on the right the turn's `+n −m`.
- **Rows:** `--row-1` tall, 8px radius: a status letter in the icon column (`M` for a file edited, `W` for one only written, since pi can't say whether a write created the file; mono `text-micro`, muted), the basename (`text-mono`), its folder when the files don't share one, and `+n −m`. The first five; past them, one row "N more files".
- **Review changes ›:** a `--row-1` button, `--accent` fill, `brand-text`. It, the rows and "N more files" open the Changes tab: the review pane's on desktop (`openPane(agentId, "changes")`), `/agents/$agentId/diff` on phones (`useOpenChanges`, `features/review/open-reference.ts`).

### Turn footer

One `text-meta` `faint-foreground` line under each finished turn with an assistant message (never the live turn), "2m 14s · $0.42 Copy":

- **Duration** (not in Compact): from the user message's `timestamp` to the last assistant message's `timestamp + durationMs` (`durationMs` counted as 0 when absent). Absent without a user message.
- **Cost:** the sum of the turn's assistant `usage.cost.total` plus its `spawn` results' usage (`subagentCost`), formatted as the status bar's cost.
- **Copy:** a quiet pill (copy icon and "Copy") that copies the final text as markdown (text blocks joined by a blank line); always shown; absent without final text.

## Composer

```
┌ composer card ────────────────────────────────────────────────────┐
│ attachments                                                       │
│ textarea (text-prose, auto-growing)                               │
│ (+) (✦ Opus 5 · High ⌄)                             Queue  (↑)    │
└───────────────────────────────────────────────────────────────────┘
  folder  ⎇ branch ●                               ▮▮▯▯▯ 38%   $1.24
```

- **Shell:** `Composer`'s `variant`: `"card"` (desktop, and the phone's expanded composer) or `"pill"` (the phone's resting composer, [Phone shell](#phone-shell)). The pill is one fully rounded row padded `--composer-pad`: attach, a one-line textarea (24px, no wrapping, the placeholder truncated), and the send slot (Send, or Stop while running with an empty draft); no model chip and no attachments. Both variants keep the same textarea element, so switching between them keeps focus and the caret, and the corner animates. The card is a raised, floating surface: `--popover`, `--composer-radius` (24px on phones, 16px on desktop), `shadow-float` (no border in dark, a hairline ring in light); focused, a 1.5px `brand-soft` ring joins the shadow. The textarea is `text-prose`, inset 16px.
- **Bottom row** (padded `--composer-pad`): on the left attach, a round `--btn` button on `--chip` with a 20px `Plus` ("Attach file"), and the model chip; on the right the send buttons. The chip truncates first.
- **Send** (idle) and **Steer** (running): round `--btn`, `ArrowUp`. Quiet (`--chip`, `muted-foreground` icon) while there's nothing to send; with text or attachments, and pi ready, the accent (`brand` fill, `brand-foreground` icon). `data-tone` is `quiet` or `accent`.
- **Running:** with an empty draft, Stop alone on the right: quiet, round, a 12px square. Once the draft has text or attachments, Stop gives way to Queue (a `--chip` pill `--btn` tall) and Steer, so Stop never sits beside a loud button; clearing the draft brings it back, and Escape in the composer stops the run either way.
- **Stop & edit** sits at the end of the queue display while the queue is non-empty.
- Steer sends `prompt` with `streamingBehavior: "steer"`, Queue with `"followUp"`, Stop `abort`, Stop & edit `clear_queue` then `abort` (restoring the queued texts). Keys: Enter sends (steers while running), Alt+Enter queues, Escape stops a run, Shift+Enter is a newline, Enter is a newline on touch.
- **Prompt history:** Up in an empty composer recalls the newest prompt of the active branch (`selectPromptHistory`: user text without `<file>` blocks, bash commands as `!cmd` / `!!cmd`, consecutive duplicates collapsed), caret at its start, and with the caret at the start of a recalled prompt steps to the previous one; Down with the caret at the end recalls the next one, caret at its end, and past the newest empties the composer (`Draft.historyIndex`). A draft disables both, so it is never replaced. Elsewhere in the text the arrows move the caret natively first. Edits to a recalled prompt are dropped on the next step; the slash menu takes the arrows while open.

### Model picker

`ModelPicker` (`features/conversation/model-picker.tsx`): one chip, `{model name} · {level}` ("Opus 5 · High"; "No thinking" for `off`; the model name alone for models without `reasoning`): `--chip-h` tall, full radius, on `--chip`, `text-meta` in `subtle-foreground` between a 14px `Sparkles` and a chevron; the name truncates first. Disabled until pi is ready.

- **Desktop:** a 300px popover above the chip (16px radius, `shadow-float`), aligned to its end: a searchable cmdk list ("Search models") of `get_available_models` grouped by provider (`groupModels`), the current model checked; choosing one sends `set_model` and closes. For reasoning models, a "Thinking" segmented control of `get_available_thinking_levels` sits at the bottom; choosing a level sends `set_thinking_level` and keeps the popover open. Escape closes.
- **Phone:** the button opens the model bottom sheet, which shows the same thinking segmented control at its bottom for reasoning models.
- `/model` and `/thinking` keep their sheets.

### Status bar

Desktop only; on phones the session sheet holds the same. 12px `faint-foreground`, one line: folder, branch with the dirty dot (`muted-foreground`), then on the right the context bar with its percentage and the cost with `(sa $x)`; extension `setStatus` chips below. The context bar is `muted-foreground`, `status-error` from 80%. The context bar and cost open the stats sheet. The session name (in the header), the model and the thinking level (in the picker) aren't in it.

## Phone shell

Below 64rem every screen takes the phone shell's chrome (`features/phone`; behaviour in [`03-web-client.md`](03-web-client.md), "Phone shell"). The shared components inside keep their tokens; the shell sets only layout:

- **Backdrop and panels:** screens sit on `--canvas` under the palette's glow (`bg-canvas-page`), which the browser's toolbar takes too (`--surface-chrome` below 64rem). The transcript and the review page's view sit on the page (`--background`) in a full-bleed panel with 24px top corners, whose top 16px fade content scrolling under it (a sticky gradient, not a mask, so the corners stay); the inbox's tiles and groups on `--panel`, 24px radius.
- **Header** (`PhoneHeader`, `--header-h`, 68px): 44px round buttons (`RoundButton`, `--chip`, 20px icons) 16px from the edges, under the top safe area; the title 17 / 20px semibold 4px past the back button, a 13px muted subtitle under it.
- **Inbox:** the large title 30 / 36px semibold with its 13px summary line on the title's edge; 96px tiles 12px apart (16px padding, a 32px icon disc, the 15px label under it, the 24px count on its baseline); section labels 13px semibold muted, 24px above their card and 8px over it, their 14px icon on the rows' status column; two-line rows (`ConversationRowContent`): `--row-pad-y` / `--row-pad-x` (12 / 16px), the title 17 / 20px medium, the 13px meta line 4px under it, inset hairlines from the title column.
- **Composer dock:** 16px from the sides and 12px above the bottom safe area; the fade under it runs from transparent, 32px above the dock, to the surface beneath 24px lower. The transcript's bottom padding and the fade follow the measured dock: the `dock-space` utility (`index.css`) sets `--dock-bottom` and `--dock-space` from `--dock-h`, the resting pill's height until measured, so the inbox's pill uses the same values. The queued-messages chip is `--chip-h` tall on `--popover` with `shadow-float`.
- **Bottom sheets:** `--popover`, 24px top corners, a top highlight and a soft upward shadow, a 36 × 4px grabber, 16px over the bottom safe area, a plain scrim (black at 30% light, 60% dark). The session sheet: a 20 / 28px semibold title, 13px meta lines (glyph on the lead column 32px in, text at 60px), the context meter 40 × 4px (`muted-foreground`, `status-error` from 80%), and actions in a `--chip` card with a 16px radius: 48px rows at body size, inset hairlines, › in `faint-foreground` on rows that go to another page, `status-error-text` for Delete and Stop run.
- **Review page:** the tabs as a segmented control (a `--chip` track, the selected tab on `--popover`) beside the text size and Refresh buttons.

## Protocol: timing in `reduceLive`

`reduceLive` records timing from the pi event's `receivedAt` (the server's clock), so snapshots carry it and a reload mid-run keeps it; without `receivedAt` the fields stay absent.

```ts
type StreamingBlock =
  | { type: "text"; text: string; done: boolean; startedAt?: number; endedAt?: number }
  | { type: "thinking"; text: string; done: boolean; startedAt?: number; endedAt?: number }
  | { type: "toolCall"; id: string; name: string; argsText: string; call?: ToolCall; startedAt?: number; endedAt?: number };

interface ToolRun {
  // …
  startedAt?: number;   // tool_execution_start
  durationMs?: number;  // tool_execution_end
}

interface LiveRun {
  // …
  startedAt?: number;   // agent_start
}

interface LiveState {
  // …
  /** Thinking durations by thinkingKey(assistantMessage.timestamp, contentIndex), the latest 500; outlives runs. */
  thinkingMs: Record<string, number>;
}
```

- **Blocks:** `startedAt` when the block is created (its `*_start`, or the delta that creates it), kept through deltas; `endedAt` at its `*_end`.
- **Tool runs:** `startedAt` at `tool_execution_start`, kept through updates and the end; `durationMs` at `tool_execution_end`, from the event's `durationMs`, else `receivedAt − startedAt`.
- **Run:** `startedAt` at `agent_start`; settling drops it with the rest of the run.
- **Thinking durations:** at `thinking_end`, `endedAt − startedAt` is stored in `thinkingMs` under `thinkingKey(timestamp, contentIndex)` (exported by `@pi-code/protocol`: `"${timestamp}:${contentIndex}"`) of the streaming message and the block. Settling keeps it, so a committed block looks up its duration by the same key from its message's `timestamp` and its index in `content` (the web's step keys are built with it too). It keeps the latest `MAX_THINKING_DURATIONS` (500) entries, dropping the oldest by insertion order, and lives as long as the agent's live state on the server: reloads keep it, and only a restart of the pi process or the server loses it.
- The web store fills fields a snapshot lacks from `initialLiveState()` on hydrate, so a client newer than the server it talks to still gets every field.
- Committed calls use `ToolResultMessage.durationMs` and turns use `AssistantMessage.durationMs` (both absent on legacy messages). `packages/protocol` is typed against pi `1.4.0`, which has these fields and `tool_execution_end.durationMs`.
- Every field derives from the event alone, so a snapshot at any `seq` plus the following events still equals the full reduction.
- Elapsed times compare `receivedAt` with the device's clock, clamped at 0.

## Tests

Reducer tests for the timing fields, the `thinkingMs` cap and the reconnect invariant over every fixture; unit tests for the status vocabulary, the duration formats, turns (and their identity across commits), grouping (no step lost or repeated over every fixture) and the density migration; an end-to-end test from a fixture's events through the store to "Thought for Ns"; component tests for every row, the turn views per density, the live-status row, the footer, the header dropdown, Settings, the composer, the picker and the conversation outline (items, current prompt, jumps and following live). Coverage per task in [`../plan/09-ui-overhaul.md`](../plan/09-ui-overhaul.md).

## Limitations

- Thinking durations aren't persisted (pi records none): they're kept in the agent's live state on the server, so a block reads "Thought", without a duration, after the pi process or the server restarts, in sessions opened from history, and once 500 newer blocks have finished.
- The changed-files card opens the working tree's review, not a diff of that turn; its counts are the turn's.
- A diff card's "Show full diff" opens in place: no review view shows one tool call's patch.
- Messages from pi before 1.1.0 have no `durationMs`: their tool rows show no duration, and a turn's duration ends where its last assistant message started.
- Elapsed timers assume the device's clock agrees with the server's.
- Turns off screen keep a placeholder height until rendered (`content-visibility: auto`), so an outline jump far from turns never rendered can land slightly off its prompt.
