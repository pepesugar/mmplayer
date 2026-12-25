<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
import SoundTab from "$lib/components/settings/SoundTab.svelte";
  import {
    getArtistSplitExceptions,
    setArtistSplitExceptions,
  } from "$lib/api";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import { themeStore } from "$lib/stores/theme.svelte";
  import type { DynamicColorScope, SettingsTab, ThemeMode } from "$lib/types";
  import { pluralize } from "$lib/utils/format";
  import { rovingKeynav } from "$lib/utils/focusA11y";

  interface Props {
    activeTab: SettingsTab;
  }

  let { activeTab }: Props = $props();

  let search = $state("");

  // Пользовательские исключения разделения исполнителей: имена с запятой,
  // которые нельзя разбивать (дополняют встроенный список, см. artist_split.rs).
  let exceptions = $state<string[]>([]);
  let exceptionInput = $state("");
  let exceptionsError = $state("");
  let exceptionsLoaded = $state(false);

  $effect(() => {
    if (activeTab !== "storage" || exceptionsLoaded) return;
    getArtistSplitExceptions()
      .then((list) => {
        exceptions = list;
        exceptionsLoaded = true;
      })
      .catch((e) => (exceptionsError = String(e)));
  });

  async function addException() {
    const name = exceptionInput.trim();
    if (!name) return;
    if (exceptions.some((v) => v.toLowerCase() === name.toLowerCase())) {
      exceptionInput = "";
      return;
    }
    try {
      exceptions = await setArtistSplitExceptions([...exceptions, name]);
      exceptionInput = "";
      exceptionsError = "";
    } catch (e) {
      exceptionsError = String(e);
    }
  }

  async function removeException(name: string) {
    try {
      exceptions = await setArtistSplitExceptions(
        exceptions.filter((v) => v !== name)
      );
      exceptionsError = "";
    } catch (e) {
      exceptionsError = String(e);
    }
  }

  // Полный сброс фонотеки: двухшаговое подтверждение (первый клик —
  // «взводится» кнопка, второй — выполняется; уход с таба снимает взвод).
  let resetArmed = $state(false);
  let resetBusy = $state(false);

  $effect(() => {
    if (activeTab !== "storage") {
      resetArmed = false;
      deleteFolderArmedId = null;
    }
  });

  async function onResetLibraryClick() {
    if (!resetArmed) {
      resetArmed = true;
      return;
    }
    resetBusy = true;
    try {
      await libraryStore.resetLibrary();
      resetArmed = false;
    } finally {
      resetBusy = false;
    }
  }

  // Удаление папки: двухшаговое подтверждение по аналогии с полным сбросом.
  let deleteFolderArmedId = $state<number | null>(null);

  function onDeleteFolderClick(folderId: number) {
    if (deleteFolderArmedId !== folderId) {
      deleteFolderArmedId = folderId;
      return;
    }
    deleteFolderArmedId = null;
    void libraryStore.removeFolder(folderId);
  }

  const tabs: Array<{ id: SettingsTab; label: string; icon: string; keywords: string }> = [
    { id: "themes", label: "Темы", icon: "palette", keywords: "темы цвет светлый темный по умол палитра акцент альбом динамическая" },
    { id: "sound", label: "Звук", icon: "graphic_eq", keywords: "звук эквалайзер eq параметрический replaygain vst плагины обработка" },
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

  const dynamicScopeOptions: Array<{ value: DynamicColorScope; label: string }> = [
    { value: "accent", label: "Только акценты" },
    { value: "full", label: "Вся тема" },
  ];

  $effect(() => {
    if (visibleTabs.length > 0 && !visibleTabs.some((t) => t.id === activeTab)) {
      modalStore.setSettingsTab(visibleTabs[0].id);
    }
  });
</script>

<div class="grid h-full grid-cols-[240px_minmax(0,1fr)] overflow-hidden">
  <!-- Left Column: Local Settings Search + Sections -->
  <div
    class="flex flex-col border-r p-4 {modalStore.canGoBack ? 'pt-14' : 'pt-4'}"
    style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
  >
    <div
      class="mb-4 flex h-10 items-center gap-2 rounded-[var(--md-sys-shape-pill)] border px-3"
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

    <nav class="space-y-1.5">
      {#each visibleTabs as tab (tab.id)}
        {@const active = activeTab === tab.id}
        <button
          type="button"
          class="flex h-11 w-full items-center gap-3 rounded-full px-4 text-left text-sm font-semibold transition-all duration-150"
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
  <div class="flex flex-col overflow-y-auto p-6 pt-5">
    {#if activeTab === "themes"}
      <h2 class="mb-6 text-[length:var(--md-sys-typescale-title-large)] font-semibold" style="color: var(--md-sys-color-on-surface);">
        Темы
      </h2>

      <div
        class="rounded-[var(--md-sys-shape-fab)] border p-5"
        style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
      >
        <div class="mb-3 text-sm font-medium" style="color: var(--md-sys-color-on-surface);">
          Цвет темы
        </div>

        <div
          class="inline-flex items-center rounded-full border p-1"
          style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant);"
          role="radiogroup"
          aria-label="Цвет темы"
          use:rovingKeynav={{ selector: "[role=radio]", orientation: "horizontal" }}
        >
          {#each themeOptions as option (option.value)}
            {@const selected = themeStore.mode === option.value}
            <button
              type="button"
              role="radio"
              aria-checked={selected}
              class="flex h-8 items-center gap-1.5 rounded-[var(--md-sys-shape-pill)] px-5 text-sm font-semibold transition-all duration-150"
              style="background-color: {selected
                ? 'var(--md-sys-color-secondary-container)'
                : 'transparent'}; color: {selected
                ? 'var(--md-sys-color-on-secondary-container)'
                : 'var(--md-sys-color-on-surface-variant)'};"
              onclick={() => themeStore.setMode(option.value)}
            >
              {#if selected}
                <Icon name="check" size={16} />
              {:else}
                <Icon name="check" size={16} class="invisible" />
              {/if}
              <span>{option.label}</span>
            </button>
          {/each}
        </div>

        <p class="mt-3 text-xs" style="color: var(--md-sys-color-on-surface-variant);">
          Выбор светлой, тёмной или системной цветовой схемы интерфейса.
        </p>
      </div>

      <div
        class="mt-4 rounded-[var(--md-sys-shape-fab)] border p-5"
        style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
      >
        <div class="mb-3 text-sm font-medium" style="color: var(--md-sys-color-on-surface);">
          Окрашивание цветом активного альбома
        </div>

        <div
          class="inline-flex items-center rounded-full border p-1"
          style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant);"
          role="radiogroup"
          aria-label="Окрашивание цветом активного альбома"
          use:rovingKeynav={{ selector: "[role=radio]", orientation: "horizontal" }}
        >
          {#each dynamicScopeOptions as option (option.value)}
            {@const selected = themeStore.dynamicScope === option.value}
            <button
              type="button"
              role="radio"
              aria-checked={selected}
              class="flex h-8 items-center gap-1.5 rounded-[var(--md-sys-shape-pill)] px-5 text-sm font-semibold transition-all duration-150"
              style="background-color: {selected
                ? 'var(--md-sys-color-secondary-container)'
                : 'transparent'}; color: {selected
                ? 'var(--md-sys-color-on-secondary-container)'
                : 'var(--md-sys-color-on-surface-variant)'};"
              onclick={() => themeStore.setDynamicScope(option.value)}
            >
              {#if selected}
                <Icon name="check" size={16} />
              {:else}
                <Icon name="check" size={16} class="invisible" />
              {/if}
              <span>{option.label}</span>
            </button>
          {/each}
        </div>

        <p class="mt-3 text-xs" style="color: var(--md-sys-color-on-surface-variant);">
          {themeStore.dynamicScope === "full"
            ? "Вся палитра поверхностей и фонов тонируется под обложку текущего трека (Material You)."
            : "Фоны и карточки остаются нейтральными, цветом обложки окрашиваются только акцентные элементы."}
        </p>
      </div>
    {:else if activeTab === "sound"}
      <SoundTab />
    {:else}
      <h2 class="mb-5 text-[length:var(--md-sys-typescale-title-large)] font-semibold" style="color: var(--md-sys-color-on-surface);">
        Медиатека
      </h2>

      {#if libraryStore.error}
        <div
          class="mb-4 rounded-[var(--md-sys-shape-snackbar)] px-4 py-2 text-xs font-medium"
          style="background-color: var(--md-sys-color-error-container); color: var(--md-sys-color-on-error-container);"
        >
          {libraryStore.error}
        </div>
      {/if}

      {#if libraryStore.folders.length === 0}
        <!-- Empty State (05-settings-storage.png) -->
        <div
          class="flex flex-1 flex-col items-center justify-center rounded-[var(--md-sys-shape-fab)] border border-dashed p-10 text-center"
          style="border-color: var(--md-sys-color-outline-variant); background-color: var(--md-sys-color-surface-container-low);"
        >
          <Icon name="folder" size={48} class="mb-3 opacity-70" />
          <button
            type="button"
            class="mt-1 inline-flex h-10 items-center gap-2 rounded-[var(--md-sys-shape-fab)] px-5 text-sm font-medium transition-transform hover:scale-[1.02] active:scale-95"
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
            class="inline-flex h-10 items-center gap-2 rounded-[var(--md-sys-shape-button-small)] px-4 text-sm font-medium transition-colors hover:opacity-90"
            style="background-color: var(--md-sys-color-primary-container); color: var(--md-sys-color-on-primary-container);"
            onclick={() => libraryStore.addFolder()}
          >
            <Icon name="add" size={19} />
            <span>Добавить новую папку</span>
          </button>

          <div class="space-y-3">
            {#each libraryStore.folders as folder (folder.id)}
              <div
                class="rounded-[var(--md-sys-shape-card)] border p-4"
                style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
              >
                <div class="flex items-center gap-3">
                  <Icon name="folder" size={24} class="shrink-0 text-[var(--md-sys-color-primary)]" />
                  <div class="min-w-0 flex-1">
                    <div class="truncate text-sm font-medium" title={folder.path}>
                      {folder.path}
                    </div>
                    <div class="mt-0.5 text-xs" style="color: var(--md-sys-color-on-surface-variant);">
                      {#if folder.status === "scanning" || folder.status === "reindexing"}
                        {#if folder.scanProgress && folder.scanProgress.total > 0}
                          <span class="tabular-nums">
                            {folder.status === "reindexing" ? "Переиндексация" : "Сканирование"}:
                            {folder.scanProgress.processed} / {folder.scanProgress.total}
                          </span>
                        {:else}
                          {folder.status === "reindexing"
                            ? "Полная переиндексация тегов..."
                            : "Сканирование изменений..."}
                        {/if}
                      {:else}
                        {pluralize(folder.trackCount, ["трек", "трека", "треков"])}
                        {#if folder.lastScanSummary}
                          · {folder.lastScanSummary}
                        {/if}
                      {/if}
                    </div>
                    {#if (folder.status === "scanning" || folder.status === "reindexing") && folder.scanProgress && folder.scanProgress.total > 0}
                      {@const pct = Math.min(100, Math.round((folder.scanProgress.processed / folder.scanProgress.total) * 100))}
                      <div
                        class="mt-2 h-1.5 w-full overflow-hidden rounded-full"
                        style="background-color: var(--md-sys-color-surface-container-highest);"
                      >
                        <div
                          class="h-full rounded-full transition-[width] duration-150"
                          style="width: {pct}%; background-color: var(--md-sys-color-primary);"
                        ></div>
                      </div>
                    {/if}
                  </div>
                </div>

                <div class="mt-3 flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    class="h-10 rounded-[var(--md-sys-shape-button-small)] px-4 text-xs font-medium transition-opacity disabled:opacity-50"
                    style="background-color: var(--md-sys-color-secondary-container); color: var(--md-sys-color-on-secondary-container);"
                    disabled={folder.status !== "idle"}
                    onclick={() => libraryStore.scanFolder(folder.id)}
                  >
                    Обновить
                  </button>

                  <button
                    type="button"
                    class="h-10 rounded-[var(--md-sys-shape-button-small)] border px-4 text-xs font-medium transition-opacity disabled:opacity-50"
                    style="border-color: var(--md-sys-color-outline); color: var(--md-sys-color-on-surface);"
                    disabled={folder.status !== "idle"}
                    onclick={() => libraryStore.reindexFolder(folder.id)}
                  >
                    Переиндекс.
                  </button>

                  <button
                    type="button"
                    class="h-10 rounded-[var(--md-sys-shape-button-small)] border px-4 text-xs font-medium transition-colors hover:bg-[var(--md-sys-color-error-container)] hover:text-[var(--md-sys-color-on-error-container)]"
                    style="border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-error);"
                    title="Удаляет папку из списка и вычищает её треки из БД (включая историю прослушиваний)"
                    onclick={() => onDeleteFolderClick(folder.id)}
                  >
                    {deleteFolderArmedId === folder.id ? "Точно удалить?" : "Удалить"}
                  </button>
                </div>
              </div>
            {/each}
          </div>
        </div>
      {/if}

      <!-- Исключения разделения исполнителей (коллаборации) -->
      <div
        class="mt-6 rounded-[var(--md-sys-shape-fab)] border p-4"
        style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
      >
        <div class="text-sm font-medium" style="color: var(--md-sys-color-on-surface);">
          Исполнители с запятой в названии
        </div>
        <p class="mt-1 text-xs" style="color: var(--md-sys-color-on-surface-variant);">
          Имена из этого списка не разбиваются по запятой при индексации
          (дополняют встроенный список: «Earth, Wind &amp; Fire», «Tyler, The Creator» и др.).
          Применяется к новым трекам при сканировании.
        </p>

        {#if exceptionsError}
          <div
            class="mt-3 rounded-[var(--md-sys-shape-snackbar)] px-4 py-2 text-xs font-medium"
            style="background-color: var(--md-sys-color-error-container); color: var(--md-sys-color-on-error-container);"
          >
            {exceptionsError}
          </div>
        {/if}

        <div class="mt-3 flex gap-2">
          <input
            type="text"
            bind:value={exceptionInput}
            placeholder="Например: Crosby, Stills, Nash &amp; Young"
            class="h-10 min-w-0 flex-1 rounded-[var(--md-sys-shape-text-field)] border px-4 text-sm outline-none"
            style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-on-surface);"
            onkeydown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                addException();
              }
            }}
          />
          <button
            type="button"
            class="inline-flex h-10 shrink-0 items-center gap-1.5 rounded-[var(--md-sys-shape-button-small)] px-4 text-xs font-medium transition-opacity hover:opacity-90"
            style="background-color: var(--md-sys-color-primary-container); color: var(--md-sys-color-on-primary-container);"
            onclick={() => addException()}
          >
            <Icon name="add" size={17} />
            <span>Добавить</span>
          </button>
        </div>

        {#if exceptions.length > 0}
          <div class="mt-3 flex flex-wrap gap-2">
            {#each exceptions as name (name)}
              <span
                class="inline-flex h-8 items-center gap-1.5 rounded-[var(--md-sys-shape-chip)] border py-0 pl-3 pr-2 text-xs"
                style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-on-surface);"
              >
                <span class="max-w-[280px] truncate">{name}</span>
                <button
                  type="button"
                  aria-label="Удалить {name}"
                  class="rounded-[var(--md-sys-shape-button-small)] p-1 transition-colors hover:bg-[var(--md-sys-color-error-container)] hover:text-[var(--md-sys-color-on-error-container)]"
                  onclick={() => removeException(name)}
                >
                  <Icon name="close" size={14} />
                </button>
              </span>
            {/each}
          </div>
        {/if}
      </div>

      <!-- Опасная зона: полный сброс фонотеки -->
      <div
        class="mt-6 rounded-[var(--md-sys-shape-fab)] border p-4"
        style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
      >
        <div class="text-sm font-medium" style="color: var(--md-sys-color-error);">
          Полный сброс фонотеки
        </div>
        <p class="mt-1 text-xs" style="color: var(--md-sys-color-on-surface-variant);">
          Удаляет все треки, альбомы, исполнителей, жанры, историю прослушиваний,
          избранное альбомов и список папок. Плейлисты останутся пустыми,
          настройки и эквалайзер не изменятся.
        </p>
        <div class="mt-3 flex flex-wrap items-center gap-2">
          {#if resetArmed}
            <button
              type="button"
              class="inline-flex items-center gap-1.5 h-10 rounded-[var(--md-sys-shape-button-small)] px-4 text-xs font-medium transition-opacity disabled:opacity-50"
              style="background-color: var(--md-sys-color-error); color: var(--md-sys-color-on-error);"
              disabled={resetBusy}
              onclick={() => onResetLibraryClick()}
            >
              <Icon name="delete" size={16} />
              <span>{resetBusy ? "Сброс..." : "Сбросить всё безвозвратно"}</span>
            </button>
            <button
              type="button"
              class="h-10 rounded-[var(--md-sys-shape-button-small)] border px-4 text-xs font-medium"
              style="border-color: var(--md-sys-color-outline); color: var(--md-sys-color-on-surface);"
              onclick={() => (resetArmed = false)}
            >
              Отмена
            </button>
          {:else}
            <button
              type="button"
              class="inline-flex h-10 items-center gap-1.5 rounded-[var(--md-sys-shape-button-small)] border px-4 text-xs font-medium transition-colors hover:bg-[var(--md-sys-color-error-container)] hover:text-[var(--md-sys-color-on-error-container)]"
              style="border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-error);"
              onclick={() => onResetLibraryClick()}
            >
              <Icon name="delete" size={16} />
              <span>Сбросить фонотеку</span>
            </button>
          {/if}
        </div>
      </div>
    {/if}
  </div>
</div>
