<script>
  import Icon from "./Icon.svelte";

  export let t = (key) => key;
  export let theme = "system";
  export let accent = "auto";
  export let lang = "system";
  export let onTheme = () => {};
  export let onAccent = () => {};
  export let onLang = () => {};
  export let onClose = () => {};

  const ACCENTS = [
    { id: "blue", color: "#2563eb" },
    { id: "green", color: "#16a34a" },
    { id: "orange", color: "#ea580c" },
    { id: "red", color: "#dc2626" },
    { id: "cyan", color: "#0891b2" },
  ];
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
  <div class="card settings">
    <div class="settings-head">
      <h2>{t("settings.title")}</h2>
      <button class="icon-btn" title={t("settings.close")} on:click={onClose}>
        <Icon name="x" />
      </button>
    </div>

    <section>
      <h3>{t("settings.appearance")}</h3>
      <div class="settings-label">{t("settings.theme")}</div>
      <div class="segment">
        {#each ["system", "light", "dark"] as mode (mode)}
          <button class:active={theme === mode} on:click={() => onTheme(mode)}>
            {t("theme." + mode)}
          </button>
        {/each}
      </div>
      <div class="settings-label">{t("settings.accent")}</div>
      <div class="swatches">
        <button class:active={accent === "auto"} title={t("settings.auto")} on:click={() => onAccent("auto")}>
          <span class="swatch auto"></span>
        </button>
        {#each ACCENTS as a (a.id)}
          <button
            class:active={accent === a.color}
            title={a.id}
            style={`--sw:${a.color}`}
            on:click={() => onAccent(a.color)}
          >
            <span class="swatch"></span>
          </button>
        {/each}
        <label class="custom-color" title={t("settings.custom")}>
          <input
            type="color"
            value={accent === "auto" ? "#000000" : accent}
            on:input={(e) => onAccent(e.currentTarget.value)}
          />
        </label>
      </div>
    </section>

    <section>
      <h3>{t("settings.language")}</h3>
      <div class="segment">
        <button class:active={lang === "system"} on:click={() => onLang("system")}>
          {t("settings.languageSystem")}
        </button>
        <button class:active={lang === "zh"} on:click={() => onLang("zh")}>中文</button>
        <button class:active={lang === "en"} on:click={() => onLang("en")}>English</button>
      </div>
    </section>
  </div>
</div>
