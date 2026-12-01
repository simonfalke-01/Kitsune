# Kitsune interface contract

This contract is a release requirement for every Kitsune surface. It adapts
the project-wide interface review rules to Kitsune's Next.js, React Aria,
Tailwind, and CTF architecture. Generic shadcn, Svelte, commerce, and payment
examples are not implementation instructions for this repository. Their
underlying interaction rules apply only after translation into Kitsune's
locked stack and real competitor or operator task. When review exposes a
reusable failure mode, add the general rule here before closing the issue.

## 1. Model the real task

- Competitors need to find a challenge, understand it, submit a flag, and see
  the result without losing their place.
- A Kitsune deployment presents one active competition to competitors. Resolve
  it in platform state. Do not make players select an event before they can
  compete.
- Captains need to manage a roster, registration, and team instances without
  leaving the current event context.
- Authors need to draft, validate, preview, publish, and revise a challenge.
- Operators need to assess live state, find the affected object, and take one
  bounded action with an auditable result.
- Administrators need compact collections, safe editing, explicit authority,
  and complete destructive-action safeguards.
- Build each route around one of these sequences, not around database entities
  or API endpoints.
- Remove steps that do not change a decision. Use progressive disclosure for
  advanced policy, orchestration, and integration controls.
- Keep the current event, object status, and relevant action beside the
  decision they affect.
- Do not display state merely because the backend exposes it. A label such as
  `Live now` is useless when the entire surface already represents the active
  live event and the label changes no action.
- Preserve values, filters, scroll position, and open context during in-place
  changes. Repeated actions must work repeatedly.

## 2. Copy is interface

- Prefer deleting copy over rewriting it.
- Do not add a subtitle, caption, or helper sentence merely because a component
  has a slot for one.
- Subtitles may report live state. They must not explain the page, narrate the
  architecture, advertise a feature, repeat the heading, or describe visible
  controls.
- Delete implied-state labels, redundant totals, and repeated metadata. If the
  route, section, control, or surrounding state already communicates a fact,
  do not print the fact again.
- Do not use eyebrow labels unless they are actual breadcrumbs or necessary
  taxonomy.
- Label a section once. Add an explanation only when the user cannot make the
  decision without it.
- Use terse, factual fragments in sentence case. Avoid semicolons, em dashes,
  centered dots, ornamental arrows, filler, and unnecessary periods.
- Do not manufacture symmetrical marketing copy. Use the shortest natural
  label for each datum.
- Test project names, browser names, timestamps, random suffixes, database IDs,
  and fixture keys never appear as user-facing event or challenge copy.
- Buttons state the exact action and retain that name through dialog, busy
  state, result, and toast.
- Errors say what happened and what the user can do. Never expose raw status
  codes, responses, traces, reconciliation details, or internal lifecycle
  vocabulary.
- Empty states lead with the next useful action. They do not apologize or fill
  space with illustration and prose.
- Monospace is reserved for flags and actual code, commands, logs, or code
  input. IDs, badges, labels, navigation, metrics, and ordinary operational
  data use the sans family with tabular figures where alignment matters.
- Archivo carries restrained display hierarchy. Instrument Sans carries
  interface and body text. JetBrains Mono is reserved for flags, code,
  commands, and logs. Components consume only the shared font tokens.

## 3. Framework and design-system boundary

- Next.js App Router owns routing, layouts, metadata, SSR, streaming, and route
  boundaries.
- Server Components render stable page structure and initial readable content.
  Client Components begin at the narrowest boundary that needs browser state
  or interaction. A Server Component must never pass render-prop functions,
  formatters, or event handlers to a Client Component; compose feature-level
  chart or overlay compositions that need them behind their own `'use client'`
  boundary instead of widening the primitive's props.
- React Aria Components provide all interaction and accessibility primitives.
  Product components compose wrappers from `web/src/components/ui`.
- Icon-only actions use the shared `IconButton` anatomy so their accessible
  name, control-sized hit target, and button states cannot drift. Clipboard
  actions use `CopyButton` or `CopyIconButton`; feature screens do not recreate
  copied timers, icons, or clipboard failure handling.
- Keyboard shortcut glyphs use the shared `KeyboardKey` treatment. Downloadable
  resources use `DownloadLink`, which preserves link semantics and rejects
  unsafe URL protocols before exposing a navigation target.
- `SearchField` owns exactly one visible clear action. Its input keeps native
  search semantics while the primitive suppresses browser search decorations;
  feature screens never add a second clear control or engine-specific CSS.
- Current shadcn React Aria Nova source may be inspected as a behavioral and
  composition reference. Kitsune does not install shadcn or copy its theme.
- TanStack Table is the only approved TanStack package. Do not add TanStack
  Router, Query, DB, Store, Virtual, Pacer, Form, Start, or other TanStack
  packages.
- Tailwind CSS v4 consumes semantic CSS variables from `web/src/app.css`.
  Product components contain no one-off theme colors, arbitrary dimensions,
  inline presentation styles, or `!important`.
- Lucide is the only icon set. Icons must clarify an action or state.
- Do not add an icon beside an obvious text label, inside a decorative chip, or
  as a substitute brand mark. Prefer text alone. A surface should contain only
  the few icons that materially improve recognition or expose an unlabeled
  control.
- React Hook Form and Zod own non-trivial form state and validation.
- CSS transitions own ordinary motion. Motion is limited to gestures or layout
  transitions that CSS cannot express cleanly.
- `web/src/app.css` is the source of truth for visual tokens. Theme packs,
  white-label configuration, plugins, and first-party screens share the same
  semantic contract.
