import type { SkillLibraryItem } from './skillLibraryTypes';

const STORAGE_KEY = 'tokenscope.skillManagement.v1';
export type SkillManagement = Map<string, boolean>;

export function readSkillManagement(): SkillManagement {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? '{}');
    if (saved && typeof saved === 'object' && !Array.isArray(saved)) {
      return new Map(Object.entries(saved).filter(
        (entry): entry is [string, boolean] => entry[0].startsWith('skill:') && typeof entry[1] === 'boolean'
      ));
    }
  } catch {
    // Start with the discovered defaults if the saved preferences cannot be read.
  }
  return new Map();
}

export function saveSkillManagement(management: SkillManagement) {
  localStorage.setItem(STORAGE_KEY, JSON.stringify(Object.fromEntries(management)));
}

export function trySaveSkillManagement(management: SkillManagement): string | null {
  try {
    saveSkillManagement(management);
    return null;
  } catch (e) {
    return String(e);
  }
}

export function isSkillManaged(item: SkillLibraryItem, management: SkillManagement): boolean {
  if (item.builtin) return false;
  return management.get(item.key) ?? (item.primary_id.provider === 'library'
    || item.source.source_type === 'import'
    || item.source.source_type === 'git' || item.source.source_type === 'skills.sh');
}
