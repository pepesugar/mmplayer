<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
  import type { LibraryViewMode } from "$lib/types";

  interface Props {
    value: LibraryViewMode;
    onChange: (mode: LibraryViewMode) => void;
  }

  let { value, onChange }: Props = $props();
</script>

<div
  class="inline-flex items-center rounded-full border p-0.5"
  style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant);"
  role="radiogroup"
  aria-label="Вид отображения"
>
  <button
    type="button"
    role="radio"
    aria-checked={value === "grid"}
    class="flex items-center gap-1.5 rounded-full px-3.5 py-1.5 text-xs font-semibold transition-all duration-150"
    style="background-color: {value === 'grid'
      ? 'var(--md-sys-color-primary)'
      : 'transparent'}; color: {value === 'grid'
      ? 'var(--md-sys-color-on-primary)'
      : 'var(--md-sys-color-on-surface-variant)'};"
    onclick={() => onChange("grid")}
  >
    <Icon name="grid_view" filled={value === "grid"} size={16} />
    <span>Карточки</span>
  </button>

  <button
    type="button"
    role="radio"
    aria-checked={value === "list"}
    class="flex items-center gap-1.5 rounded-full px-3.5 py-1.5 text-xs font-semibold transition-all duration-150"
    style="background-color: {value === 'list'
      ? 'var(--md-sys-color-primary)'
      : 'transparent'}; color: {value === 'list'
      ? 'var(--md-sys-color-on-primary)'
      : 'var(--md-sys-color-on-surface-variant)'};"
    onclick={() => onChange("list")}
  >
    <Icon name="view_list" filled={value === "list"} size={16} />
    <span>Список</span>
  </button>
</div>
