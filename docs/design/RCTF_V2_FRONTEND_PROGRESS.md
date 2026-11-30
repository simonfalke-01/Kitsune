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
| Scoreboard | Frontend complete | Rankings and matrix verified clean at 1440px and 360px after the tab-panel and visually-hidden-label overflow fixes |
| Competitor profile | Frontend complete | Country and player-editable profile fields await the backend API; no frontend fabrication |
| Team | Frontend complete | Profile and roster management consolidated around the competitor profile language: avatar identity, live Event standing row (shared StatTile), roster Joined column. Create, join, invite rotation, captaincy transfer, removal, leave, and registration verified live with the seeded Foxden team |
| Admin submissions | Frontend complete | Current-state screenshot review, then replace typed audit fixtures only after frontend approval |
| Admin challenges | Frontend complete | Create flow verified end to end by automation. Edit, delete, attachments, instancer, admin-bot, and solves controls are absent because the API exposes create only; no frontend fabrication |
| Admin teams | Frontend complete | Inventory, search, transfer, merge, and submission deep links verified live against the seeded roster. Tokens, login links, avatar edit, and bans have no admin API and are absent by contract |
| Admin settings | Frontend complete | Presentation draft consumes the server presentation API when it exists |
| Responsive and accessibility | Frontend complete | All 18 routes render without overflow, console errors, or unnamed controls at 1440px and 360px. The scoreboard 360px overflow is fixed at the source (tab panels and visually-hidden labels inside scrollable tables). Keyboard table exploration and reduced motion verified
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

- **Missing favicon.** `/favicon.ico` returns 404, so Chromium logs a
  "Failed to load resource" console error on some navigations. Add an
  `app/icon` asset when brand art exists; no user-visible impact.
