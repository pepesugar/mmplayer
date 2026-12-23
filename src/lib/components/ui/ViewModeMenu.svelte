<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
  import type { LibraryViewMode } from "$lib/types";
  import { rovingKeynav } from "$lib/utils/focusA11y";

  interface Props {
    value: LibraryViewMode;
    onChange: (mode: LibraryViewMode) => void;
  }

  let { value, onChange }: Props = $props();
</script>

<div
  class="inline-flex items-center rounded-[var(--md-sys-shape-button-small)] border p-1"
  style="background-color: var(--md-sys-color-surface-container); border-color: var(--md-sys-color-outline-variant);"
  role="radiogroup"
  aria-label="Вид отображения"
  use:rovingKeynav={{ selector: "[role=radio]", orientation: "horizontal" }}
>
  <button
    type="button"
    role="radio"
    aria-checked={value === "grid"}
    class="flex h-10 items-center gap-1.5 rounded-[var(--md-sys-shape-corner-extra-small)] px-4 text-xs font-semibold transition-all duration-150"
    style="background-color: {value === 'grid'
      ? 'var(--md-sys-color-secondary-container)'
      : 'transparent'}; color: {value === 'grid'
      ? 'var(--md-sys-color-on-secondary-container)'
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
    class="flex h-10 items-center gap-1.5 rounded-[var(--md-sys-shape-corner-extra-small)] px-4 text-xs font-semibold transition-all duration-150"
    style="background-color: {value === 'list'
      ? 'var(--md-sys-color-secondary-container)'
      : 'transparent'}; color: {value === 'list'
      ? 'var(--md-sys-color-on-secondary-container)'
      : 'var(--md-sys-color-on-surface-variant)'};"
    onclick={() => onChange("list")}
  >
    <Icon name="view_list" filled={value === "list"} size={16} />
    <span>Список</span>
  </button>
</div>
