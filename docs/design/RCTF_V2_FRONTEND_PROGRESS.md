# rCTF v2 frontend reimplementation

Reference reviewed at `otter-sec/rctf@5965315`. The implementation must reproduce product capabilities and interaction quality without copying source code. Kitsune's interface contract, React Aria primitives, semantic tokens, event trail, and information architecture remain authoritative.

## Status

| Surface | Status | Remaining frontend work |
|---|---|---|
| Tokens, themes, primitives | In progress | Complete chart roles, dense data surfaces, branded asset controls, and final primitive audit |
| Application shell | Frontend complete | Compact event status module (phase countdown, team-aware standing, sparkline) mounted in the global header from sm up; mobile menu gains a sectioned Events picker when several events exist; skip link present. Overview and admin timestamp formatters now pin the en locale and UTC so server and client renders agree |
| Public home | Frontend complete | The overview presents configurable event content and state-aware timing, and announces paused, ended, and archived events. Sponsor content and an anonymous events feed have no API and are absent by contract; the public demo mode remains the anonymous path |
| Authentication | Frontend complete | All auth surfaces share the AuthShell with consistent titles, link stacks, and error states. Primary navigation now reaches Scoreboard and Team, with an event_manage-gated Admin entry. Team invite codes have a wayfinding affordance on sign-in and account creation; the join form itself lives on Team |
| Challenges | Frontend complete | Current-state screenshot review, then replace typed solve/standing fixtures only after frontend approval |
| Scoreboard | Frontend complete | Resolve the transient 360px load overflow tracked under Known issues |
| Competitor profile | Frontend complete | Country and player-editable profile fields await the backend API; no frontend fabrication |
| Team | Frontend complete | Profile and roster management consolidated around the competitor profile language: avatar identity, live Event standing row (shared StatTile), roster Joined column. Create, join, invite rotation, captaincy transfer, removal, leave, and registration verified live with the seeded Foxden team |
| Admin submissions | Frontend complete | Current-state screenshot review, then replace typed audit fixtures only after frontend approval |
| Admin challenges | Frontend complete | Create flow verified end to end by automation. Edit, delete, attachments, instancer, admin-bot, and solves controls are absent because the API exposes create only; no frontend fabrication |
| Admin teams | Frontend complete | Inventory, search, transfer, merge, and submission deep links verified live against the seeded roster. Tokens, login links, avatar edit, and bans have no admin API and are absent by contract |
| Admin settings | Frontend complete | Presentation draft consumes the server presentation API when it exists |
| Responsive and accessibility | In progress | 360px pass, pinned and overflow behavior, keyboard chart/table exploration, reduced motion |
| Visual verification | Pending | Light/dark screenshots for challenges, scoreboard, profile, submissions and settings |

## Current batch

1. Stabilize the interrupted chart and profile work.
2. Rebuild the scoreboard as the primary rCTF-inspired signature surface.
3. Complete challenge detail information architecture.
4. Bring profiles and settings to frontend-complete states.
5. Add the submissions audit surface.
6. Validate and visually inspect before beginning backend work.

## Validation

- `pnpm --dir web check`
- `pnpm --dir web lint`
- `pnpm --dir web test`
- Interface-contract token scan

## Known issues

- **Scoreboard 360px transient load overflow.** On a 360px viewport the
  scoreboard page intermittently reports document-level horizontal overflow
  (scrollWidth 1385-1405) for roughly the first 250-500ms after navigation,
  in both dev and production builds. The matrix table width temporarily
  widens the page-root grid track before the table wrapper's overflow
  containment applies. The layout settles to a clean 302px content width
  within about a second; 30+ post-settle measurements in light and dark,
  rankings and matrix, found no overflow. Root cause and fix are still
  open: suspect the RAC table wrapper's scroll containment racing grid
  auto-track sizing during hydration. Reproduce with a 360px viewport,
  `?view=matrix`, and scrollWidth sampling every 250ms from navigation
  commit.
- **Missing favicon.** `/favicon.ico` returns 404, so Chromium logs a
  "Failed to load resource" console error on some navigations. Add an
  `app/icon` asset when brand art exists; no user-visible impact.
