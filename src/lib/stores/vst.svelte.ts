import { api } from "$lib/api/client";
import type { VstPluginInfo } from "$lib/types";
import { clamp } from "$lib/utils/format";

export const MAX_VST_PLUGINS = 4;

/** Кламп значения параметра плагина к 0..1 (зеркало Rust-контракта). */
function normalizeParam(value: number): number {
  const finite = Number.isFinite(value) ? value : 0;
  return clamp(finite, 0, 1);
}

/** Стор VST-цепочки: список плагинов + операции через Tauri-команды. */
export class VstStore {
  plugins = $state<VstPluginInfo[]>([]);
  loading = $state<boolean>(false);
  error = $state<string | null>(null);

  async init(): Promise<void> {
    this.loading = true;
    try {
      this.plugins = await api.getVstPlugins();
    } finally {
      this.loading = false;
    }
  }

  /** Добавить плагин по пути DLL; при ошибке — установить error. */
  async addByPath(path: string): Promise<boolean> {
    if (this.plugins.length >= MAX_VST_PLUGINS) {
      this.error = "Максимум 4 плагина в цепочке";
      return false;
    }
    const added = await api.addVstPlugin(path);
    if (!added) {
      this.error = "Не удалось загрузить плагин";
      return false;
    }
    this.plugins = [...this.plugins, added];
    this.error = null;
    return true;
  }

  /** Открыть диалог выбора DLL и добавить плагин. */
  async addViaDialog(): Promise<boolean> {
    const path = await api.pickVstDll();
    if (!path) return false;
    return this.addByPath(path);
  }

  async remove(id: number): Promise<void> {
    if (!(await api.removeVstPlugin(id))) return;
    this.plugins = this.plugins.filter((p) => p.id !== id);
  }

  async setEnabled(id: number, enabled: boolean): Promise<void> {
    if (!(await api.setVstPluginEnabled(id, enabled))) return;
    this.plugins = this.plugins.map((p) =>
      p.id === id ? { ...p, enabled } : p
    );
  }

  /** Переставить плагин в позицию (drag/move), ids переупорядочиваются на бэкенде. */
  async reorder(fromIndex: number, toIndex: number): Promise<void> {
    if (
      fromIndex === toIndex ||
      fromIndex < 0 ||
      toIndex < 0 ||
      fromIndex >= this.plugins.length ||
      toIndex >= this.plugins.length
    ) {
      return;
    }
    const next = [...this.plugins];
    const [moved] = next.splice(fromIndex, 1);
    next.splice(toIndex, 0, moved);
    this.plugins = next;
    if (await api.reorderVstPlugins(next.map((p) => p.id))) {
      this.error = null;
    }
  }

  /** Установить параметр плагина (0..1); локально оптимистично, затем IPC. */
  async setParam(id: number, index: number, value: number): Promise<void> {
    const value0 = normalizeParam(value);
    this.plugins = this.plugins.map((p) => {
      if (p.id !== id) return p;
      const params = [...p.params];
      params[index] = value0;
      return { ...p, params };
    });
    await api.setVstPluginParams(id, index, value0);
  }

  clearError(): void {
    this.error = null;
  }
}

export const vstStore = new VstStore();
