# Device-local reading preferences, bookmarks and resume (#41)

Public reading remains 100% functional with JavaScript and browser storage disabled. Optional
progressive-enhancement controls are served from `GET /assets/reader.js` under strict
same-origin CSP (`script-src 'self'`).

## Device-local storage model

- Stored solely in `window.localStorage` under key `worldnews.reader.v1`.
- **Zero network transmission**: no reading history, preference, bookmark, or scroll position
  is ever sent to the server; no user accounts or tracking analytics exist.
- **Private browsing / storage failure**: gracefully detected via `storageAvailable()`; if
  blocked, reading continues uninterrupted and an accessible status notice explains that
  preferences will not persist.
- **Revision-aware resume**: scroll progress is keyed to `(storyId, revisionId)`. If the
  published revision has changed since last visit, the reader is notified instead of silently
  jumping to a stale offset. Visiting a `410 Gone` withdrawn story clears any stored scroll
  position cleanly.
- **Clear / Reset / Export / Import**: one-click reset removes all local preferences, bookmarks,
  and positions. Export writes a version-1 JSON file; import enforces a 256 KiB size cap and
  strict schema validation (`version === 1`, allowlisted paper/density/font/textSize, bounded
  `<= 200` bookmarks with safe IDs).
