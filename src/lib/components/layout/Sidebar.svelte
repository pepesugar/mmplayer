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
  ];

  const expanded = $derived(libraryStore.sidebarExpanded);
</script>

<aside
  class="flex h-full shrink-0 flex-col border-r py-3 transition-[width] duration-200"
  style="width: {expanded ? '236px' : '72px'}; background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
>
  <!-- Top header: brand + collapse toggle -->
  <div
    class="mb-4 flex items-center px-3"
    class:justify-between={expanded}
    class:justify-center={!expanded}
  >
    {#if expanded}
      <span
        class="truncate pl-2 text-base font-semibold tracking-tight"
        style="color: var(--md-sys-color-on-surface);"
      >
        MM Player
      </span>
    {/if}
    <button
      type="button"
      class="flex h-10 w-10 items-center justify-center rounded-full transition-colors hover:bg-white/10"
      style="color: var(--md-sys-color-on-surface-variant);"
      onclick={() => libraryStore.toggleSidebar()}
      title={expanded ? "Свернуть панель" : "Развернуть панель"}
      aria-label={expanded ? "Свернуть панель" : "Развернуть панель"}
    >
      <Icon name={expanded ? "left_panel_close" : "left_panel_open"} size={22} />
    </button>
  </div>

  <!-- Shuffle library CTA -->
  <div class="mb-4 px-3">
    <button
      type="button"
      class="flex h-11 w-full items-center rounded-full font-medium transition-transform active:scale-[0.98]"
      class:justify-center={!expanded}
      class:gap-2.5={expanded}
      class:px-4={expanded}
      style="background-color: var(--md-sys-color-primary-container); color: var(--md-sys-color-on-primary-container);"
      onclick={() => playerStore.playLibraryShuffled()}
      title="Вперемешку"
      aria-label="Запустить фонотеку вперемешку"
    >
      <Icon name="play_circle" filled size={22} />
      {#if expanded}
        <span class="truncate text-sm">Вперемешку</span>
      {/if}
    </button>
  </div>

  <!-- Navigation items -->
  <nav class="flex flex-1 flex-col gap-1 px-3" aria-label="Разделы фонотеки">
    {#each navItems as item (item.id)}
      {@const active = libraryStore.activeSection === item.id}
      <button
        type="button"
        class="flex h-11 w-full items-center rounded-full transition-colors"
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
      class="flex h-11 w-full items-center rounded-full transition-colors hover:bg-white/10"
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
