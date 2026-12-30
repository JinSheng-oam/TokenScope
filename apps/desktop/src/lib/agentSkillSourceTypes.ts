export type Source = { url: string; branch: string | null; subpath: string | null; skill: string | null };
export type Inspection = { source: Source; revision: string; candidates: { path: string; name: string; preview: string }[] };
export type UpdateInfo = { kind: string; source: string | null; status: string; detail: string };
export type UpdateOutcome = { detail: string; updated_at_ms: number | null };
export type SkillSummary = {
  skill_name: string;
  brief?: string;
  overview: string;
  scenarios?: string;
  usage_guide: string;
  raw_response: string;
  model: string;
  updated_at_ms: number;
  content_hash?: string | null;
  prompt_version?: number | null;
  stale?: boolean;
};
