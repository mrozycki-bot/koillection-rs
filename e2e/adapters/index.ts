import { Page } from '@playwright/test';
import { AppAdapter } from './adapter';
import { LegacyPhpAdapter } from './legacy-php';

export function createAdapter(page: Page): AppAdapter {
  const target = process.env.TARGET ?? 'legacy-php';
  if (target === 'legacy-php') {
    return new LegacyPhpAdapter(page);
  }
  throw new Error(`Unsupported TARGET="${target}". YewSpaAdapter will be added in Stage 2.`);
}
