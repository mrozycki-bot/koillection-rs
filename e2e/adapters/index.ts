import { Page } from '@playwright/test';
import { AppAdapter } from './adapter';
import { LegacyPhpAdapter } from './legacy-php';
import { YewSpaAdapter } from './yew-spa';

export function createAdapter(page: Page): AppAdapter {
  const target = process.env.TARGET ?? 'legacy-php';
  if (target === 'legacy-php') {
    return new LegacyPhpAdapter(page);
  }
  if (target === 'rust-yew') {
    return new YewSpaAdapter(page);
  }
  throw new Error(`Unsupported TARGET="${target}". Expected "legacy-php" or "rust-yew".`);
}
