<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";

  const isHome = $derived(libraryStore.activeSection === "home");
</script>

<header
  class="flex h-15 shrink-0 items-center justify-center gap-2 border-b px-6"
  style="background-color: var(--md-sys-color-surface); border-color: var(--md-sys-color-outline-variant);"
>
  <button
    type="button"
    class="flex h-10 w-10 shrink-0 items-center justify-center rounded-[var(--md-sys-shape-button-small)] border transition-colors"
    style="background-color: {isHome
      ? 'var(--md-sys-color-primary-container)'
      : 'var(--md-sys-color-surface-container-high)'}; color: {isHome
      ? 'var(--md-sys-color-on-primary-container)'
      : 'var(--md-sys-color-on-surface-variant)'}; border-color: var(--md-sys-color-outline-variant);"
    onclick={() => libraryStore.setSection("home")}
    title="Домой"
    aria-label="Домой"
  >
    <Icon name="home" filled={isHome} size={21} />
  </button>

  <div
    class="flex h-10 w-full max-w-md items-center gap-2 rounded-[var(--md-sys-shape-text-field)] border px-4 transition-colors focus-within:border-[var(--md-sys-color-primary)]"
    style="background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant);"
  >
    <Icon name="search" size={19} class="shrink-0 opacity-70" />
    <input
      type="text"
      value={libraryStore.searchQuery}
      oninput={(e) => {
        const val = (e.currentTarget as HTMLInputElement).value;
        libraryStore.searchQuery = val;
        libraryStore.scheduleFtsSearch(val);
      }}
      placeholder="Поиск треков, альбомов, исполнителей..."
      class="min-w-0 flex-1 bg-transparent text-sm outline-none placeholder:text-[var(--md-sys-color-on-surface-variant)]"
      style="color: var(--md-sys-color-on-surface);"
      aria-label="Поиск по фонотеке"
    />
    {#if libraryStore.searchQuery}
      <button
        type="button"
        class="flex h-10 w-10 shrink-0 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
        style="color: var(--md-sys-color-on-surface-variant);"
        onclick={() => {
          libraryStore.searchQuery = "";
          libraryStore.scheduleFtsSearch("");
        }}
        aria-label="Очистить поиск"
      >
        <Icon name="close" size={16} />
      </button>
    {/if}
  </div>
</header>
