<script>
  import Icon from "./Icon.svelte";

  export let t = (key) => key;
  export let items = [];
  export let onInsert = () => {};
  export let onCopy = () => {};
  export let onDelete = () => {};
  export let onClose = () => {};

  const fileUrl = (path) => "/files/" + path;
  const isImage = (path) => /\.(png|jpe?g|gif|webp|svg|avif|bmp)$/i.test(path);

  function size(bytes) {
    if (!bytes) return "0 KB";
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  }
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
  <div class="card files-card">
    <div class="settings-head">
      <h2>{t("attach.title")}</h2>
      <button class="icon-btn" title={t("settings.close")} on:click={onClose}>
        <Icon name="x" />
      </button>
    </div>
    {#if items.length === 0}
      <p class="files-empty">{t("attach.empty")}</p>
    {:else}
      <div class="files-grid">
        {#each items as a (a.path)}
          <div class="file-item">
            <a class="file-thumb" href={fileUrl(a.path)} target="_blank" rel="noopener" title={a.name}>
              {#if isImage(a.path)}
                <img src={fileUrl(a.path)} alt={a.name} loading="lazy" />
              {:else}
                <Icon name="file" size={26} />
              {/if}
            </a>
            <div class="file-name" title={a.path}>{a.name}</div>
            <div class="file-meta">{size(a.size)}</div>
            <div class="file-actions">
              <button class="btn" on:click={() => onInsert(a.path)}>{t("attach.insert")}</button>
              <button class="btn" on:click={() => onCopy(a.path)}>{t("attach.copy")}</button>
              <button class="icon-btn danger" title={t("app.delete")} on:click={() => onDelete(a.path)}>
                <Icon name="trash" size={14} />
              </button>
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </div>
</div>
