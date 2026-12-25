<script lang="ts">
  import { api } from "$lib/api/client";
  import CoverArt from "$lib/components/ui/CoverArt.svelte";
  import Icon from "$lib/components/ui/Icon.svelte";
  import { libraryStore } from "$lib/stores/library.svelte";
  import { modalStore } from "$lib/stores/modal.svelte";
  import type { TrackProperties } from "$lib/types";
  import {
    formatChannelMode,
    formatDuration,
    formatFileSize,
    formatListeningTime,
    formatSampleRate,
  } from "$lib/utils/format";

  interface Props {
    trackId: number;
  }

  let { trackId }: Props = $props();

  const track = $derived(libraryStore.getTrackById(trackId));

  let properties = $state<TrackProperties | null>(null);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let copied = $state(false);

  async function load(id: number) {
    loading = true;
    error = null;
    properties = null;
    try {
      properties = await api.getTrackProperties(id);
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    const id = trackId;
    void load(id);
  });

  const library = $derived(properties?.library ?? null);
  const file = $derived(properties?.file ?? null);

  const title = $derived(library?.title || track?.title || "Трек");
  const artist = $derived(
    library && library.artists.length > 0
      ? library.artists.join(", ")
      : library?.artistName || track?.artistName || "Неизвестный исполнитель"
  );
  const album = $derived(library?.albumTitle || track?.albumTitle || "");
  const coverUrl = $derived(track?.albumCoverUrl ?? null);

  const bitrate = $derived(
    file?.audio.audioBitrateKbps ??
      file?.audio.overallBitrateKbps ??
      track?.bitrateKbps ??
      null
  );
  const sampleRate = $derived(
    file?.audio.sampleRate ?? library?.sampleRate ?? track?.sampleRate ?? null
  );
  const bitDepth = $derived(
    file?.audio.bitDepth ?? library?.bitDepth ?? track?.bitDepth ?? null
  );
  const channels = $derived(
    file?.audio.channels ?? library?.channels ?? track?.channels ?? null
  );

  function formatDateTime(value: string | number | null | undefined): string {
    if (value == null || value === "") return "—";
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return String(value);
    return date.toLocaleString("ru-RU", {
      dateStyle: "medium",
      timeStyle: "short",
    });
  }

  async function copyPath() {
    const path = library?.path;
    if (!path) return;
    try {
      await navigator.clipboard.writeText(path);
      copied = true;
      window.setTimeout(() => (copied = false), 1500);
    } catch {
      copied = false;
    }
  }
</script>