- Use color to encode real structure: interactive blue for event context and
  selection; an adaptive high-contrast neutral for keyboard focus; restrained
  category color for challenge grouping; green only for a confirmed solve;
  warning and danger only for states that require attention. A screen must not
  become an undifferentiated gray field, but color may not be sprayed across
  decorative chips and cards.
- Chromatic fills, rails, and chart marks never double as body-text colours.
  Category labels, podium copy, and avatar initials consume dedicated semantic
  text roles that meet WCAG AA against their actual light and dark surfaces.

## 4. Structure and density

- Primary event, challenge, team, and operational content is the visual center.
  Reduce chrome around it.
- Do not build rows of decorative KPI cards. Use a compact metric strip or
  inline metrics.
- Cards are for discrete objects. Do not wrap every section, nest rounded
  rectangles, or place a full-width card on a tinted canvas by default.
- Use one elevation level at most. Prefer quiet borders and surface changes.
- The neutral surface ladder must remain perceptible without becoming striped:
  light mode uses a slightly darker canvas beneath a lighter raised surface;
  dark mode steps upward in lightness from canvas to raised surface. Sunken
  fields, default borders, hover, and active states each retain a distinct
  adjacent step. Increase contrast in shared roles, never by adding local
  outlines or darkening individual cards.
- Keep one small radius scale, one field-height scale, one page shell, and one
  spacing rhythm.
- Operational tables, toolbars, and controls favor scan speed over empty space.
- Related information sits horizontally when space allows.
- Parallel siblings align and use equal height. Unrelated or intrinsically
  sized states must not stretch merely because they share a grid row.
- Vertically centered interface text uses the shared optical-offset token, not
  mathematically symmetric padding. Preserve the component's total height by
  adding the offset above the line and subtracting it below; prose and
  multi-line reading surfaces retain symmetric leading and padding.
- Put status, totals, freshness, filters, and actions beside the object or
  collection they describe.
- Compact cards keep short status or category tags on the title row with
  deliberate alignment and a visible gap.
- Every standard route uses the shared page shell and page header. Route files
  do not repeat shell width, top padding, or title styling.
- Fixed workspaces own an explicit viewport-relative height and use internal
  scroll regions. Never suppress document scrolling without owning that height.
- A fixed challenge workspace has one desktop scroll owner before selection:
  the challenge collection. A selected challenge adds the detail body as the
  second. The document, page shell, event trail, split root, unselected detail
  pane, and nested sections do not scroll.
- The desktop splitter owns its value when a screen does not control it. Drag,
  touch, and arrow-key resizing update the pane immediately without changing
  the selected challenge or either pane's scroll position.
- The desktop splitter is visible as a functional divider and owns a forgiving
  pointer target. A keyboard-only value change does not prove the pointer
  interaction works. Pointer dragging must be tested against the rendered
  target and update pane geometry continuously.
- The splitter grid boundary, visible grip, and pointer calculation consume one
  literal workspace percentage. They must not derive parallel coordinates from
  separate tracks. Pointer movement preserves fractional percentages and writes
  that coordinate synchronously; integer keyboard steps remain available
  through the React Aria slider semantics.
- User-adjusted workspace splits persist across reloads and synchronize across
  tabs. Persist only committed drag or keyboard values; synchronous storage on
  pointer movement is prohibited because it compromises direct manipulation.
- Resolve persisted workspace splits in the document head before first paint.
  Server-rendered split geometry must consume the validated pre-paint value and
  clamp it to the component range; hydration must not expose the default width
  before restoring the user's preference.
- Selection feedback is optimistic. A challenge row marks itself selected and
  changes the detail in the activation frame; URL synchronization must never
  sit on the critical feedback path.
- Before selection, preserve the desktop split and its stored collection width
  while centering one quiet `No challenge selected` prompt in the right pane. Do
  not widen the collection or add explanatory copy, metrics, charts,
  illustration, actions, borders, or decorative empty-state treatment.
- Challenge selection and non-default detail tabs are represented in the URL.
  Back, forward, refresh, and direct links restore the visible challenge and
  tab; clearing selection removes both parameters without disturbing unrelated
  query state.
- Challenge workspace memory is event-scoped. It preserves the collection
  position and per-tab detail scroll positions, but never the selected detail
  tab. Selecting a different challenge always opens Details; only an explicit
  URL tab restores another section. Restoring one value must not reset the
  others, and malformed or unavailable stored values fall back safely.
- Challenge workspace accelerators are additive: Slash focuses search; J and K
  move the actual selection through currently visible challenge rows and update
  detail in the same frame; Enter activates the focused row;
  D, S, and H choose detail tabs; A focuses the visible flag or answer field;
  X toggles solved challenges; E toggles categories; brackets resize the desktop
  split; Question mark toggles shortcut help. Editable controls, composition,
  modifier chords, and unrelated open overlays must not trigger them.
- The challenge browser contributes no sequential Tab stops. Search, category,
  toolbar, and challenge actions remain React Aria controls that are
  programmatically focusable and pointer-operable. Slash focuses search; J/K
  moves visible challenge selection; X, E, and F own browser view changes; Space
  and Enter activate the focused challenge. The browser region exposes these
  through `aria-keyshortcuts`. Tab proceeds directly to detail.
- Escape exits challenge search and restores focus to the selected rendered
  challenge row when available. The next J or K movement continues from that
  row and advances selection.
- When no React Aria overlay owns Escape, an unmodified Escape releases the
  current focus target so page and workspace shortcuts can resume. Open
  dialogs, sheets, menus, list boxes, popovers, and tooltips receive the first
  Escape and retain React Aria's close-and-restore behavior; a following Escape
  may release the restored trigger.
