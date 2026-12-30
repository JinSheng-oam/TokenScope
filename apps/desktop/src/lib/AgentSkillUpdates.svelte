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
  export let failedPhase: 'check' | 'update' | undefined = undefined;
  export let onAdopted: (info: UpdateInfo) => void;
  export let onApplyUpdate: () => Promise<string>;
  export let onCheckUpdate: (() => Promise<void>) | undefined = undefined;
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
        notice = `已自动检测到来源: ${detected}，请确认后点击纳管。`;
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

  const STATUS_META: Record<string, { label: string; tone: string }> = {
    current: { label: '已是最新', tone: 'exact' },
    available: { label: '有可用更新', tone: 'brand' },
    local_changes: { label: '本地已修改', tone: 'warn' },
    unsupported: { label: '未绑定来源', tone: 'muted' },
    unknown: { label: '版本未知', tone: 'warn' },
    error: { label: '检查失败', tone: 'danger' },
  };

  $: statusMeta = updateInfo
    ? (STATUS_META[updateInfo.status]
      ? {
          ...STATUS_META[updateInfo.status],
          label: updateInfo.status === 'error' && failedPhase === 'update'
            ? '更新失败'
            : STATUS_META[updateInfo.status].label,
        }
      : { label: '更新状态', tone: 'muted' })
    : null;
</script>

{#if updateInfo && statusMeta}
  <div class={`update-panel tone-${statusMeta.tone}`}>
    <div class="update-info-main">
      <span class={`status-dot tone-${statusMeta.tone}`} aria-hidden="true"></span>
      <span class={`status-badge tone-${statusMeta.tone}`}>{statusMeta.label}</span>
      <span class="update-info-detail">{updateInfo.detail}</span>
      {#if updateInfo.source}
        <span class="update-source-sep" aria-hidden="true">·</span>
        <span class="update-source-text" title={updateInfo.source}>{updateInfo.source}</span>
      {/if}
    </div>
    <div class="update-actions">
      {#if selected.kind === 'skill' && (updateInfo.status === 'unsupported' || (updateInfo.kind === 'manager' && (updateInfo.status === 'unknown' || updateInfo.status === 'local_changes')))}
        <button type="button" class="btn-secondary btn-compact" disabled={busy || updateBusy} onclick={() => void beginAdoptSkill()}>
          绑定来源
        </button>
      {/if}
      {#if updateInfo.status === 'available'}
        <button type="button" class="btn-primary btn-compact" disabled={busy || updateBusy || dirty} onclick={() => void applyUpdate()}>
          更新技能
        </button>
      {:else if updateInfo.status === 'error' && failedPhase === 'update'}
        <button type="button" class="btn-secondary btn-compact" disabled={busy || updateBusy || dirty} onclick={() => void applyUpdate()}>
          重试更新
        </button>
      {:else if updateInfo.status === 'error' && onCheckUpdate}
        <button type="button" class="btn-secondary btn-compact" disabled={busy || updateBusy || dirty} onclick={() => void onCheckUpdate()}>
          重新检查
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
    padding: 9px 12px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background: var(--bg-secondary);
    color: var(--text-secondary);
    font-size: 0.71875rem;
    line-height: 1.45;
  }

  .update-panel.tone-brand {
    background: color-mix(in srgb, var(--brand-subtle) 65%, var(--bg-card));
    border-color: var(--brand-border);
  }

  .update-panel.tone-exact {
    background: var(--color-exact-bg);
    border-color: var(--color-exact-border);
  }

  .update-panel.tone-warn {
    background: var(--color-estimated-bg);
    border-color: var(--color-estimated-border);
  }

  .update-panel.tone-danger {
    background: var(--color-danger-bg);
    border-color: var(--color-danger-border);
  }

  .update-info-main {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px 8px;
    min-width: 0;
  }

  .status-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    flex-shrink: 0;
    background: var(--text-muted);
  }

  .status-dot.tone-brand { background: var(--brand-primary); }
  .status-dot.tone-exact { background: var(--color-exact); }
  .status-dot.tone-warn { background: var(--color-estimated); }
  .status-dot.tone-danger { background: var(--color-danger); }

  .status-badge {
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
  }

  .status-badge.tone-brand { color: var(--brand-text); }
  .status-badge.tone-exact { color: var(--color-exact); }
  .status-badge.tone-warn { color: var(--color-estimated); }
  .status-badge.tone-danger { color: var(--color-danger); }

  .update-info-detail {
    color: var(--text-secondary);
  }

  .update-source-sep {
    color: var(--text-muted);
  }

  .update-source-text {
    font-family: var(--font-mono);
    font-size: 0.6875rem;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 280px;
  }

  .update-actions {
    display: flex;
    gap: 6px;
    flex-shrink: 0;
  }

  .adopt-panel {
    margin-top: 8px;
    padding: 12px 14px;
    background: var(--bg-card);
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    display: flex;
    flex-direction: column;
    gap: 8px;
    font-size: 0.75rem;
  }

  .adopt-title {
    display: flex;
    justify-content: space-between;
    align-items: center;
    color: var(--text-primary);
  }

  .adopt-form {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-width: 520px;
    margin-top: 2px;
  }

  .adopt-form input,
  .adopt-form select {
    height: 30px;
    padding: 0 8px;
    font: inherit;
    font-size: 0.75rem;
    color: var(--text-primary);
    background: var(--bg-secondary);
    border: 1px solid var(--border-input);
    border-radius: var(--radius-sm);
  }

  .adopt-buttons {
    display: flex;
    gap: 8px;
    margin-top: 2px;
  }

</style>
