<script lang="ts">
  import { icons } from './icons';
  import { PROVIDER_BADGE_MAP } from './providerBadges';
  import type { SkillLibraryItem } from './skillLibraryTypes';

  let { items, disabled, onImport, onImportFolder, onCancel }: {
    items: SkillLibraryItem[];
    disabled: boolean;
    onImport: (keys: string[]) => void;
    onImportFolder: (path: string, name: string) => Promise<void>;
    onCancel: () => void;
  } = $props();
  let query = $state('');
  let selected = $state<string[]>([]);
  let path = $state('');
  let name = $state('');
  let error = $state('');
  let importing = $state(false);
  const providers = (item: SkillLibraryItem) =>
    [...new Set(item.deployments.map((entry) => PROVIDER_BADGE_MAP[entry.provider].shortLabel))].join('、');
  let matches = $derived(items.filter((item) =>
    [item.name, item.path, providers(item)].join(' ').toLowerCase().includes(query.trim().toLowerCase())));
  let keys = $derived(items.filter((item) => selected.includes(item.key)).map((item) => item.key));

  function adoptSelected() {
    error = '';
    try { onImport(keys); }
    catch (e) { error = String(e); }
  }

  async function copyFolder(event: SubmitEvent) {
    event.preventDefault();
    if (disabled || importing) return;
    importing = true;
    error = '';
    try { await onImportFolder(path, name.trim()); }
    catch (e) { error = String(e); }
    finally { importing = false; }
  }

  function suggestName() {
    if (name.trim()) return;
    const folder = path.trim().replace(/^"(.*)"$/, '$1').split(/[\\/]/).filter(Boolean).at(-1);
    if (folder && /^[A-Za-z0-9_-]{1,128}$/.test(folder)) name = folder;
  }
</script>

<section class="local-import">
  <div class="section-head">
    <div>
      <h2>选择已有技能</h2>
      <p>在原位置纳入管理，保留当前 Agent 安装和启停状态。</p>
    </div>
    <input type="search" aria-label="搜索本机技能" placeholder="搜索名称、Agent 或路径" bind:value={query} />
  </div>

  {#if matches.length}
    <div class="candidates" role="group" aria-label="本机未纳入管理的技能">
      {#each matches as item (item.key)}
        <label class="candidate">
          <input type="checkbox" value={item.key} bind:group={selected} disabled={disabled || importing} />
          <span class="candidate-text">
            <strong>{item.name}</strong>
            <span title={item.path}>{item.path}</span>
          </span>
          <span class="agents">{providers(item)}</span>
        </label>
      {/each}
    </div>
  {:else}
    <p class="empty">{query ? '没有匹配的技能。' : '没有待纳入的本机技能。'}</p>
  {/if}

  <div class="actions">
    <button type="button" class="btn-primary" disabled={disabled || importing || !keys.length}
      onclick={adoptSelected}>纳入管理{keys.length ? `（${keys.length}）` : ''}</button>
    <button type="button" class="btn-secondary" disabled={importing} onclick={onCancel}>返回技能库</button>
  </div>

  <details>
    <summary>从其他文件夹导入</summary>
    <form onsubmit={copyFolder}>
      <label for="local-skill-folder">包含 SKILL.md 的文件夹</label>
      <input id="local-skill-folder" required placeholder="粘贴完整文件夹路径"
        bind:value={path} onblur={suggestName} />
      <label for="local-skill-name">技能名称</label>
      <input id="local-skill-name" required maxlength="128" pattern="[A-Za-z0-9_\-]+"
        placeholder="例如 code-review" bind:value={name} />
      <p>将副本导入 TokenScope 技能库。原文件夹保留在原处。</p>
      <button type="submit" class="btn-secondary" disabled={disabled || importing || !path.trim() || !name.trim()}>
        {@html icons.copy} {importing ? '正在复制…' : '复制并纳入管理'}
      </button>
    </form>
  </details>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</section>

<style>
  .local-import { display: grid; gap: 12px; padding: 16px; }
  .section-head { display: flex; align-items: end; justify-content: space-between; flex-wrap: wrap; gap: 12px; }
  h2 { margin: 0; font-size: 0.9375rem; }
  p { margin: 5px 0 0; color: var(--text-secondary); font-size: 0.8125rem; }
  input:not([type="checkbox"]) {
    box-sizing: border-box;
    max-width: 100%;
    min-height: 34px;
    padding: 5px 9px;
    border: 1px solid var(--border-input);
    border-radius: var(--radius-sm);
    background: var(--bg-input);
    color: var(--text-primary);
    font: inherit;
    font-size: 0.8125rem;
  }
  .candidates { max-height: min(37vh, 340px); overflow: auto; border: 1px solid var(--border-subtle); border-radius: var(--radius-md); }
  .candidate { display: flex; align-items: center; gap: 10px; padding: 8px 10px; cursor: pointer; }
  .candidate + .candidate { border-top: 1px solid var(--border-subtle); }
  .candidate:is(:hover, :focus-within) { background: var(--bg-card-hover); }
  .candidate input { accent-color: var(--brand-primary); }
  .candidate-text { flex: 1; display: grid; gap: 2px; min-width: 0; font-size: 0.8125rem; }
  .candidate-text span, .candidate-text strong { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .candidate-text span, .agents { color: var(--text-secondary); font-size: 0.75rem; }
  .agents { max-width: 33%; overflow-wrap: anywhere; text-align: right; }
  .actions { display: flex; flex-wrap: wrap; gap: 8px; }
  .empty { padding: 14px 0; }
  details { border-top: 1px solid var(--border-subtle); padding-top: 12px; }
  summary { cursor: pointer; color: var(--brand-strong); font-size: 0.8125rem; }
  form { display: grid; gap: 6px; max-width: 34rem; padding-top: 10px; font-size: 0.8125rem; }
  form button { justify-self: start; margin-top: 6px; }
  form button :global(svg) { width: 15px; height: 15px; }
  .error { color: var(--color-danger); }
</style>