- The event trail owns one concise shortcut reference reachable by pointer and
  keyboard. Every command retains a visible equivalent, and focus movement
  visually agrees with selection when J or K changes the active challenge.
- With a selected desktop challenge, the detail exposes `Back to challenge
search` before its first action. It programmatically focuses the excluded
  search field without placing the browser in sequential Tab order and remains
  absent from the narrow modal focus trap.
- The challenge route composes global navigation, event identity, live
  progress, standing, and global actions into one persistent header. Its solve
  progress rail is the header's lower edge. A separate global bar is hidden
  only while this merged header exists, so loading and error states retain an
  escape path.
- Desktop focus mode reduces the collection to the shared collapsed-rail width
  without unmounting either pane or overwriting the persisted split. The rail
  owns only Show challenge list; it does not become a parallel category index
  or duplicate challenge and event state. The detail's tab, scroll position,
  form state, and submission feedback survive entry and exit. The collection
  toolbar owns the collapse control beside its other view controls. F toggles
  it; Escape exits only when no overlay owns Escape. Focus mode is intentionally
  session-local and never restored on reload.
- Focus-mode collapse and expansion use one restrained Motion spring on the
  pane track. It reads the split stiffness, damping, and mass tokens so movement
  has physical acceleration and decisive settling rather than duration-based
  interpolation; it does not replace React Aria semantics. Mounted collection
  and rail content cross over with the shared fast transform and opacity
  transition. Pointer resizing bypasses Motion, and reduced motion resolves the
  state change instantly.
- The flag field reserves a flexible validation line before submission so
  ordinary one-line feedback never changes sticky-dock height; text enlargement
  and long localized errors remain free to reflow.
- First blood is an achievement state, not a warning. Its sidebar wash and
  solved confirmation consume one typed highlight setting: achievement,
  success, or a static rainbow. Its viewport edge color is a separate typed
  presentation setting with the same choices; changing either setting must not
  mutate the other. Toast, screen imprint, and field wave retain their own
  semantic achievement treatment. Ordinary solves continue to use success
  green.
- The rainbow first-blood highlight is one restrained, static accent shared by
  the challenge-row wash, achievement rail, header state, solved text, and
  confirmation toast. It uses theme-owned contrast-safe text stops, has a
  forced-colors fallback, and adds no hue animation, glow, or full-card
  saturation. The achievement rail shares the category rail's exact
  square-ended thickness; changing color must not change structural weight.
  Challenge-row content keeps one full spacing step between that rail and its
  first glyph so the accent never crowds text.
- The first-blood rainbow edge uses the shared category-color roles as one
  static perimeter. It adds no glow, hue motion, or saturated panel, and it
  retains the same edge geometry, restrained interior imprint, timing, and
  reduced-motion behavior as a single-color frame.
- A first-blood challenge row adds one solid gold achievement rail to its gold
  wash. The blue inset ring remains the selected-state signal; achievement and
  current location must stay simultaneously legible rather than replacing one
  another.
- Light-mode solved and first-blood washes must remain visibly distinct from
  the raised surface while retaining a pastel register. Solve-effect frames use
  the stronger achievement edge role; dark mode keeps its independently tuned
  surface and edge values.
- Resolve stored or system theme preference in the document head before first
  paint. Hydration must not be the first point at which the root theme class is
  applied, and it must not temporarily overwrite the pre-paint result.
- Full-screen effect frames remain flush to every viewport edge. Their dedicated
  outer fill is rectangular and lets host-window clipping define the true outer
  curve; only the transparent inner cutout uses the smaller workspace-card
  radius. This fills every corner wedge from the native edge to the inner curve.
- Keep masked viewport geometry static during solve feedback. Animate opacity on
  a plain HTML wrapper rather than on the SVG mask itself, avoiding Safari layer
  reconstruction flicker.
- Scrollbar tracks stay transparent. A pane may reveal its thumb while the user
  scrolls, then hide it after scrolling stops. Do not reserve a permanent gray
  track at the viewport edge.
- Use the split workspace at tablet widths and above. Do not open a desktop-
  sized sheet merely because the viewport is narrower than an arbitrary large
  breakpoint. Sheets are for genuinely narrow layouts.

## 5. Forms and selection

- Fields use the shared React Aria field composition for labels, descriptions,
  validation, and control grouping.
- Use RadioGroup for one visible choice, Checkbox for independent choices,
  ToggleGroup for compact modes, Select for long lists, and ComboBox for
  searchable lists.
- Search sits with the collection it filters and updates as the user types.
- Challenge progress occupies one compact line directly above search. It shows
  solved/total and earned/available points without repeating the selected
  category or challenge title already visible in the collection and detail.
- Challenge search is immediate and local when data is already loaded. It does
  not need an Apply button, a visible label that repeats its placeholder, or a
  separate results explanation.
- Team challenge presence is automatic rather than claimed. A visible browser
  tab refreshes an ephemeral, team-scoped heartbeat for its selected challenge;
  hidden tabs clear it and abandoned state expires. The current user is omitted,
  other teams can never observe it, and challenge visibility is checked again
  before any teammate location is returned.
- Password creation requires password and confirmation fields plus an
  accessible show or hide control.
- Temporary credentials must be replaced after first authentication and before
  application access.
- Occasional creation, credential, configuration, and management workflows open
  from a concise action into a Dialog.
- Tables summarize. When editing controls would dominate scanning, open the
  complete form from one row action.
- Hover, focus, and selected surfaces retain internal padding and a stable hit
  area.
- Tabs and other enabled pressable controls use the pointer cursor on web;
  selectable text must not visually masquerade as their interaction model.