<div class="h-full overflow-y-auto px-6 pb-6 {modalStore.canGoBack ? 'pt-14' : 'pt-6'}">
  <div class="mx-auto flex max-w-5xl flex-col gap-6">
    {#snippet chip(text: string, tone: "normal" | "error" = "normal")}
      <span
        class="inline-flex h-8 items-center rounded-[var(--md-sys-shape-chip)] px-3 text-xs font-medium tabular-nums"
        style="background-color: {tone === 'error'
          ? 'var(--md-sys-color-error-container)'
          : 'var(--md-sys-color-secondary-container)'}; color: {tone === 'error'
          ? 'var(--md-sys-color-on-error-container)'
          : 'var(--md-sys-color-on-secondary-container)'};"
      >
        {text}
      </span>
    {/snippet}

    {#snippet row(label: string, value: string)}
      <div class="flex items-baseline justify-between gap-4 py-1.5">
        <span class="shrink-0 text-xs" style="color: var(--md-sys-color-on-surface-variant);">
          {label}
        </span>
        <span
          class="min-w-0 break-all text-right text-sm tabular-nums"
          style="color: var(--md-sys-color-on-surface);"
        >
          {value}
        </span>
      </div>
    {/snippet}

    <!-- Header -->
    <header class="flex items-center gap-4 pr-12">
      <div
        class="h-24 w-24 shrink-0 overflow-hidden rounded-[var(--md-sys-shape-card)] border shadow-md"
        style="border-color: var(--md-sys-color-outline-variant); background-color: var(--md-sys-color-surface-container-high);"
      >
        <CoverArt
          coverUrl={coverUrl}
          alt={title}
          placeholderIcon="album"
          placeholderSize={34}
        />
      </div>
      <div class="min-w-0">
        <h1
          class="truncate text-[length:var(--md-sys-typescale-headline-small)] font-semibold"
          style="color: var(--md-sys-color-on-surface);"
        >
          {title}
        </h1>
        <p
          class="mt-1 truncate text-sm"
          style="color: var(--md-sys-color-on-surface-variant);"
        >
          {artist}
        </p>
        {#if album}
          <p
            class="mt-0.5 truncate text-xs"
            style="color: var(--md-sys-color-on-surface-variant);"
          >
            {album}
          </p>
        {/if}
        <div class="mt-2 flex flex-wrap items-center gap-2">
          {@render chip(library?.format ?? track?.format ?? "?")}
          {@render chip(formatDuration(library?.durationMs ?? track?.durationMs ?? 0))}
          {#if library && !library.available}
            {@render chip("Файл недоступен", "error")}
          {/if}
        </div>
      </div>
    </header>

    {#if loading}
      <div class="grid gap-4 md:grid-cols-[minmax(0,1fr)_minmax(0,2fr)]">
        {#each [0, 1, 2, 3] as item (item)}
          <div
            class="h-24 animate-pulse rounded-[var(--md-sys-shape-card)]"
            style="background-color: var(--md-sys-color-surface-container-high);"
          ></div>
        {/each}
      </div>
    {:else if error}
      <div
        class="flex flex-col items-center gap-3 rounded-[var(--md-sys-shape-card)] border p-6 text-center"
        style="border-color: var(--md-sys-color-error); background-color: var(--md-sys-color-error-container); color: var(--md-sys-color-on-error-container);"
      >
        <Icon name="error" size={28} />
        <p class="text-sm">Не удалось загрузить свойства трека.</p>
        <p class="max-w-xl break-all text-xs opacity-80">{error}</p>
        <button
          type="button"
          class="mt-1 flex h-10 items-center gap-2 rounded-[var(--md-sys-shape-button-small)] px-4 text-xs font-semibold"
          style="background-color: var(--md-sys-color-error); color: var(--md-sys-color-on-error);"
          onclick={() => load(trackId)}
        >
          <Icon name="refresh" size={16} />
          Повторить
        </button>
      </div>
    {:else if !properties}
      <div
        class="flex flex-col items-center gap-2 rounded-[var(--md-sys-shape-card)] border p-6 text-center text-sm"
        style="border-color: var(--md-sys-color-outline-variant); color: var(--md-sys-color-on-surface-variant);"
      >
        <p>Данные о треке недоступны.</p>
        <button
          type="button"
          class="h-10 rounded-[var(--md-sys-shape-button-small)] px-4 text-xs font-semibold"
          style="background-color: var(--md-sys-color-secondary-container); color: var(--md-sys-color-on-secondary-container);"
          onclick={() => load(trackId)}
        >
          Повторить
        </button>
      </div>
    {:else}
      <div class="grid gap-4 pb-2 md:grid-cols-[minmax(0,1fr)_minmax(0,2fr)]">
        <!-- Left column: path + statistics -->
        <aside class="flex min-w-0 flex-col gap-4">
          <section
            class="rounded-[var(--md-sys-shape-card)] border p-4"
            style="border-color: var(--md-sys-color-outline-variant); background-color: var(--md-sys-color-surface-container-high);"
          >
            <h2 class="mb-2 flex items-center gap-2 text-sm font-semibold">
              <Icon name="folder" size={18} />
              Файл
            </h2>
            <p
              class="break-all font-mono text-xs leading-relaxed"
              style="color: var(--md-sys-color-on-surface-variant);"
            >
              {library?.path ?? track?.path ?? "Путь недоступен"}
            </p>
            <button
              type="button"
              class="mt-3 flex h-10 items-center gap-2 rounded-[var(--md-sys-shape-button-small)] px-4 text-xs font-medium transition-colors hover:bg-[color-mix(in_srgb,var(--md-sys-color-on-surface)_8%,transparent)]"
              style="background-color: var(--md-sys-color-surface-container-highest); color: var(--md-sys-color-on-surface);"
              onclick={copyPath}
            >
              <Icon name={copied ? "check" : "content_copy"} size={16} />
              {copied ? "Скопировано" : "Копировать путь"}
            </button>
          </section>

          <section
            class="rounded-[var(--md-sys-shape-card)] border p-4"
            style="border-color: var(--md-sys-color-outline-variant); background-color: var(--md-sys-color-surface-container-high);"
          >
            <h2 class="mb-1 flex items-center gap-2 text-sm font-semibold">
              <Icon name="history" size={18} />
              Статистика
            </h2>
            {@render row("Прослушиваний", String(library?.playCount ?? track?.playCount ?? 0))}
            {@render row("Всего времени", formatListeningTime(library?.totalPlayedMs))}
            {@render row("Последний раз", formatDateTime(library?.lastPlayedAt))}
            {@render row("Рейтинг", `${library?.rating ?? 0} / 5`)}
            {@render row("Добавлен", formatDateTime(library?.addedAt))}
            {@render row("Изменён", formatDateTime(library?.mtimeMs))}
          </section>
        </aside>

        <!-- Right column: metadata, audio, lyrics, tags, covers -->
        <div class="flex min-w-0 flex-col gap-4">
          <section
            class="rounded-[var(--md-sys-shape-card)] border p-4"
            style="border-color: var(--md-sys-color-outline-variant); background-color: var(--md-sys-color-surface-container-high);"
          >
            <h2 class="mb-1 flex items-center gap-2 text-sm font-semibold">
              <Icon name="info" size={18} />
              Основное
            </h2>
            {@render row("Название", library?.title ?? track?.title ?? "—")}
            {@render row("Исполнитель", library?.artistName || track?.artistName || "—")}
            {@render row("Альбом", library?.albumTitle || track?.albumTitle || "—")}
            {@render row("Исполнитель альбома", library?.albumArtistName || "—")}
            {@render row("Год", library?.year != null ? String(library.year) : "—")}
            {@render row(
              "Трек / диск",
              library?.trackNumber != null
                ? `${library.trackNumber}${library.discNumber != null ? ` / ${library.discNumber}` : ""}`
                : "—"
            )}
            <div class="flex items-baseline justify-between gap-4 py-1.5">
              <span class="shrink-0 text-xs" style="color: var(--md-sys-color-on-surface-variant);">
                Жанры
              </span>
              <div class="flex flex-wrap justify-end gap-1.5">
                {#if library && library.genres.length > 0}
                  {#each library.genres as genre (genre)}
                    {@render chip(genre)}
                  {/each}
                {:else}
                  <span class="text-sm" style="color: var(--md-sys-color-on-surface);">—</span>
                {/if}
              </div>
            </div>
          </section>

          <section
            class="rounded-[var(--md-sys-shape-card)] border p-4"
            style="border-color: var(--md-sys-color-outline-variant); background-color: var(--md-sys-color-surface-container-high);"
          >
            <h2 class="mb-1 flex items-center gap-2 text-sm font-semibold">
              <Icon name="graphic_eq" size={18} />
              Аудио и файл
            </h2>
            {@render row(
              "Формат файла",
              file?.audio.fileType ?? library?.format ?? track?.format ?? "—"
            )}
            {@render row(
              "Длительность",
              formatDuration(file?.audio.durationMs ?? library?.durationMs ?? track?.durationMs ?? 0)
            )}
            {@render row("Битрейт", bitrate != null ? `${bitrate} кбит/с` : "—")}
            {@render row("Частота", formatSampleRate(sampleRate) ?? "—")}
            {@render row("Разрядность", bitDepth != null ? `${bitDepth} бит` : "—")}
            {@render row("Каналы", formatChannelMode(channels) ?? "—")}
            {@render row("Размер файла", formatFileSize(library?.fileSize))}
            {#if properties.fileError}
              <div
                class="mt-2 flex items-start gap-2 p-3 text-xs"
                style="background-color: var(--md-sys-color-error-container); color: var(--md-sys-color-on-error-container);"
              >
                <Icon name="error" size={16} />
                <span class="break-all">
                  Файл не прочитан: {properties.fileError}
                </span>
              </div>
            {/if}
          </section>

          <section
            class="rounded-[var(--md-sys-shape-card)] border p-4"
            style="border-color: var(--md-sys-color-outline-variant); background-color: var(--md-sys-color-surface-container-high);"
          >
            <h2 class="mb-1 flex items-center gap-2 text-sm font-semibold">
              <Icon name="lyrics" size={18} />
              Текст песни
            </h2>
            {@render row("Источник", library?.lyricsSource ?? "нет")}
            {@render row("Синхронизация", library?.lyricsSynced ? "да" : "нет")}
            {@render row("Смещение", `${library?.lyricsOffsetMs ?? 0} мс`)}
            {#if !library?.lyricsSource}
              <p
                class="mt-1 text-xs"
                style="color: var(--md-sys-color-on-surface-variant);"
              >
                Кэшированного текста нет — он загрузится при открытии в плеере.
              </p>
            {/if}
          </section>

          <section
            class="rounded-[var(--md-sys-shape-card)] border p-4"
            style="border-color: var(--md-sys-color-outline-variant); background-color: var(--md-sys-color-surface-container-high);"
          >
            <h2 class="mb-3 flex items-center gap-2 text-sm font-semibold">
              <Icon name="tag" size={18} />
              Теги
            </h2>
            {#if !file}
              <p class="text-xs" style="color: var(--md-sys-color-on-surface-variant);">
                Теги недоступны: файл не прочитан.
              </p>
            {:else if file.tagGroups.length === 0}
              <p class="text-xs" style="color: var(--md-sys-color-on-surface-variant);">
                В файле нет теговых блоков.
              </p>
            {:else}
              <div class="flex flex-col gap-3">
                {#each file.tagGroups as group (group.tagType)}
                  <article
                    class="border p-3"
                    style="border-color: var(--md-sys-color-outline-variant); background-color: var(--md-sys-color-surface-container-low);"
                  >
                    <header class="mb-2 flex flex-wrap items-baseline justify-between gap-2">
                      <h3 class="text-sm font-semibold">{group.tagType}</h3>
                      <span
                        class="text-[11px] tabular-nums"
                        style="color: var(--md-sys-color-on-surface-variant);"
                      >
                        {group.entries.length} записей · обложек: {group.pictureCount}
                      </span>
                    </header>
                    {#if group.entries.length === 0}
                      <p
                        class="text-xs"
                        style="color: var(--md-sys-color-on-surface-variant);"
                      >
                        Нет записей
                      </p>
                    {:else}
                      {#each group.entries as entry (`${entry.key}:${entry.description}`)}
                        <div class="border-t py-1.5 first:border-t-0 first:pt-0" style="border-color: color-mix(in srgb, var(--md-sys-color-outline-variant) 60%, transparent);">
                          <div class="flex flex-wrap items-baseline gap-2">
                            <span class="text-xs font-medium">{entry.key}</span>
                            {#if entry.nativeKey}
                              <code
                                class="rounded px-1 py-0.5 font-mono text-[11px]"
                                style="background-color: var(--md-sys-color-surface-container-highest); color: var(--md-sys-color-on-surface-variant);"
                              >
                                {entry.nativeKey}
                              </code>
                            {/if}
                            {#if entry.description}
                              <span
                                class="text-[11px]"
                                style="color: var(--md-sys-color-on-surface-variant);"
                              >
                                ({entry.description})
                              </span>
                            {/if}
                          </div>
                          <div class="mt-1 flex flex-wrap gap-1.5">
                            {#each entry.values as value, index (index)}
                              <span
                                class="max-w-full break-all rounded-[var(--md-sys-shape-chip)] px-2 py-1 text-xs"
                                style="background-color: var(--md-sys-color-surface-container-highest); color: var(--md-sys-color-on-surface);"
                              >
                                {value}
                              </span>
                            {/each}
                          </div>
                        </div>
                      {/each}
                    {/if}
                  </article>
                {/each}
              </div>
            {/if}
          </section>

          <section
            class="rounded-[var(--md-sys-shape-card)] border p-4"
            style="border-color: var(--md-sys-color-outline-variant); background-color: var(--md-sys-color-surface-container-high);"
          >
            <h2 class="mb-1 flex items-center gap-2 text-sm font-semibold">
              <Icon name="image" size={18} />
              Обложки
            </h2>
            {#if !file || file.pictures.length === 0}
              <p class="text-xs" style="color: var(--md-sys-color-on-surface-variant);">
                Встроенных обложек нет.
              </p>
            {:else}
              {#each file.pictures as picture, index (index)}
                <div class="flex items-baseline justify-between gap-4 py-1.5">
                  <span class="text-xs" style="color: var(--md-sys-color-on-surface-variant);">
                    {picture.tagType} · {picture.pictureType}
                  </span>
                  <span class="text-right text-sm tabular-nums">
                    {picture.mimeType ?? "?"} · {formatFileSize(picture.sizeBytes)}
                  </span>
                </div>
              {/each}
            {/if}
          </section>
        </div>
      </div>
    {/if}
  </div>
</div>
