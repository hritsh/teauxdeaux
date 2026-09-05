import { homedir } from 'node:os';
import { join } from 'node:path';

export const APP = 'teauxdeaux';

/** ~/.config/teauxdeaux — holds data.db, config.toml, images/, logs/ */
export function dataDir(): string {
  return process.env.TEAUXDEAUX_DIR || join(homedir(), '.config', APP);
}
export const imagesDir = () => join(dataDir(), 'images');
export const logsDir = () => join(dataDir(), 'logs');
export const configPath = () => join(dataDir(), 'config.toml');