- Controlled values are initialized from server data during the first render.
  Do not rely on an effect to repair hydration.

## 6. Tables and collections

- Interactive datasets use the shared DataTable composition: TanStack Table
  state and column definitions rendered through React Aria Table primitives.
- Keep filtering and column visibility in one toolbar above the bordered table.
  Put selection count and pagination in one footer below it.
- Every collection uses the same anatomy, density, alignment, empty state,
  error state, loading state, action placement, and pagination behavior.
- Key rows by stable database identity, never array position.
- Selection checkboxes appear only when relevant batch actions exist.
- Filtering resets to the first page. Pagination preserves relevant filters and
  safely clamps invalid pages.
- Icon-only action columns have a screen-reader-only header, narrow fixed width,
  and matching right alignment.
- Default states are plain text or omitted. Colored badges are reserved for
  exceptions, warnings, failures, and time-sensitive states.
- Category and solve state in the challenge browser are not pill collections.
  Categories are section structure. Solved state is plain text or a compact
  confirmation beside the challenge it affects.
- Category color indexes the challenge ledger through its category icon,
  label, and narrow header rail. Blue communicates selection; an adaptive
  high-contrast neutral ring communicates keyboard focus; green communicates a
  confirmed solve; podium tones communicate first, second, and third blood.
  Full-width chromatic category bands reproduce
  rCTF's skin instead of expressing Kitsune's event-trail system.
- Category headers remain sticky inside the collection scroll owner and fully
  occlude rows moving underneath them.
- Every challenge row has one invariant two-line anatomy and hit height: name
  and points on the first line, solve status and solve count on the second.
  Changing state never changes row height or shifts adjacent targets.
- On ordinary unsolved rows, trusted author metadata replaces the redundant
  `Unsolved` copy on the second line as truncated, muted `by <name>` text.
  Solved and blood status keep that line; absent authors fall back to
  `Unsolved`. Selection never controls author visibility, and the invariant hit
  height does not change.
- Static status does not use hover styling.
- Repeated standings, metrics, and category summaries use aligned ledgers or
  lists. They do not become grids of individually rounded cards. A common
  region is reserved for one coherent object, not applied once per datum.
- When length or area represents a quantity, geometry must be proportional to
  the underlying value. Equal-sized challenge segments are prohibited when
  point values differ. Accessibility minimums may constrain extreme cases;
  the component must retain the real value and expose it in text.
- Category progress tracks share the highest category point total as their
  full-width baseline. Tracks with fewer available points scale against that
  baseline while their internal challenge segments retain their own point
  proportions.
- Within each category progress bar, segments accumulate from the leading edge:
  solved challenges come before unsolved challenges while retaining their
  defined order within each state. The overall field bar retains canonical
  challenge order so category structure remains legible.
- Detail and sensitive-value actions open a Dialog or Sheet. Sensitive values
  have explicit copy actions.
- Map backend lifecycle states to the few user-facing states needed for the
  decision. Do not expose accessor keys or database field names.
- Automated browser fixtures use credible stable visible names and unique
  opaque slugs. Tests remove or isolate created events so repeated runs cannot
  turn the product collection into a test log.

## 7. Feedback and state changes

- Transient results use the shared React Aria toast queue in the bottom-right
  corner. Toasts never shift page content.
- Persistent route problems may use Alert. Validation remains beside its
  field. Destructive confirmation uses AlertDialog.
- Never use browser `alert`, `confirm`, or `prompt`.
- Destructive dialogs name the object, state the consequence, and offer a safe
  cancel action.
- Async actions preserve the page and scroll position, prevent duplicate
  submission, update the affected object, and report completion through the
  shared feedback channel.
- Primary actions acknowledge input immediately with a disabled busy state.
- Expected domain failures receive designed recovery actions.
- Background state must stop claiming that work is running after it is
  superseded, timed out, completed, or canceled.

## 8. Dialogs and disclosures

- Dialog is for focused creation, setup, credential, and detail tasks.
  AlertDialog is for destructive confirmation only.
- Overlays have one clear title, an optional concise description, a stable
  body, and the shared responsive action footer.
- Titles and descriptions remain left aligned at every width.
- Narrow layouts stack equal-width actions. Wide layouts use content-width
  actions aligned to the end.
- Overlays restore focus, close on success, remain open on validation failure,
  and close with Escape through React Aria behavior.
- Do not replace handlers provided by close primitives. Coordinate follow-up
  state from the root open-change callback.
- Disclosure summaries and panels have independent padding. Opening a panel
  cannot steal the summary inset.
- Collapsible content animates bounded height and opacity and respects reduced
  motion.

## 9. Authentication and authorization

- Authenticate username and password first. Ask for a second factor only when
  required.
- Pending authentication is disabled and session creation remains idempotent.
- Do not prefill privileged usernames or credentials.
- First-time password replacement occurs after successful authentication and
  before product access.
- Navigation and actions match actual permissions. Unauthorized controls are
  absent and protected again by the server.
- Two-factor setup lives in a Dialog, uses a six-digit OTP control, and leaves
  no setup state when abandoned.
- User administration includes creation, editing, deactivation, and deletion
  where allowed. Protect the current user and final active platform manager.

## 10. CTF and operational surfaces

- Challenge discovery keeps search, categories, solve state, points, and the
  submission action in one task flow.
- When no challenge is selected, the desktop detail pane contains only a quiet,
  centered `No challenge selected` prompt. The challenge collection retains
  its split width and mounted state.
- Do not mount the run summary, nearby-score chart, local standings, challenge-
  field bar, category ledger, additional instructional copy, illustration,
  action, or decorative empty-state treatment in that pane.
