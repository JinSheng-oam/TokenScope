<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { confirmDialog } from "./dialogStore";
  import type { Entry } from "./agentCustomizationEntries";
  import type { Inspection, UpdateInfo } from "./agentSkillSourceTypes";

  export let selected: Entry;
  export let updateInfo: UpdateInfo | null;
  export let updateBusy: boolean;
  export let busy: boolean;
  export let dirty: boolean;
  export let error: string;
  export let notice: string;
  export let onAdopted: (info: UpdateInfo) => void;
  export let onApplyUpdate: () => Promise<string>;
  export let onContent: (value: string | null) => void;

  // Adopt state
  let adopting = false;
  let adoptSourceInput = '';
  let adoptCandidates: { path: string; name: string }[] = [];
  let adoptCandidatePath = '';
  let adoptingBusy = false;

  async function beginAdoptSkill() {
    if (selected.kind !== 'skill') return;
    adopting = true;
    error = '';
    notice = '';
    adoptSourceInput = '';
    adoptCandidates = [];
    adoptCandidatePath = '';
    try {
      const detected = await invoke<string | null>('detect_skill_source', { id: selected.id });
      if (detected) {
        adoptSourceInput = detected;
        notice = `已自动检测到 Git 来源: ${detected}，请确认后点击纳管。`;
      }
    } catch (e) {
      error = `自动检测来源失败：${String(e)}`;
    }
  }

  async function confirmAdoptSkill() {
    const trimmed = adoptSourceInput.trim();
    if (!trimmed) {
      error = '请输入 GitHub 仓库或 skills.sh 来源地址';
      return;
    }
    adoptingBusy = true;
    error = '';
    notice = '';
    try {
      const info = await invoke<UpdateInfo>('adopt_skill_source', {
        id: selected.id,
        sourceInput: trimmed,
        candidatePath: adoptCandidatePath || null,
      });
      adopting = false;
      adoptCandidates = [];
      adoptCandidatePath = '';
      notice = `纳管成功：${info.detail}`;
      onAdopted(info);
    } catch (e) {
      const message = String(e);
      if (message.includes('多个 skill') && !adoptCandidatePath) {
        try {
          const preview = await invoke<Inspection>('inspect_skill_source', { input: trimmed });
          adoptCandidates = preview.candidates.map((c) => ({ path: c.path, name: c.name }));
          adoptCandidatePath = adoptCandidates[0]?.path ?? '';
          notice = '来源包含多个 skill，请选择要绑定的子目录后重试纳管。';
          return;
        } catch (inspectErr) {
          error = `${message}（拉取候选列表失败：${String(inspectErr)}）`;
          return;
        }
      }
      error = message;
    } finally {
      adoptingBusy = false;
    }
  }

  async function applyUpdate() {
    if (!updateInfo || dirty || updateBusy) return;
    const msg = '将从来源更新此 skill；更新前会再次检查本地文件是否被修改。继续？';
    if (!(await confirmDialog({ title: '确认更新 Skill', message: msg, confirmText: '继续更新' }))) return;
    busy = true; error = ''; notice = '';
    try {
      notice = await onApplyUpdate();
      const value = await invoke<string | null>('read_customization', { id: selected.id });
      onContent(value);
    } catch (e) { error = String(e); }
    finally { busy = false; }
  }

</script>

{#if updateInfo}
  <div class="update-panel">
    <div class="update-info-text">
      <strong>更新状态：</strong>{updateInfo.detail}
      {#if updateInfo.source} · <span>{updateInfo.source}</span>{/if}
    </div>
    <div class="update-actions">
      {#if updateInfo.status === 'unsupported' && selected.kind === 'skill'}
        <button type="button" class="btn-primary btn-compact" disabled={busy || updateBusy} onclick={() => void beginAdoptSkill()}>
          纳入更新管理
        </button>
      {/if}
      {#if updateInfo.status === 'available'}
        <button type="button" class="btn-secondary btn-compact" disabled={busy || updateBusy || dirty} onclick={() => void applyUpdate()}>
          更新 skill
        </button>
      {/if}
    </div>
  </div>
{/if}

{#if adopting}
  <div class="adopt-panel">
    <div class="adopt-title">
      <strong>纳入更新管理（绑定来源仓库）</strong>
      <button type="button" class="btn-compact" disabled={adoptingBusy} onclick={() => { adopting = false; adoptCandidates = []; adoptCandidatePath = ''; }}>✕</button>
    </div>
    <div class="adopt-form">
      <label for="adopt-source">GitHub 仓库或 skills.sh 地址：</label>
      <input
        id="adopt-source"
        bind:value={adoptSourceInput}
        disabled={adoptingBusy}
        placeholder="https://github.com/owner/repo"
      />
      {#if adoptCandidates.length > 0}
        <label for="adopt-candidate">选择技能子目录：</label>
        <select id="adopt-candidate" bind:value={adoptCandidatePath} disabled={adoptingBusy}>
          {#each adoptCandidates as candidate (candidate.path)}
            <option value={candidate.path}>{candidate.name} ({candidate.path || '根目录'})</option>
          {/each}
        </select>
      {/if}
      <div class="adopt-buttons">
        <button type="button"
          class="btn-primary"
          disabled={adoptingBusy || !adoptSourceInput.trim()}
          onclick={() => void confirmAdoptSkill()}
        >
          {adoptingBusy ? '正在拉取验证并绑定…' : '确认纳管'}
        </button>
        <button type="button" class="btn-secondary" disabled={adoptingBusy} onclick={() => { adopting = false; adoptCandidates = []; adoptCandidatePath = ''; }}>取消</button>
      </div>
    </div>
  </div>
{/if}

<style>
  /* Update and Adopt Panels */
  .update-panel {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    padding: 8px 18px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--brand-subtle);
    color: var(--brand-text);
    font-size: 0.71875rem;
  }

  .update-actions {
    display: flex;
    gap: 6px;
    flex-shrink: 0;
  }

  .adopt-panel {
    padding: 12px 18px;
    background: var(--color-estimated-bg);
    border-bottom: 1px solid var(--color-estimated-border);
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 0.75rem;
  }

  .adopt-title {
    display: flex;
    justify-content: space-between;
    align-items: center;
    color: var(--color-estimated);
  }

  .adopt-form {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-width: 520px;
    margin-top: 4px;
  }

  .adopt-form input {
    height: 30px;
    padding: 0 8px;
    font: inherit;
    font-size: 0.75rem;
    background: var(--bg-card);
    border: 1px solid var(--border-input);
    border-radius: var(--radius-sm);
  }

  .adopt-buttons {
    display: flex;
    gap: 8px;
  }

</style>
