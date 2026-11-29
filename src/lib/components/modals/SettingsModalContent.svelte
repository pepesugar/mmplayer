<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { themeStore } from "$lib/stores/theme.svelte";
  import type { SettingsTab, ThemeMode } from "$lib/types";
  import { pluralize } from "$lib/utils/format";

  interface Props {
    activeTab: SettingsTab;
  }

  let { activeTab }: Props = $props();

  let search = $state("");

  const tabs: Array<{ id: SettingsTab; label: string; icon: string; keywords: string }> = [
    { id: "themes", label: "Темы", icon: "palette", keywords: "темы цвет светлый темный по умол палитра" },
    { id: "storage", label: "Хранилище", icon: "folder", keywords: "хранилище медиатека папка сканирование переиндексация" },
  ];

  const visibleTabs = $derived.by(() => {
    const q = search.trim().toLowerCase();
    if (!q) return tabs;
    return tabs.filter(
      (t) => t.label.toLowerCase().includes(q) || t.keywords.includes(q)
    );
  });

  const themeOptions: Array<{ value: ThemeMode; label: string }> = [
    { value: "system", label: "по умол." },
    { value: "light", label: "светлый" },
    { value: "dark", label: "темный" },
  ];

  $effect(() => {
    if (visibleTabs.length > 0 && !visibleTabs.some((t) => t.id === activeTab)) {
      modalStore.setSettingsTab(visibleTabs[0].id);
    }
  });
</script>

