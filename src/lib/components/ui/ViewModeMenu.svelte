<script lang="ts">
  import Icon from "$lib/components/ui/Icon.svelte";
  import type { LibraryViewMode } from "$lib/types";

  interface Props {
    value: LibraryViewMode;
    onChange: (mode: LibraryViewMode) => void;
  }

  let { value, onChange }: Props = $props();
  let open = $state(false);

  function select(mode: LibraryViewMode) {
    onChange(mode);
    open = false;
  }
</script>

<div class="relative">
  <button
    type="button"
    class="flex h-10 w-10 items-center justify-center rounded-full transition-colors hover:bg-white/10"
    style="color: var(--md-sys-color-on-surface-variant);"
    onclick={() => (open = !open)}
    title="Переключить вид"
    aria-label="Переключить вид"
    aria-expanded={open}
  >
    <Icon name={value === "grid" ? "grid_view" : "view_list"} size={22} />
  </button>

  {#if open}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="fixed inset-0 z-30" onclick={() => (open = false)}></div>
    <div
      class="absolute right-0 top-12 z-40 w-44 rounded-2xl border p-2.5 shadow-xl"
      style="background-color: var(--md-sys-color-surface-container-high); border-color: var(--md-sys-color-outline-variant);"
      role="menu"
    >
      <div
        class="mb-2 px-2 text-center text-xs font-semibold tracking-wide"
        style="color: var(--md-sys-color-on-surface-variant);"
      >
        Вид
      </div>

      <button
        type="button"
        class="flex w-full items-center gap-2.5 rounded-xl px-2.5 py-2 text-sm transition-colors hover:bg-white/8"
        style="color: var(--md-sys-color-on-surface);"
        onclick={() => select("grid")}
        role="menuitemradio"
        aria-checked={value === "grid"}
      >
        <Icon
          name={value === "grid" ? "radio_button_checked" : "radio_button_unchecked"}
          size={18}
          class={value === "grid" ? "text-[var(--md-sys-color-primary)]" : ""}
        />
        <span>Карточки</span>
      </button>

      <button
        type="button"
        class="flex w-full items-center gap-2.5 rounded-xl px-2.5 py-2 text-sm transition-colors hover:bg-white/8"
        style="color: var(--md-sys-color-on-surface);"
        onclick={() => select("list")}
        role="menuitemradio"
        aria-checked={value === "list"}
      >
        <Icon
          name={value === "list" ? "radio_button_checked" : "radio_button_unchecked"}
          size={18}
          class={value === "list" ? "text-[var(--md-sys-color-primary)]" : ""}
        />
        <span>Список</span>
      </button>
    </div>
  {/if}
</div>
