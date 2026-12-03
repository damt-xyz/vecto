import fs from 'node:fs';
import path from 'node:path';

// Single source for every outbound link on the site.
export const STORE_URL = 'https://apps.microsoft.com/detail/9PM61P4NC8J2';
export const REPO_URL = 'https://github.com/danielmevit/vecto';
export const RELEASES_URL = `${REPO_URL}/releases`;
export const SUPPORT_EMAIL = 'support@damt.xyz';

// The version has one home: Directory.Build.props at the repo root. Read it at build time rather than
// restate it here, or the site will eventually advertise a version that isn't the one on the releases page.
// Resolved from the working directory (site/), because import.meta.url points into a bundled chunk.
const props = fs.readFileSync(path.resolve(process.cwd(), '../Directory.Build.props'), 'utf8');
const match = props.match(/<Version>([^<]+)<\/Version>/);
if (!match) throw new Error('Could not read <Version> from Directory.Build.props');
export const VERSION = match[1];