- The run summary lives on Overview, built from live standings rather than the
  challenge demo adapter: score trajectories of the competitors ranked around
  the current competitor beside a ledger keyed to those lines, then
  point-proportional category progress whose segments open the challenge.
- Responsive SVG charts measure their rendered box and recompute plot bounds,
  pointer coordinates, ticks, and overlays from that box. They must not apply
  `preserveAspectRatio="none"` to a fixed coordinate system, which visibly
  distorts both data geometry and typography as a pane narrows.
- Chart series are always solid lines. Identity comes from the shared
  twelve-hue series palette, never from dash or dot patterns, and a chart never
  draws more series than that palette can keep distinct. Ledgers beside a chart
  key each row to its line with a short solid sample.
- Before that first client measurement, the server-rendered chart fallback may
  fill the already-reserved chart box so it does not appear to grow during
  hydration. The measured render replaces the fallback with matching plot and
  CSS dimensions before enabling exact pointer geometry.
- In challenge detail, the tab selection edge, challenge title, and first
  content surface share one left pane inset. A tab's internal hit-area padding
  must not pull its selection underline outside that alignment rule.
- Challenge categories are independent disclosures, all expanded by default.
  Category headings remain sticky inside the challenge-list scroll owner and
  retain their Lucide category icon, pastel index colour, solved ratio, and
  collapse state while the list moves beneath them.
- Every challenge row shows its solve count. Unsolved, solved, first-through-
  third blood, hovered, focused, and selected states remain distinguishable
  without relying on colour alone. Selected state uses the single interactive
  blue; solved and blood states use a restrained lateral wash rather than a
  full chromatic card.
- Flag input is monospaced. Challenge prose, metadata, categories, and scoring
  are not.
- A flag submission updates in place, preserves the challenge position, and
  gives an immediate pending state followed by exact feedback.
- Confirmed-flag feedback uses a typed presentation slot with `edge-border`,
  `screen-imprint`, `field-wave`, and `none` variants. Until the admin API
  supplies the setting, one feature-local frontend adapter selects the default;
  screens do not branch on ad hoc booleans.
- The default edge border draws one strong semantic-green viewport perimeter at
  the screen boundary and briefly carries a restrained edge fade into the page
  over a very light flat tint. This gives the imprint a stable untinted center
  and makes it perceptible without glow, blur, content movement, or layout
  animation.
- An incorrect flag draws the same geometry once in semantic red, independent
  of the configured success variant. It uses the same restrained interior
  imprint, does not clear the typed flag, and does not replace the adjacent
  recovery feedback.
- The optional screen imprint reuses that perimeter and briefly applies a
  stronger low-opacity flat green wash over the page. Its opacity is twice the
  edge-border imprint so the two variants remain visibly distinct. The wash
  recedes before the perimeter rather than replacing the border.
- The optional field wave begins at the measured flag-field bounds and expands
  across the viewport above product chrome. Its imprint preserves the textbox
  bounds, shared field radius, edge, and submitted value; it never substitutes
  an approximate ellipse. Linear motion is permitted only for this physical
  propagation because acceleration would falsify its travel.
- Every success effect uses only transform and opacity, never delays the solved
  state, never intercepts input, cleans itself up after completion, and
  disappears under reduced motion. The dedicated 1.2-second duration is
  permitted only for these rare, non-blocking viewport confirmations.
- The challenge list, selected detail, resources, hints, and flag input remain
  in one task flow. Selecting a challenge updates the detail in place and may
  update the URL without reloading the document.
- The challenge detail begins with the name, points, minimal decision-relevant
  metadata, description, resources when present, and the submission action.
- Challenge descriptions consume the shared authored-content primitive. It
  supports semantic headings, emphasis, lists, safe links, quotes, tables,
  inline code, and fenced code while treating raw HTML and unsafe protocols as
  inert text.
- The selected challenge header owns one quiet Copy challenge link action. It
  copies the permission-scoped Details URL, reports success through persistent
  control state plus the toast channel, and gives an actionable failure.
- Solve-tab labels put the tabular count first and use singular `Solve` only
  when the count is exactly one.
- A trusted challenge author appears beside the name as muted `by <name>` text.
  Omit the line when author data is absent; never invent an author outside the
  explicitly typed demo adapter or render authorship as a badge.
  Hints and writeups use progressive disclosure.
- A locked hint renders identity and `Locked` at the leading edge, then cost and
  a specifically labelled action at the trailing edge of one compact row. The
  button never repeats the price and never drops beneath the state as a detached
  control. At the 360-pixel floor, `Hint <n>` and `Locked` remain one leading
  group; neither label wraps independently merely to preserve desktop gaps.
- Challenge detail provides a solve timeline sourced from the same model as
  the compact first-three-plus-self context. Each solve shows rank, competitor,
  elapsed time from first solve, and absolute solve time. The current competitor
  stays identifiable at their true ordinal position. As soon as its natural row
  clips the solve viewport's top edge, a visual-only duplicate docks to the top;
  clipping the bottom edge docks it to the bottom. The duplicate is hidden from
  assistive technology and disappears when the natural row is fully inside the
  viewport. Inserting a second semantic self row between unrelated ranks is
  prohibited.
- The compact first-three-plus-self context uses one identity anatomy per
  competitor: placement, a larger team avatar, then a two-line stack of team
  name and elapsed state. First blood reports elapsed competition time in
  compact non-empty units such as `8h` or `1h 17min`. A detached far-right time
  label and separate mini-profile cards are prohibited.
