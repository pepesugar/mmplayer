<script lang="ts">
  import type { ArtistRef } from "$lib/types";
  import { visibleArtists } from "$lib/utils/artistOverflow";

  interface Props {
    /** Список исполнителей; при отсутствии/пустоте рендерится `fallback`. */
    artists?: ArtistRef[] | null;
    /** Отображаемая строка-заглушка (полное имя исполнителя(-ей)). */
    fallback?: string;
    /** Открывает страницу исполнителя; без него имена неинтерактивны. */
    onSelect?: (artist: ArtistRef) => void;
    /** Дополнительные классы контейнера (размер текста и т.п.). */
    class?: string;
    /** CSS-цвет текста (по умолчанию — on-surface-variant). */
    color?: string;
    /** Сколько исполнителей видно до чипа «+N»; клик по чипу раскрывает весь список. */
    maxVisible?: number;
  }

  let {
    artists,
    fallback = "",
    onSelect,
    class: className = "",
    color = "var(--md-sys-color-on-surface-variant)",
    maxVisible = 3,
  }: Props = $props();

  const refs = $derived(artists?.length ? artists : []);
  const interactive = $derived(onSelect !== undefined && refs.length > 0);
  let expanded = $state(false);
  const visible = $derived(visibleArtists(refs, maxVisible, expanded));
  const fullTitle = $derived(refs.map((a) => a.name).join(", "));

  function handleClick(event: MouseEvent, artist: ArtistRef) {
    // Клик по исполнителю не должен открывать родительскую карточку/строку.
    event.stopPropagation();
    onSelect?.(artist);
  }

  function toggleExpanded(event: MouseEvent) {
    event.stopPropagation();
    expanded = !expanded;
  }
</script>

{#if interactive}
  <!-- max-w-full + min-w-0 запечены в корень: компонент ограничен в любом родителе -->
  <div
    class={"flex max-w-full min-w-0 items-baseline overflow-hidden whitespace-nowrap text-xs " + (expanded ? "flex-wrap " : "") + className}
    style={"color: " + color + ";"}
  >
    {#each visible.shown as artist, i (artist.id)}
      <button
        type="button"
        class="min-w-0 truncate transition-colors hover:underline"
        title={artist.name}
        onclick={(e) => handleClick(e, artist)}
      >{artist.name}</button>
      {#if i < visible.shown.length - 1}<span class="shrink-0">,&nbsp;</span>{/if}
    {/each}
    {#if visible.hiddenCount > 0}
      <button
        type="button"
        class="ml-1 shrink-0 font-medium transition-colors hover:underline"
        title={fullTitle}
        onclick={toggleExpanded}
      >+{visible.hiddenCount}</button>
    {/if}
  </div>
{:else}
  <div
    class={"min-w-0 max-w-full truncate text-xs " + className}
    style={"color: " + color + ";"}
    title={fallback || fullTitle}
  >
    {fallback || fullTitle}
  </div>
{/if}
