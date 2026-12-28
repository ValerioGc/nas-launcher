import type { CatalogueEntry } from '@/apps/nas-app-manager/types';

const ID = /^[\w-]{1,64}$/;
const REPOSITORY = /^[\w.-]+(\/[\w.-]+)+$/;
const ASSET = /^[^\s/\\]{1,200}$/;

/**
 * Whether an entry has everything the launcher needs. Logo, description and token are optional,
 * and the category stays optional for an entry that was saved without one.
 */
export function entryComplete(entry: CatalogueEntry, existing: boolean): boolean {
  return (
    ID.test(entry.id) &&
    entry.name.trim() !== '' &&
    (existing || entry.category !== null) &&
    REPOSITORY.test(entry.repository) &&
    ASSET.test(entry.asset)
  );
}