- The compact context is mounted while Details is selected and retracts on
  Solves, where the full timeline would make it redundant. It enters and exits
  from the stable flag dock edge as one restrained Motion drawer, with an
  instant reduced-motion alternative. Its two-column order is 1st then 2nd in
  the leading column and 3rd then self in the trailing column; row-major visual
  ordering that produces 1st/3rd and 2nd/self columns is a defect. The layout
  responds to the detail container rather than the viewport and returns to one
  line whenever all four identities fit without crowding.
- When the current competitor already holds a top-three place, that place
  carries the self rail and wash and the separate self slot is omitted. The
  same identity never appears twice in the drawer.
- The solved status that replaces the flag field uses the same blood
  vocabulary as the challenge row and header (`First blood`, `Second blood`,
  `Third blood`, or `Solved`) and reports the solve time at its trailing edge.
- An untaken top-three place remains one quiet row with its neutral placement
  and the single label `Open`. It contains no fabricated avatar, team, solve
  time, secondary explanation, patterned surface, or placeholder card.
- Avatar slots render the real team profile image when the solve model supplies
  one and retain initials as the load-failure fallback. Frontend demo state does
  not fabricate profile art when no human-authored asset exists.
- The conditional first-three-plus-self drawer and flag action form one sticky
  detail dock. The dock spans the pane; the text action remains content-width
  on wide layouts and expands only when the controls stack on narrow layouts.
- A solved challenge removes the completed flag field. A compact status row may
  replace it using the same label slot, control height, inset, and text origin
  so the sticky dock does not reflow during confirmation. The submitted value
  and replacement status must share a visual anchor. Do not retain an empty
  footer, expand the result into a large success banner, or permanently open a
  blank writeup editor.
- Incorrect receipts preserve the entered value and use a toast without adding
  an inline message row or reserving empty height beneath the field. Blank input
  and recoverable submission failures remain adjacent inline errors.
- Selected challenge rows retain their blue ring and leading rail across state
  changes. Solved and blood washes remain visible inside that selection chrome;
  no secondary shadow animation may overwrite the ring.
- Active teammate presence stays inside the row's invariant second line. It
  uses identity plus the word `viewing`, never color alone. On unsolved rows it
  may temporarily replace ordinary author metadata; on solved rows it sits
  beside rather than replacing solve or blood state.
- The repeated sidebar row and solve or blood label use their feature
  components. Collection and detail screens do not maintain parallel status
  labels, icon choices, or first-blood colour rules.
- Asymmetric status glyphs use the shared optical-offset token when bounding-box
  centering leaves their visual mass off the adjacent text baseline.
- While solve timelines, standings, and team context are absent from the player
  API, one typed feature-local frontend adapter supplies deterministic data to
  every consuming challenge component. Do not widen the API, OpenAPI schema,
  database, or server merely to complete frontend visual iteration.
- Demo score trajectories never fabricate synchronized periodic solves. The
  current team's score changes once per challenge actually marked solved;
  neighboring demo teams use distinct deterministic event times so simultaneous
  jumps appear only when source data eventually reports them.
- Realtime transport ignores malformed messages without deleting the last
  valid state, detects browser offline state, reconnects with bounded backoff,
  and refreshes event and challenge projections after recovery. The event trail
  remains quiet while connected and reports Connecting, Reconnecting, Offline,
  or Team presence unavailable only while that state affects live updates.
- Do not show tags merely because challenges have tags. Tags remain searchable
  metadata unless they change discovery or a solve decision.
- Scoreboard controls sit with scoreboard state. Frozen, hidden, delayed, and
  public states use factual user-facing language.
- The scoreboard is one board, not rankings and matrix tabs. Rank, identity,
  score, and a recent-score sparkline lead each row; one column per published
  challenge follows under a slanted name and its category rail. Cells mark only
  solves the API reports, with gold, silver, and bronze place badges for the
  first three. The score chart fills the top-left corner the slanted names
  leave empty, and search, sort, window, export, and refresh sit in the band
  above those names. That header stays pinned while the board scrolls, and the
  board is the card's surface from the small breakpoint up.
- Row sparklines load by rank page as rows approach the visible region.
  Search, sort, and division state update the URL through native history so
  typing never re-requests the server-rendered page.
- The scoreboard image export draws the same board, and its dialog preview is
  the export itself.
- The current participant row remains pinned within the ranking scroll owner.
  It pins to the top while its natural position is above the visible region and
  to the bottom while its natural position is below it. It returns to its
  natural position when visible. The pinned row remains the canonical table row
  and is never duplicated.
- Team-instance controls show ownership, readiness, expiry, capacity, and
  connection data together. Secrets are explicit copy actions.
- Health labels describe what is actually measured. Stored inventory is not
  provider health.
- Detailed probes remain collapsed behind a concise status line.
- Expected unavailable providers are muted as whole objects rather than
  amplified into large red panels.
- Refresh actions say Refresh. Avoid implementation terms such as probe,
  reconcile, fanout, outbox, lease CAS, or projection.
- Async jobs appear in the collection immediately after persistence, before
  slow remote work starts.
- Retry labels and displayed state agree. Terminal states explain the next
  available action.
- Import and synchronization actions state their true direction and conflict
  semantics.

### Declarative challenge delivery milestones

