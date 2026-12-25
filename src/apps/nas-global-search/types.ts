export type FileType = 'folder' | 'document' | 'image' | 'audio' | 'video' | 'archive';

export type SearchScope = 'all' | 'apps' | 'settings' | 'files';

export type AppOrigin = '' | 'system' | 'installed';

/** An application that answers the `search` capability, reached on its own path. */
export interface SearchProvider {
  app: string;
  endpoint: string;
  version: number;
}

/** `app_id` and `target` say where the shell opens the result. */
export interface SearchResult {
  id: string;
  name: string;
  path: string;
  type: FileType;
  extension: string;
  size: number;
  modified: string;
  app_id: string;
  target: string;
}

export interface FileSearch {
  results: SearchResult[];
  failed: string[];
}

export interface SearchEntry {
  key: string;
  kind: 'app' | 'setting' | 'file';
  title: string;
  detail: string;
  icon?: string;
  app: string;
  query?: string;
  location?: string;
}

export type SearchSortColumn = 'name' | 'path' | 'type' | 'size' | 'modified';
