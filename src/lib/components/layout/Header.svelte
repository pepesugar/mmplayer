<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";

  const isHome = $derived(libraryStore.activeSection === "home");
</script>

<header
  class="flex h-14 shrink-0 items-center justify-center gap-2.5 border-b px-4"
  style="background-color: var(--md-sys-color-surface); border-color: var(--md-sys-color-outline-variant);"
>
  <button
    type="button"
    class="flex h-10 w-10 items-center justify-center rounded-full transition-colors"
    style="background-color: {isHome
      ? 'var(--md-sys-color-secondary-container)'
      : 'var(--md-sys-color-surface-container-high)'}; color: {isHome
      ? 'var(--md-sys-color-on-secondary-container)'
      : 'var(--md-sys-color-on-surface-variant)'};"
    onclick={() => libraryStore.setSection("home")}
    title="Домой"
    aria-label="Домой"
  >
    <Icon name="home" filled={isHome} size={22} />
  </button>

  <div
    class="flex h-10 w-full max-w-md items-center gap-2 rounded-full border px-3.5 transition-colors focus-within:border-[var(--md-sys-color-primary)]"
    style="background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant);"
  >
    <Icon name="search" size={20} class="shrink-0 opacity-75" />
    <input
      type="text"
      bind:value={libraryStore.searchQuery}
      placeholder="Поиск треков, альбомов, исполнителей..."
      class="min-w-0 flex-1 bg-transparent text-sm outline-none placeholder:opacity-60"
      style="color: var(--md-sys-color-on-surface);"
      aria-label="Поиск по фонотеке"
    />
    {#if libraryStore.searchQuery}
      <button
        type="button"
        class="flex h-6 w-6 items-center justify-center rounded-full hover:bg-white/10"
        style="color: var(--md-sys-color-on-surface-variant);"
        onclick={() => (libraryStore.searchQuery = "")}
        aria-label="Очистить поиск"
      >
        <Icon name="close" size={16} />
      </button>
    {/if}
  </div>
</header>
