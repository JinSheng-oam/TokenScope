<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import CustomSelect from "./CustomSelect.svelte";
  import ContentSkeleton from './ContentSkeleton.svelte';
  import type { Inspection } from "./agentSkillSourceTypes";
  import type { Provider } from "./agentCustomizationEntries";
  import {
    DEFAULT_PROVIDER_SYNC_PREFS,
    getProviderConfiguredSyncMode,
    type ProviderSyncPrefs,
  } from "./skillSyncPrefs";

  export let targetProviders: Provider[] = [];
  export let allTargetsSelected = false;
  export let providerSyncPrefs: ProviderSyncPrefs = DEFAULT_PROVIDER_SYNC_PREFS;
  export let busy: boolean;
  export let error: string;
  export let onInstall: (name: string) => void;
  export let onCancel: () => void;

  $: installButtonLabel = allTargetsSelected && targetProviders.length > 1
    ? `全部安装（${targetProviders.length}）` : `安装到已选 Agent（${targetProviders.length}）`;

  let skillName = "";
  let sourceInput = '';
  let inspection: Inspection | null = null;
  let candidatePath = '';
  $: sourceSkillOptions = (inspection?.candidates ?? []).map((item) => ({
    key: item.path,
    label: item.name,
    subtext: item.path || '仓库根目录',
  }));

  async function inspectSource() {
    busy = true; error = ''; inspection = null;
    try {
      inspection = await invoke<Inspection>('inspect_skill_source', { input: sourceInput });
      const first = inspection.candidates[0];
      if (!first) {
        inspection = null;
        error = '此来源中没有可安装的 Skill。';
        return;
      }
      candidatePath = first.path;
      skillName = first.name;
    } catch (e) { error = String(e); }
    finally { busy = false; }
  }

  function chooseCandidate() { skillName = inspection?.candidates.find((c) => c.path === candidatePath)?.name ?? ''; }

  async function installSource() {
    if (!inspection || !/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(skillName) || skillName.length > 64) { error = '名称使用小写字母、数字和连字符，最长 64 个字符。'; return; }
    if (!targetProviders.length) { error = '请至少选择一个目标 Agent。'; return; }
    busy = true; error = '';
    try {
      const syncModes: Record<string, string> = {};
      for (const p of targetProviders) {
        syncModes[p] = getProviderConfiguredSyncMode(providerSyncPrefs, p);
      }
      await invoke('install_skill_source', {
        id: { provider: 'library', root: 'tokenscope-skills', name: skillName },
        source: inspection.source,
        revision: inspection.revision,
        skillPath: candidatePath,
        targetProviders,
        syncModes,
      });
      onInstall(skillName);
    } catch (e) { error = String(e); }
    finally { busy = false; }
  }

</script>

<div class="create-form">
  <label for="source-url">GitHub 或 skills.sh 链接</label>
  <div class="source-entry">
    <input id="source-url" bind:value={sourceInput} disabled={busy}
      oninput={() => inspection = null} placeholder="https://skills.sh/owner/repo/skill" />
    <button type="button" class="btn-secondary" disabled={busy || !sourceInput.trim()}
      onclick={() => void inspectSource()}>{busy && !inspection ? '读取中…' : '读取仓库'}</button>
  </div>
  {#if inspection}
    <span>选择 skill</span>
    <CustomSelect
      bind:value={candidatePath}
      options={sourceSkillOptions}
      ariaLabel="选择要安装的 Skill"
      onChange={() => chooseCandidate()}
    />
    <details><summary>查看 SKILL.md 预览</summary><pre>{inspection.candidates.find((c) => c.path === candidatePath)?.preview}</pre></details>
    <label for="import-name">安装名称</label>
    <input id="import-name" bind:value={skillName} maxlength="64" />
    <p class="source-hint">{inspection.source.url} · {inspection.revision.slice(0, 12)}。请确认来源可信，skill 可能包含脚本。</p>
    <div class="form-btn-row">
      <button type="button" class="btn-primary" disabled={busy || !targetProviders.length} onclick={() => void installSource()}>{installButtonLabel}</button>
      <button type="button" class="btn-secondary" disabled={busy} onclick={onCancel}>返回技能库</button>
    </div>
  {:else if busy}
    <ContentSkeleton variant="form" label="正在读取技能来源" />
    <div><button type="button" class="btn-secondary" disabled>返回技能库</button></div>
  {:else}
    <div><button type="button" class="btn-secondary" disabled={busy} onclick={onCancel}>返回技能库</button></div>
  {/if}
</div>

<style>
  .source-entry {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .source-entry input { flex: 1 1 14rem; }

  /* Forms & Create/Import Panels */
  .create-form {
    display: flex;
    flex-direction: column;
    gap: 10px;
    max-width: 520px;
    padding: 20px;
    font-size: 0.75rem;
    color: var(--text-secondary);
  }

  .create-form :global(.select-dropdown) {
    max-width: none;
  }

  .create-form input {
    min-height: 2rem;
    min-width: 0;
    padding: 0 10px;
    font: inherit;
    font-size: 0.75rem;
    color: var(--text-primary);
    background: var(--bg-input);
    border: 1px solid var(--border-input);
    border-radius: var(--radius-sm);
  }

  .create-form input:focus {
    border-color: var(--brand-primary);
    outline: none;
  }

  .form-btn-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 6px;
  }

  .source-hint {
    font-size: 0.6875rem;
    color: var(--text-muted);
    line-height: 1.5;
    margin: 4px 0;
    overflow-wrap: anywhere;
  }

  details {
    color: var(--text-secondary);
    font-size: 0.71875rem;
  }

  summary {
    cursor: pointer;
    color: var(--brand-strong);
  }

  pre {
    max-height: 220px;
    overflow: auto;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font: 0.6875rem/1.5 var(--font-mono, monospace);
    background: var(--bg-secondary);
    padding: 8px;
    border-radius: var(--radius-xs);
    border: 1px solid var(--border-subtle);
  }

</style>
