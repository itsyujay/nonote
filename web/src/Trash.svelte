<script>
  import Icon from "./Icon.svelte";

  export let t = (key) => key;
  export let items = [];
  export let onRestore = () => {};
  export let onPurge = () => {};
  export let onEmpty = () => {};
  export let onClose = () => {};
</script>

<div
  class="overlay"
  role="dialog"
  aria-modal="true"
  tabindex="-1"
  on:click|self={onClose}
  on:keydown={(e) => {
    if (e.key === "Escape") onClose();
  }}
>
  <div class="card trash-card">
    <div class="settings-head">
      <h2>{t("trash.title")}</h2>
      {#if items.length}
        <button class="btn" on:click={onEmpty}>{t("trash.emptyAction")}</button>
      {/if}
      <button class="icon-btn" title={t("settings.close")} on:click={onClose}>
        <Icon name="x" />
      </button>
    </div>
    {#if items.length === 0}
      <p class="files-empty">{t("trash.empty")}</p>
    {:else}
      <div class="trash-list">
        {#each items as item (item.name)}
          <div class="trash-item">
            <div class="trash-main">
              <div class="trash-name">{item.original || item.name}</div>
              <div class="trash-meta">
                {item.kind === "dir" ? t("trash.folder") : t("trash.file")}
                · {new Date(item.at).toLocaleString()}{item.original ? "" : " · " + t("trash.unknown")}
              </div>
            </div>
            <button class="btn" disabled={!item.original} on:click={() => onRestore(item)}>
              {t("trash.restore")}
            </button>
            <button class="icon-btn danger" title={t("trash.purge")} on:click={() => onPurge(item)}>
              <Icon name="trash" size={14} />
            </button>
          </div>
        {/each}
      </div>
    {/if}
  </div>
</div>
