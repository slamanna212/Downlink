import '@testing-library/jest-dom/vitest';
import { configure } from '@testing-library/react';

// Page tests render the whole app over the mock backend and wait on several IPC round trips. On a
// loaded CI runner (or with every file running in parallel) that regularly passes the 1 s default,
// so findBy*/waitFor get a budget that fits a full-app render. Vitest's 5 s test timeout still applies.
configure({ asyncUtilTimeout: 4000 });
