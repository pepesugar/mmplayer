<script lang="ts">
  import { fade } from "svelte/transition";
  import Icon from "$lib/components/ui/Icon.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { playlistMenuStore } from "$lib/stores/playlistMenu.svelte";
  import { m3Popover } from "$lib/utils/motion";
  import { rovingKeynav, trapTab } from "$lib/utils/focusA11y";

  let newName = $state("");
  let feedback = $state<string | null>(null);
  let dialogEl = $state<HTMLDivElement | null>(null);
  let nameInput = $state<HTMLInputElement | null>(null);

  // Фокус при открытии: rovingKeynav ставит фокус на первый пункт списка
  // плейлистов; если плейлистов нет — фокус уходит в поле ввода имени.
  $effect(() => {
    if (playlistMenuStore.isOpen && dialogEl) {
      const hasRows = dialogEl.querySelector("[role=menuitem]");
      if (!hasRows) nameInput?.focus();
    }
  });

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.stopPropagation();
      playlistMenuStore.close();
      return;
    }
    trapTab(event, dialogEl);
  }

  let posStyle = $derived.by(() => {
    if (typeof window === "undefined") {
      return `left: ${playlistMenuStore.anchorX}px; top: ${playlistMenuStore.anchorY}px;`;
    }
    const width = 264;
    // Высота по константам разметки (R6): шапка 40 + pt-3(12); список pt-1(4)
    // + max-h-56(224); форма mt-3(12) + py-3(24) + строка формы 40.
    const MENU_ROW_H = 40;
    const MENU_LIST_MAX = 224;
    const height = MENU_ROW_H + 12 + 4 + MENU_LIST_MAX + 12 + 24 + MENU_ROW_H;
    const left = Math.max(12, Math.min(playlistMenuStore.anchorX - width + 36, window.innerWidth - width - 12));
    const top =
      playlistMenuStore.anchorY + height > window.innerHeight - 12
        ? Math.max(12, playlistMenuStore.anchorY - height - 44)
        : playlistMenuStore.anchorY;
    return `left: ${left}px; top: ${top}px;`;
  });

  function handleAdd(playlistId: string) {
    if (playlistMenuStore.trackId === null) return;
    const added = libraryStore.addTrackToPlaylist(playlistId, playlistMenuStore.trackId);
    feedback = added ? "Трек добавлен" : "Уже в плейлисте";
    setTimeout(() => {
      feedback = null;
      playlistMenuStore.close();
    }, 550);
  }

  function handleCreate(event: Event) {
    event.preventDefault();
    if (playlistMenuStore.trackId === null) return;
    const created = libraryStore.createPlaylist(newName, playlistMenuStore.trackId);
    if (created) {
      newName = "";
      playlistMenuStore.close();
    }
  }
</script>

{#if playlistMenuStore.isOpen && playlistMenuStore.trackId !== null}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="fixed inset-0 z-50"
    in:fade={{ duration: 140 }}
    out:fade={{ duration: 120 }}
    onclick={() => playlistMenuStore.close()}
  >
    <div
      class="fixed w-[264px] origin-top-right overflow-hidden rounded-[var(--md-sys-shape-menu)] border shadow-xl"
      style="{posStyle} background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant);"
      in:m3Popover={{ duration: 190, startScale: 0.93, y: -6 }}
      out:m3Popover={{ duration: 130, startScale: 0.96, y: -4 }}
      onclick={(e) => e.stopPropagation()}
      onkeydown={handleKeydown}
      use:rovingKeynav={{
        selector: "[role=menuitem]",
        orientation: "vertical",
        focusOnMount: true,
      }}
      bind:this={dialogEl}
      role="menu"
      aria-label="Добавить в плейлист"
      tabindex="-1"
    >
      <div class="mb-2 flex items-center justify-between pl-4 pr-3 pt-3">
        <span class="text-sm font-medium" style="color: var(--md-sys-color-on-surface);">
          Добавить в плейлист
        </span>
        <button
          type="button"
          class="flex h-10 w-10 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
          style="color: var(--md-sys-color-on-surface-variant);"
          onclick={() => playlistMenuStore.close()}
          aria-label="Закрыть"
        >
          <Icon name="close" size={20} />
        </button>
      </div>

      {#if feedback}
        <div
          class="mb-2 rounded-[var(--md-sys-shape-chip)] px-3 py-2 text-xs font-medium"
          style="background-color: var(--md-sys-color-primary-container); color: var(--md-sys-color-on-primary-container);"
          transition:fade={{ duration: 140 }}
        >
          {feedback}
        </div>
      {/if}

      <div class="max-h-56 overflow-y-auto pt-1">
        {#each libraryStore.playlists as playlist (playlist.id)}
          {@const alreadyIn = playlist.trackIds.includes(playlistMenuStore.trackId)}
          <button
            type="button"
            role="menuitem"
            class="flex h-10 w-full items-center justify-between px-4 text-left text-sm transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
            style="color: var(--md-sys-color-on-surface);"
            onclick={() => handleAdd(playlist.id)}
          >
            <span class="truncate">{playlist.name}</span>
            {#if alreadyIn}
              <Icon name="check" size={18} class="shrink-0" />
            {:else}
              <Icon name="add" size={18} class="shrink-0 opacity-70" />
            {/if}
          </button>
        {:else}
          <p class="px-4 py-2 text-xs" style="color: var(--md-sys-color-on-surface-variant);">
            Плейлистов пока нет
          </p>
        {/each}
      </div>

      <form
        class="mt-3 flex items-center gap-1.5 border-t px-3 py-3"
        style="border-color: var(--md-sys-color-outline-variant);"
        onsubmit={handleCreate}
      >
        <input
          type="text"
          bind:value={newName}
          bind:this={nameInput}
          placeholder="Новый плейлист..."
          class="min-w-0 flex-1 rounded-[var(--md-sys-shape-search)] border px-3 py-2 text-xs outline-none"
          style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-on-surface);"
        />
        <button
          type="submit"
          class="flex h-10 w-10 shrink-0 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)] disabled:opacity-40"
          style="background-color: var(--md-sys-color-primary); color: var(--md-sys-color-on-primary);"
          disabled={!newName.trim()}
          aria-label="Создать плейлист"
        >
          <Icon name="add" size={18} />
        </button>
      </form>
    </div>
  </div>
{/if}
