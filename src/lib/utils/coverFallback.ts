/**
 * Svelte-действие: при ошибке загрузки изображения обложки (битый файл,
 * недоступный asset-путь) заменяет `src` на процедурную SVG-заглушку.
 *
 * Повторные ошибки после подстановки заглушки игнорируются (защита от
 * бесконечного цикла error→fallback), а `update()` перевзводит защиту
 * при смене параметра (новая обложка/трек).
 */
import { proceduralCoverUrl } from "$lib/api/libraryMapper";

/** Чистая логика fallback: src процедурной заглушки по подписи. */
export function fallbackSrcFor(label: string | undefined, alt: string): string {
  return proceduralCoverUrl(label || alt || "Обложка");
}

export function coverFallback(node: HTMLImageElement, label?: string) {
  let currentLabel = label;
  let fallbackApplied = false;

  const onError = () => {
    if (fallbackApplied) return;
    fallbackApplied = true;
    node.src = fallbackSrcFor(currentLabel, node.alt);
  };

  node.addEventListener("error", onError);

  return {
    update(next?: string) {
      currentLabel = next;
      fallbackApplied = false;
    },
    destroy() {
      node.removeEventListener("error", onError);
    },
  };
}
