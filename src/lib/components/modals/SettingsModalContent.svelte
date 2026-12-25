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
  import {
    DARK_SUBMENU_OPTIONS,
    OLED_DYNAMIC_COLOR_LOCKED_MESSAGE,
    getDarkSegmentLabel,
    getDynamicColorDescription,
    getThemeModeDescription,
    isDarkFamilyMode,
    type DarkThemeVariant,
  } from "$lib/theme/themeSettings";
  import type { DynamicColorScope, SettingsTab, ThemeMode } from "$lib/types";
  import { pluralize } from "$lib/utils/format";
  import { rovingKeynav } from "$lib/utils/focusA11y";
  import { m3Popover, m3Toast } from "$lib/utils/motion";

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

  // Выпадающее меню выбора варианта тёмной темы («Тёмный» / «OLED») и
  // M3-снекбар уведомления о блокировке окрашивания обложкой на OLED.
  let darkMenuOpen = $state(false);
  let darkMenuContainerEl = $state<HTMLDivElement | null>(null);
  let oledNoticeText = $state<string | null>(null);
  let oledNoticeTimer: ReturnType<typeof setTimeout> | null = null;

  function dismissOledNotice() {
    if (oledNoticeTimer !== null) {
      clearTimeout(oledNoticeTimer);
      oledNoticeTimer = null;
    }
    oledNoticeText = null;
  }

  function showOledLockedNotice() {
    if (oledNoticeTimer !== null) {
      clearTimeout(oledNoticeTimer);
    }
    oledNoticeText = OLED_DYNAMIC_COLOR_LOCKED_MESSAGE;
    oledNoticeTimer = setTimeout(() => {
      oledNoticeText = null;
      oledNoticeTimer = null;
    }, 3500);
  }

  function selectBaseTheme(mode: Extract<ThemeMode, "system" | "light">) {
    darkMenuOpen = false;
    themeStore.setMode(mode);
  }

  function selectDarkVariant(variant: DarkThemeVariant) {
    darkMenuOpen = false;
    themeStore.setMode(variant);
  }

  function handleDynamicScopeClick(scope: DynamicColorScope) {
    if (themeStore.dynamicColorLocked) {
      showOledLockedNotice();
      return;
    }
    themeStore.setDynamicScope(scope);
  }

  $effect(() => {
    if (activeTab !== "themes") {
      darkMenuOpen = false;
      dismissOledNotice();
    }
  });

  $effect(() => {
    if (!themeStore.isOled) {
      dismissOledNotice();
    }
  });

  $effect(() => {
    if (!darkMenuOpen || typeof window === "undefined") return;
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as Node | null;
      if (darkMenuContainerEl && target && darkMenuContainerEl.contains(target)) {
        return;
      }
      darkMenuOpen = false;
    };
    const onKeydown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        darkMenuOpen = false;
      }
    };
    window.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("keydown", onKeydown, true);
    return () => {
      window.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("keydown", onKeydown, true);
    };
  });

  $effect(() => {
    return () => {
      if (oledNoticeTimer !== null) {
        clearTimeout(oledNoticeTimer);
      }
    };
  });

  const tabs: Array<{ id: SettingsTab; label: string; icon: string; keywords: string }> = [
    { id: "themes", label: "Темы", icon: "palette", keywords: "темы цвет светлый темный oled олед amoled черный чёрный белый монохром по умол палитра акцент альбом динамическая живой фон" },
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

  const baseThemeOptions: Array<{
    value: Extract<ThemeMode, "system" | "light">;
    label: string;
  }> = [
    { value: "system", label: "по умол." },
    { value: "light", label: "светлый" },
  ];

  const darkFamilySelected = $derived(isDarkFamilyMode(themeStore.mode));
  const darkSegmentLabel = $derived(getDarkSegmentLabel(themeStore.mode));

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
          role="group"
          aria-label="Цвет темы"
          use:rovingKeynav={{ selector: "[data-theme-segment]", orientation: "horizontal" }}
        >
          {#each baseThemeOptions as option (option.value)}
            {@const selected = themeStore.mode === option.value}
            <button
              type="button"
              data-theme-segment
              aria-pressed={selected}
              class="flex h-8 items-center gap-1.5 rounded-[var(--md-sys-shape-pill)] px-5 text-sm font-semibold transition-all duration-150"
              style="background-color: {selected
                ? 'var(--md-sys-color-secondary-container)'
                : 'transparent'}; color: {selected
                ? 'var(--md-sys-color-on-secondary-container)'
                : 'var(--md-sys-color-on-surface-variant)'};"
              onclick={() => selectBaseTheme(option.value)}
            >
              {#if selected}
                <Icon name="check" size={16} />
              {:else}
                <Icon name="check" size={16} class="invisible" />
              {/if}
              <span>{option.label}</span>
            </button>
          {/each}

          <!-- Сегмент «Темный / OLED» с выпадающим меню выбора варианта -->
          <div bind:this={darkMenuContainerEl} class="relative">
            <button
              type="button"
              data-theme-segment
              aria-pressed={darkFamilySelected}
              aria-haspopup="menu"
              aria-expanded={darkMenuOpen}
              class="flex h-8 items-center gap-1.5 rounded-[var(--md-sys-shape-pill)] pl-4 pr-3.5 text-sm font-semibold transition-all duration-150"
              style="background-color: {darkFamilySelected
                ? 'var(--md-sys-color-secondary-container)'
                : 'transparent'}; color: {darkFamilySelected
                ? 'var(--md-sys-color-on-secondary-container)'
                : 'var(--md-sys-color-on-surface-variant)'};"
              onclick={() => (darkMenuOpen = !darkMenuOpen)}
            >
              {#if darkFamilySelected}
                <Icon name="check" size={16} />
              {:else}
                <Icon name="check" size={16} class="invisible" />
              {/if}
              <span>{darkSegmentLabel}</span>
              <Icon
                name="expand_more"
                size={16}
                class="transition-transform duration-150 {darkMenuOpen ? 'rotate-180' : ''}"
              />
            </button>

            {#if darkMenuOpen}
              <div
                class="absolute right-0 top-full z-30 mt-2 w-60 overflow-hidden rounded-[var(--md-sys-shape-menu)] border shadow-xl"
                style="background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-on-surface);"
                in:m3Popover={{ duration: 170, startScale: 0.94, y: -5 }}
                out:m3Popover={{ duration: 110, startScale: 0.96, y: -4 }}
                use:rovingKeynav={{
                  selector: "[role=menuitemradio]",
                  orientation: "vertical",
                  focusOnMount: true,
                }}
                role="menu"
                aria-label="Выбор тёмной темы"
              >
                {#each DARK_SUBMENU_OPTIONS as item (item.value)}
                  {@const active = themeStore.mode === item.value}
                  <button
                    type="button"
                    role="menuitemradio"
                    aria-checked={active}
                    class="flex w-full items-center gap-3 px-4 py-3 text-left transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
                    style="background-color: {active
                      ? 'color-mix(in srgb, var(--md-sys-color-secondary-container) 70%, transparent)'
                      : 'transparent'}; color: {active
                      ? 'var(--md-sys-color-on-secondary-container)'
                      : 'var(--md-sys-color-on-surface)'};"
                    onclick={() => selectDarkVariant(item.value)}
                  >
                    <Icon name={item.icon} filled={active} size={18} class="shrink-0" />
                    <div class="min-w-0 flex-1">
                      <div class="flex items-center gap-1.5 text-sm font-semibold leading-tight">
                        <span>{item.label}</span>
                        {#if item.value === "oled"}
                          <span
                            class="inline-block h-2 w-2 shrink-0 rounded-full border border-white/70"
                            style="background-color: #FFFFFF; box-shadow: 0 0 6px rgba(255, 255, 255, 0.45);"
                            aria-hidden="true"
                          ></span>
                        {/if}
                      </div>
                      <div
                        class="mt-0.5 truncate text-[11px]"
                        style="color: var(--md-sys-color-on-surface-variant);"
                      >
                        {item.description}
                      </div>
                    </div>
                    <Icon
                      name="check"
                      size={16}
                      class="shrink-0 {active ? '' : 'invisible'}"
                    />
                  </button>
                {/each}
              </div>
            {/if}
          </div>
        </div>

        <p class="mt-3 text-xs" style="color: var(--md-sys-color-on-surface-variant);">
          {getThemeModeDescription(themeStore.mode)}
        </p>
      </div>

      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="mt-4 rounded-[var(--md-sys-shape-fab)] border p-5 transition-opacity duration-200 {themeStore.dynamicColorLocked
          ? 'cursor-not-allowed opacity-55'
          : ''}"
        style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
        onclick={() => {
          if (themeStore.dynamicColorLocked) showOledLockedNotice();
        }}
      >
        <div class="mb-3 flex items-center justify-between gap-2">
          <div
            class="flex items-center gap-2 text-sm font-medium"
            style="color: var(--md-sys-color-on-surface);"
          >
            <span>Окрашивание цветом активного альбома</span>
            {#if themeStore.dynamicColorLocked}
              <Icon
                name="lock"
                size={16}
                class="shrink-0 text-[var(--md-sys-color-on-surface-variant)]"
              />
            {/if}
          </div>

          {#if themeStore.dynamicColorLocked}
            <span
              class="inline-flex h-6 shrink-0 items-center gap-1 rounded-[var(--md-sys-shape-chip)] border px-2 text-[11px] font-medium"
              style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-on-surface-variant);"
            >
              <Icon name="lock" size={13} />
              <span>Недоступно в OLED</span>
            </span>
          {/if}
        </div>

        <div
          class="inline-flex items-center rounded-full border p-1"
          style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant);"
          role="radiogroup"
          aria-label="Окрашивание цветом активного альбома"
          aria-disabled={themeStore.dynamicColorLocked}
          use:rovingKeynav={{ selector: "[role=radio]", orientation: "horizontal" }}
        >
          {#each dynamicScopeOptions as option (option.value)}
            {@const selected = themeStore.dynamicScope === option.value}
            <button
              type="button"
              role="radio"
              aria-checked={selected}
              aria-disabled={themeStore.dynamicColorLocked}
              class="flex h-8 items-center gap-1.5 rounded-[var(--md-sys-shape-pill)] px-5 text-sm font-semibold transition-all duration-150 {themeStore.dynamicColorLocked
                ? 'cursor-not-allowed'
                : ''}"
              style="background-color: {selected
                ? 'var(--md-sys-color-secondary-container)'
                : 'transparent'}; color: {selected
                ? 'var(--md-sys-color-on-secondary-container)'
                : 'var(--md-sys-color-on-surface-variant)'};"
              onclick={(e) => {
                e.stopPropagation();
                handleDynamicScopeClick(option.value);
              }}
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
          {getDynamicColorDescription(themeStore.dynamicScope, themeStore.isOled)}
        </p>
      </div>

      <!-- Живой переливающийся фон полноэкранного плеера (доступен на всех темах, включая OLED) -->
      <div
        class="mt-4 rounded-[var(--md-sys-shape-fab)] border p-5"
        style="background-color: var(--md-sys-color-surface-container-low); border-color: var(--md-sys-color-outline-variant);"
      >
        <div class="mb-3 text-sm font-medium" style="color: var(--md-sys-color-on-surface);">
          Живой фон полноэкранного плеера
        </div>

        <div
          class="inline-flex items-center rounded-full border p-1"
          style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant);"
          role="radiogroup"
          aria-label="Живой фон полноэкранного плеера"
          use:rovingKeynav={{ selector: "[role=radio]", orientation: "horizontal" }}
        >
          {#each [
            { value: true, label: "Вкл" },
            { value: false, label: "Выкл" },
          ] as option (String(option.value))}
            {@const selected = themeStore.ambientBackground === option.value}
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
              onclick={() => themeStore.setAmbientBackground(option.value)}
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
          {themeStore.ambientBackground
            ? "Фон развёрнутого плеера мягко переливается палитрой из обложки текущего альбома (работает и на OLED поверх чистого чёрного)."
            : "Статичный фон без перелива — на OLED даёт абсолютно чёрный экран."}
        </p>
      </div>

      {#if oledNoticeText}
        <div class="pointer-events-none fixed inset-x-0 bottom-8 z-50 flex justify-center px-4">
          <div
            class="pointer-events-auto flex max-w-md items-center gap-3 rounded-[var(--md-sys-shape-snackbar)] border px-4 py-2.5 text-xs font-medium shadow-2xl"
            style="background-color: var(--md-sys-color-inverse-surface); color: var(--md-sys-color-inverse-on-surface); border-color: color-mix(in srgb, var(--md-sys-color-inverse-on-surface) 14%, transparent);"
            in:m3Toast={{ duration: 220, y: 14 }}
            out:m3Toast={{ duration: 150, y: 10 }}
            role="status"
            aria-live="polite"
          >
            <Icon name="lock" size={18} class="shrink-0" />
            <span class="min-w-0 flex-1">{oledNoticeText}</span>
            <button
              type="button"
              class="-my-1.5 -mr-1.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-[var(--md-sys-shape-button-small)] transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-inverse-on-surface)_12%,transparent)]"
              onclick={dismissOledNotice}
              aria-label="Скрыть уведомление"
            >
              <Icon name="close" size={16} />
            </button>
          </div>
        </div>
      {/if}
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