<div class="grid h-full grid-cols-[240px_1fr] overflow-hidden">
  <!-- Left Column: Local Settings Search + Sections -->
  <div
    class="flex flex-col border-r p-4 pt-14"
    style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
  >
    <div
      class="mb-4 flex h-10 items-center gap-2 rounded-full border px-3"
      style="background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant);"
    >
      <Icon name="search" size={18} class="opacity-70" />
      <input
        type="text"
        bind:value={search}
        placeholder="Поиск настроек"
        class="min-w-0 flex-1 bg-transparent text-sm outline-none"
        style="color: var(--md-sys-color-on-surface);"
      />
    </div>

    <nav class="space-y-1">
      {#each visibleTabs as tab (tab.id)}
        {@const active = activeTab === tab.id}
        <button
          type="button"
          class="flex w-full items-center gap-3 rounded-full px-4 py-2.5 text-left text-sm font-medium transition-colors"
          style="background-color: {active
            ? 'var(--md-sys-color-secondary-container)'
            : 'transparent'}; color: {active
            ? 'var(--md-sys-color-on-secondary-container)'
            : 'var(--md-sys-color-on-surface-variant)'};"
          onclick={() => modalStore.setSettingsTab(tab.id)}
        >
          <Icon name={tab.icon} filled={active} size={20} />
          <span>{tab.label}</span>
        </button>
      {:else}
        <p class="px-3 py-2 text-xs opacity-65">Параметры не найдены</p>
      {/each}
    </nav>
  </div>

  <!-- Right Column: Section Content -->
  <div class="flex flex-col overflow-y-auto p-6 pt-14">
    {#if activeTab === "themes"}
      <h2 class="mb-6 text-xl font-semibold" style="color: var(--md-sys-color-on-surface);">
        Темы
      </h2>

      <div
        class="rounded-2xl border p-5"
        style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
      >
        <div class="mb-3 text-sm font-medium" style="color: var(--md-sys-color-on-surface);">
          Цвет темы
        </div>

        <div
          class="inline-flex overflow-hidden rounded-full border"
          style="border-color: var(--md-sys-color-outline);"
          role="radiogroup"
          aria-label="Цвет темы"
        >
          {#each themeOptions as option, i (option.value)}
            {@const selected = themeStore.mode === option.value}
            {#if i > 0}
              <div class="w-px" style="background-color: var(--md-sys-color-outline);"></div>
            {/if}
            <button
              type="button"
              role="radio"
              aria-checked={selected}
              class="flex items-center gap-1.5 px-5 py-2 text-sm font-medium transition-colors"
              style="background-color: {selected
                ? 'var(--md-sys-color-secondary-container)'
                : 'transparent'}; color: {selected
                ? 'var(--md-sys-color-on-secondary-container)'
                : 'var(--md-sys-color-on-surface)'};"
              onclick={() => themeStore.setMode(option.value)}
            >
              {#if selected}
                <Icon name="check" size={16} />
              {/if}
              <span>{option.label}</span>
            </button>
          {/each}
        </div>

        <p class="mt-3 text-xs" style="color: var(--md-sys-color-on-surface-variant);">
          Акцентная палитра Material Design 3 автоматически подстраивается под обложку текущего трека.
        </p>
      </div>
    {:else}
      <h2 class="mb-5 text-xl font-semibold" style="color: var(--md-sys-color-on-surface);">
        Медиатека
      </h2>

      {#if libraryStore.folders.length === 0}
        <!-- Empty State (05-settings-storage.png) -->
        <div
          class="flex flex-1 flex-col items-center justify-center rounded-3xl border border-dashed p-10 text-center"
          style="border-color: var(--md-sys-color-outline-variant); background-color: var(--md-sys-color-surface-container-low);"
        >
          <Icon name="folder" size={48} class="mb-3 opacity-70" />
          <button
            type="button"
            class="mt-1 inline-flex items-center gap-2 rounded-full px-5 py-2.5 text-sm font-medium transition-transform hover:scale-[1.02] active:scale-95"
            style="background-color: var(--md-sys-color-primary); color: var(--md-sys-color-on-primary);"
            onclick={() => libraryStore.addFolder()}
          >
            <Icon name="add" size={20} />
            <span>Добавить папку</span>
          </button>
          <p class="mt-3 text-xs" style="color: var(--md-sys-color-on-surface-variant);">
            Поддерживаются форматы FLAC, MP3, Opus и OGG Vorbis
          </p>
        </div>
      {:else}
        <!-- Populated State (05-settings-storage.png callout) -->
        <div class="space-y-4">
          <button
            type="button"
            class="inline-flex items-center gap-2 rounded-full px-4 py-2 text-sm font-medium transition-colors hover:opacity-90"
            style="background-color: var(--md-sys-color-primary-container); color: var(--md-sys-color-on-primary-container);"
            onclick={() => libraryStore.addFolder()}
          >
            <Icon name="add" size={19} />
            <span>Добавить новую папку</span>
          </button>

          <div class="space-y-3">
            {#each libraryStore.folders as folder (folder.id)}
              <div
                class="rounded-2xl border p-4"
                style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
              >
                <div class="flex items-center gap-3">
                  <Icon name="folder" size={24} class="shrink-0 text-[var(--md-sys-color-primary)]" />
                  <div class="min-w-0 flex-1">
                    <div class="truncate text-sm font-medium" title={folder.path}>
                      {folder.path}
                    </div>
                    <div class="mt-0.5 text-xs" style="color: var(--md-sys-color-on-surface-variant);">
                      {#if folder.status === "scanning"}
                        Сканирование изменений...
                      {:else if folder.status === "reindexing"}
                        Полная переиндексация тегов...
                      {:else}
                        {pluralize(folder.trackCount, ["трек", "трека", "треков"])}
                      {/if}
                    </div>
                  </div>
                </div>

                <div class="mt-3 flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    class="rounded-full px-4 py-1.5 text-xs font-medium transition-opacity disabled:opacity-50"
                    style="background-color: var(--md-sys-color-secondary-container); color: var(--md-sys-color-on-secondary-container);"
                    disabled={folder.status !== "idle"}
                    onclick={() => libraryStore.scanFolder(folder.id)}
                  >
                    Обновить
                  </button>

                  <button
                    type="button"
                    class="rounded-full border px-4 py-1.5 text-xs font-medium transition-opacity disabled:opacity-50"
                    style="border-color: var(--md-sys-color-outline); color: var(--md-sys-color-on-surface);"
                    disabled={folder.status !== "idle"}
                    onclick={() => libraryStore.reindexFolder(folder.id)}
                  >
                    Переиндекс.
                  </button>

                  <button
                    type="button"
                    class="rounded-full border px-4 py-1.5 text-xs font-medium transition-colors hover:bg-[var(--md-sys-color-error-container)] hover:text-[var(--md-sys-color-on-error-container)]"
                    style="border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-error);"
                    onclick={() => libraryStore.removeFolder(folder.id)}
                  >
                    Удалить
                  </button>
                </div>
              </div>
            {/each}
          </div>
        </div>
      {/if}
    {/if}
  </div>
</div>
