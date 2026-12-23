<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { playerStore } from "$lib/stores/player.svelte";
  import type { LibrarySection } from "$lib/types";

  const navItems: Array<{ id: LibrarySection; label: string; icon: string }> = [
    { id: "tracks", label: "Треки", icon: "music_note" },
    { id: "albums", label: "Альбомы", icon: "album" },
    { id: "artists", label: "Исполнители", icon: "person" },
    { id: "genres", label: "Жанры", icon: "category" },
    { id: "playlists", label: "Плейлисты", icon: "library_music" },
  ];

  const expanded = $derived(libraryStore.sidebarExpanded);
</script>

<aside
  class="flex h-full shrink-0 flex-col py-3 transition-[width] duration-200"
  style="width: {expanded ? '236px' : '74px'}; background-color: var(--md-sys-color-background);"
>
  <!-- Top header: brand + collapse toggle -->
  <div
    class="mb-4 flex items-center px-3"
    class:justify-between={expanded}
    class:justify-center={!expanded}
  >
    {#if expanded}
      <span
        class="truncate pl-3 text-base font-semibold tracking-tight"
        style="color: var(--md-sys-color-on-surface);"
      >
        MM Player
      </span>
    {/if}
    <button
      type="button"
      class="flex h-11 w-11 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
      style="color: var(--md-sys-color-on-surface-variant);"
      onclick={() => libraryStore.toggleSidebar()}
      title={expanded ? "Свернуть панель" : "Развернуть панель"}
      aria-label={expanded ? "Свернуть панель" : "Развернуть панель"}
    >
      <Icon name={expanded ? "left_panel_close" : "left_panel_open"} size={21} />
    </button>
  </div>

  <!-- Shuffle library CTA -->
  <div class="mb-4 px-3">
    <button
      type="button"
      class="flex h-11 w-full items-center rounded-[var(--md-sys-shape-fab)] font-medium shadow-sm transition-transform hover:brightness-105 active:scale-[0.98]"
      class:justify-center={!expanded}
      class:gap-2.5={expanded}
      class:px-4={expanded}
      style="background-color: var(--md-sys-color-primary); color: var(--md-sys-color-on-primary);"
      onclick={() => playerStore.playLibraryShuffled()}
      title="Вперемешку"
      aria-label="Запустить фонотеку вперемешку"
    >
      <Icon name="play_circle" filled size={22} />
      {#if expanded}
        <span class="truncate text-sm font-semibold">Вперемешку</span>
      {/if}
    </button>
  </div>

  <!-- Navigation items (M3 Primary Container pill for active section) -->
  <nav class="flex flex-1 flex-col gap-1.5 px-3" aria-label="Разделы фонотеки">
    {#each navItems as item (item.id)}
      {@const active = libraryStore.activeSection === item.id}
      <button
        type="button"
        class="flex h-11 w-full items-center rounded-full transition-colors {active
          ? ''
          : 'hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]'}"
        class:justify-center={!expanded}
        class:gap-3={expanded}
        class:px-4={expanded}
        style="background-color: {active
          ? 'var(--md-sys-color-secondary-container)'
          : 'transparent'}; color: {active
          ? 'var(--md-sys-color-on-secondary-container)'
          : 'var(--md-sys-color-on-surface-variant)'};"
        onclick={() => libraryStore.setSection(item.id)}
        title={item.label}
        aria-current={active ? "page" : undefined}
      >
        <Icon name={item.icon} filled={active} size={22} />
        {#if expanded}
          <span class="truncate text-sm font-medium">{item.label}</span>
        {/if}
      </button>
    {/each}
  </nav>

  <!-- Bottom pinned settings -->
  <div class="mt-auto px-3 pt-2">
    <button
      type="button"
      class="flex h-11 w-full items-center rounded-full transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
      class:justify-center={!expanded}
      class:gap-3={expanded}
      class:px-4={expanded}
      style="color: var(--md-sys-color-on-surface-variant);"
      onclick={() => modalStore.openSettings("themes")}
      title="Настройки"
      aria-label="Настройки"
    >
      <Icon name="settings" size={22} />
      {#if expanded}
        <span class="truncate text-sm font-medium">Настройки</span>
      {/if}
    </button>
  </div>
</aside>
