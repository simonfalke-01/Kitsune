import '@testing-library/jest-dom/vitest';

import { cleanup } from '@testing-library/react';
import { afterEach } from 'vitest';

// Node 26 defines experimental web-storage accessors on globalThis: localStorage
// resolves to undefined without --localstorage-file and sessionStorage is
// process-wide. Vitest keeps them because it does not replace keys Node already
// owns, which would shadow the isolated jsdom storage each test file relies on.
// Forward both keys to the jsdom window to restore per-file storage semantics.
const jsdomWindow = (globalThis as { jsdom?: { window: typeof globalThis } }).jsdom?.window;

if (jsdomWindow) {
  for (const storageKey of ['localStorage', 'sessionStorage'] as const) {
    Object.defineProperty(globalThis, storageKey, {
      get() {
        return jsdomWindow[storageKey];
      },
      configurable: true
    });
  }
}

afterEach(() => {
  cleanup();
});
