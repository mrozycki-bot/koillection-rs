import fs from 'fs';
import path from 'path';

/** The mock server under the name that the app may connect to. */
export const ALLOWED_MOCK_URL = process.env.MOCK_IMAGES_URL ?? 'http://mock-images';
/** The same server under a name that the default rules reject, because its address is private. */
export const REJECTED_MOCK_URL = process.env.MOCK_SERVER_URL ?? 'http://mock-http:80';

/** Makes the mock server serve `content` at `/name`. */
export function serveMockFile(name: string, content: Buffer): void {
  fs.writeFileSync(path.join(process.env.MOCK_SERVER_DIR ?? '/mock-http', name), content);
}