These are the exit criteria for challenge deployment in
[Milestone 06](../plan/MILESTONES.md#06-declarative-challenge-deployment).
Authors merge a change in the linked challenge repository to release it. Git
defines the desired release. Kitsune owns builds, previews, publication, and the
runtime lifecycle. The admin UI reports the desired and observed state and lets
operators recover runtime failures.

#### 06.1 Git source and delivery modes

- [ ] Link an event to a challenge repository and a release branch. Resolve
  each sync to an exact commit and identify the changed challenges. An
  authenticated Git webhook queues the sync. Repeated delivery of the same
  commit is safe. Expose the commit and validation results to authorized
  authors and operators.
- [ ] Define `challenge.yml` for challenge content, attachments, hints,
  scoring, verification, and an explicit delivery mode. A managed challenge
  also declares its provider, workload file, player-facing service and port,
  readiness check, and any custom image build inputs. The author chooses the
  provider that fits the workload. The event manifest supplies challenge
  membership, opening schedule, compatible runtime pools, capacity policy,
  and retirement. One event can run challenges on different providers.
- [ ] Validate delivery-specific fields and show errors against the source
  file and field. Accept `docker` and `podman` with Compose YAML (`compose.yml`
  or `compose.yaml`), `kubernetes` with Kubernetes workload YAML, and `nomad`
  with `nomad.hcl`. Require the declared format and an enabled event pool for
  that provider. Content-only and external challenges create no workloads.
  Reference protected secrets by name and resolve them only in the environment
  that needs them.

| Delivery mode | Kitsune behavior | Player experience |
| --- | --- | --- |
| `content` | Publish challenge content and files. | Read, download files when present, and submit an answer. |
| `shared` | Start and monitor one managed stack for the challenge in the event. | Connect to the event's shared endpoint when ready. |
| `on_demand` | Start an isolated stack for a team or individual on request. | Start an instance, then see its connection and expiry. |
| `external` | Publish a connection supplied by the organizer. | Connect to the organizer-hosted service. |

#### 06.2 Build, preview, and publish

- [ ] Produce pull-request checks that show the proposed release changes and
  validation outcome. Build custom images in an isolated builder, resolve all
  images to digests, and run a disposable preview through its declared
  player-facing route on the selected provider under the target pool policy.
  Preview uses separate data and verification with zero effect on competition
  scores.
- [ ] On the configured release branch, automatically publish or schedule an
  immutable release after the exact merged revision passes its checks. Pin the
  source commit, selected provider, validated workload definition, and image
  digests. Reuse the tested artifacts when starting stacks. Keep the last
  published release available when validation, build, or preview fails. An
  older job finishing late cannot supersede a newer release. Changing the
  provider goes through the same preview and release checks.
- [ ] Apply Git-declared rollback, retirement, and live cutovers. Existing
  on-demand instances retain their pinned release until stopped or expired.
  Promote a replacement shared stack after it passes readiness and the declared
  cutover allows traffic. Cover a failed release, out-of-order builds, and a
  rollback in the release checks.

#### 06.3 Kitsune-managed runtime lifecycle

- [ ] Kitsune dispatches to the adapter named by the challenge and selects a
  compatible event runtime pool. Adapters validate the native workload
  definition under pool policy and receive Kitsune-controlled workload
  identity, placement constraints, routing, and secret references. Reject
  unsupported or isolation-breaking settings before publication.
- [ ] Use Caddy, Next.js, Postgres, and Redis as the multi-service acceptance
  challenge. Verify it with Docker Compose first, then run the same acceptance
  checks on every supported provider. Verify one isolated workload per
  on-demand lease and route only Caddy through the gateway. Verify private
  service discovery, database initialization, per-instance network and data
  isolation, and readiness through the player-facing route. Document and test
  state retention after a task restarts or the provider replaces the workload.
- [ ] Start shared stacks ahead of opening and clean them up when the event
  ends. Admit on-demand starts under the event's participation and capacity
  policies, with one active stack per challenge and scoring identity. Persist
  requests, reservations, and the assigned pool before contacting the provider.
  Use that assignment for retries and cleanup. Kitsune's worker owns admission,
  readiness, recovery policy, routing, expiry, and teardown. The selected
  provider runs the workload. Build once per release and start each stack from
  the pinned artifacts.
- [ ] Resume safely after worker or provider failure. Verify that concurrent
  teammate starts and retries converge on one stack, and that another
  competitor cannot reach its endpoint, data, or flag. Show readiness only
  after the declared route passes and any instance flag is registered. Revoke
  access on stop or expiry and release capacity after workload resources and
  instance data are removed. Keep failed cleanup visible and retryable.

#### 06.4 Author, operator, and player workflows

- [ ] The challenge admin view shows the linked source, commit, build and
  preview results, and published release. Surface failures alongside the last
  successful release and link authors to Git to change the definition. Show
  persisted jobs immediately and give each stage a meaningful status.
- [ ] Live Ops shows a scoped instance ledger with challenge, owner, release,
  status, expiry, and the next recovery action. Distinguish pool availability,
  workload readiness, and capacity. The event trail reports an actionable
  exception when one needs attention. Audit operator actions and restrict
  diagnostics to authorized operators.
- [ ] The challenge detail renders the appropriate controls for each delivery
  mode. For on-demand stacks, show **Start instance**, **Waiting for capacity**
  or **Starting**, then the connection and expiry when ready. Keep the flag
  draft through instance updates and reconnects. Verify owner-scoped updates,
  empty/loading/error/stale states, keyboard and focus behavior, reduced
  motion, and light and dark layouts from 360px against the route audit.

#### 06.5 Provider integration and capacity

- [ ] Verify shared and on-demand deployment from the same Git release flow
  on Kubernetes, Docker/Podman, and Nomad. Include an event that deploys
  different challenges to different providers. Exercise isolation, quota
  enforcement, health-based readiness, expiry reaping, flag rotation, and
  worker restart recovery. Kitsune owns flag generation and verification,
  lease ownership, admission, and audit across providers.
- [ ] Drive provisioning from persisted demand. Support configurable warm
  capacity, a bounded queue, and admission backpressure when a pool reaches
  its limits. Expose demand and capacity signals for Kubernetes HPA/KEDA and
  Nomad Autoscaler. Enforce configured capacity limits on Docker/Podman pools
  and verify autoscaled pools stay within their caps. Kitsune decides which
  requests can use the available capacity.

## 11. Navigation and branding

- Product name, page title, mark, and icon come from approved brand assets and
  configuration.
- The mascot slot stays empty until approved human-authored artwork exists.
  Never invent placeholder character art.
- Do not render navigation for a single destination.
- Every authenticated header renders the same standing readout (`rank N /
  total` with a step sparkline) and the solve-progress rail as its lower edge,
  from one shared standing source. Routes never add a second standing summary.
- Standard routes keep the header and content card as two fixed islands. The
  content card owns vertical scrolling and returns to its top on route change;
  the document never scrolls beneath the header.
- Adjacent navigation targets have a visible gap. Hover and selected surfaces
  do not touch.
- Mobile multi-route navigation uses the shared React Aria Sheet.
- In-place actions preserve route, filter, and scroll context.
- Initial route content is server rendered where possible. Stale network data
  refreshes in the background or behind an explicit Refresh action.
- Global navigation never blocks on an unrelated external synchronization.

## 12. Accessibility and resilience

- Icon-only actions have accessible names and useful tooltips where ambiguity
  remains.
- Focus order follows visual order. Focus remains visible and overlays trap and
  restore it through React Aria.
- Shared focus classes must set outline style as well as width and colour after
  `outline-none`; a logically focused control with `outline-style: none` fails
  the keyboard contract even when its outline token is present.
- Keyboard focus uses the semantic high-contrast neutral: near-white in dark
  mode and near-black in light mode. Focus indicators inside clipped or
  scrolling collections use the shared inset treatment so every edge remains
  visible; feature code does not compensate with local offsets.
- Bidirectional edge pinning uses the shared `ScrollEdgeDock` behavior against
  the nearest `data-scroll-region`. Feature code supplies an anchor and visual
  content; it does not own scroll listeners, viewport measurement, overlay
  geometry, or duplicate accessibility rules.
- Controls expose selected, disabled, invalid, expanded, and busy states
  semantically.
- Color is never the only status carrier.
- Every route works from 360px through wide desktop without clipped actions,
  accidental horizontal scroll, or hidden recovery paths.
- Light and dark themes preserve hierarchy, contrast, affordance, and comfort.
  Dark mode is near-achromatic charcoal, not pure black or blue-tinted chrome.

## 13. Reference synthesis

- rCTF v2 supplies the challenge interaction baseline: persistent grouped list,
  in-place detail selection, a resizable desktop split, narrow-screen drawer,
  direct URL selection, preserved list position, and a submission action that
  does not discard context. Reproduce the task quality, not its source or
  category-heavy visual treatment.
- Stripe supplies operational hierarchy: strong object title, terse metadata,
  tabular numerics, compact controls, and a clear primary action. Do not import
  its marketing mesh, thin marketing display type, or pill CTA grammar.
- Linear supplies a disciplined surface ladder, keyboard-first behavior, held
  density, and scarce accent use. Kitsune retains light mode and does not copy
  Linear's dark-only near-black canvas.
- Apple supplies receding chrome, a single interactive blue, and decisive
  removal of redundant interface. Kitsune does not inherit marketing
  whitespace, product-photography layouts, or pill-shaped actions.
- Vercel supplies hairline precision, technical alignment, restrained display
  weight, and mono only where content is actually technical. Its marketing
  gradient and oversized page rhythm do not belong in the product.
- Framer supplies confident display typography and decisive surface changes.
  Gradients, giant poster type, dark-only presentation, and spotlight cards are
  excluded.
- Figma supplies controlled category color as a structural block. In Kitsune,
  category color is reduced to section rails and restrained header tint. It
  never becomes a page-sized pastel panel or decorative tag field.
- GitHub supplies dense developer-tool scanning and clear code surfaces. Avoid
  gamer-console styling, pure-black bands, green glow, and marketing
  atmospherics.
- Claude's warm cream, serif display, and coral identity are explicitly outside
  Kitsune's tone and remain prohibited by the project anti-pattern list.

## 14. Route audit

Before a user-facing route is complete:

1. Walk its primary task, cancel, retry, refresh, back, and repeated-use paths.
2. Inspect light and dark modes at narrow and wide widths.
3. Compare title baseline, shell width, density, fields, radii, action
   hierarchy, and feedback with sibling routes.
4. Verify collection search, filtering, empty/loading/error states, pagination,
   page-size change, direct page jump, and action alignment where applicable.
5. Verify destructive actions use AlertDialog and transient results use the
   shared bottom-right toast.
6. Read every label aloud. Delete exposition, repetition, generic SaaS copy,
   decorative punctuation, centered dots, and unnecessary periods.
7. Search for raw interactive HTML, browser dialogs, hard-coded theme colors,
   arbitrary values, inline styles, duplicate separators, and local
   reimplementations of UI primitives.
8. Verify async work preserves scroll and updates content without a document
   refresh.
9. Verify the document does not scroll in a fixed workspace, only designated
   panes scroll, and idle scrollbar tracks are not visible.
10. Inspect visible fixture copy and the local database for generated browser
    names, timestamps, or run suffixes.
11. Run format, lint, strict typecheck, tests, production build, keyboard
    review, and screenshots.
12. Record any new reusable failure mode in this contract.
