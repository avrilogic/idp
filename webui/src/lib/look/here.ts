import { browserName } from '../account/browser.js';
import type { Program } from './way.js';

/** This browser, as people call it. */
export const here = (): string => browserName(navigator.userAgent);

export const goalName = (goal?: Program | null): string => (goal === null ? 'Your account' : (goal?.name ?? 'The program'));
