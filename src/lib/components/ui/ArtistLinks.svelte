<script lang="ts">
  import type { ArtistRef } from "$lib/types";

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
  }

  let { artists, fallback = "", onSelect, class: className = "", color = "var(--md-sys-color-on-surface-variant)" }: Props = $props();

  const refs = $derived(artists?.length ? artists : []);
  const interactive = $derived(onSelect !== undefined && refs.length > 0);

  function handleClick(event: MouseEvent, artist: ArtistRef) {
    // Клик по исполнителю не должен открывать родительскую карточку/строку.
    event.stopPropagation();
    onSelect?.(artist);
  }
</script>

{#if interactive}
  <!-- flex + nowrap: каждая кнопка получает свой ellipsis, запятая не сжимается -->
  <div
    class={"flex items-baseline overflow-hidden whitespace-nowrap text-xs " + className}
    style={"color: " + color + ";"}
  >
    {#each refs as artist, i (artist.id)}
      <button
        type="button"
        class="min-w-0 truncate transition-colors hover:underline"
        title={artist.name}
        onclick={(e) => handleClick(e, artist)}
      >{artist.name}</button>
      {#if i < refs.length - 1}<span class="shrink-0">,&nbsp;</span>{/if}
    {/each}
  </div>
{:else}
  <div
    class={"min-w-0 truncate text-xs " + className}
    style={"color: " + color + ";"}
    title={fallback || refs.map((a) => a.name).join(", ")}
  >
    {fallback || refs.map((a) => a.name).join(", ")}
  </div>
{/if}
