import { convertFileSrc } from "@tauri-apps/api/core";
import {
  addFolder as ipcAddFolder,
  isTauriRuntime,
  listFolders as ipcListFolders,
  listTracks as ipcListTracks,
  onScanProgress,
  removeFolder as ipcRemoveFolder,
  scanFolder as ipcScanFolder,
  searchTracks as ipcSearchTracks,
} from "$lib/api";
import { api } from "$lib/api/client";
import { buildLibraryFromTrackItems } from "$lib/api/libraryMapper";
import {
  INITIAL_ALBUMS,
  INITIAL_ARTISTS,
  INITIAL_FOLDERS,
  INITIAL_MIXES,
  INITIAL_PLAYLISTS,
  INITIAL_TRACKS,
} from "$lib/api/mockData";
import type {
  Album,
  AlbumSortField,
  Artist,
  LibrarySection,
  LibraryViewMode,
  MediaFolder,
  Mix,
  Playlist,
  ReleaseKind,
  ReleaseView,
  ScanResult,
  SortDirection,
  Track,
  TrackSortField,
} from "$lib/types";

const naturalCollator = new Intl.Collator("en", {
  numeric: true,
  sensitivity: "base",
});

/**
 * Pure album sorter supporting:
 * - "title": A-Z / А-Я / natural 1-... ordering
 * - "artist": artist name, tie-broken by album title
 * - "year": album recording/release year (albums without year always placed last)
 */
export function sortAlbums(
  albums: readonly Album[],
  field: AlbumSortField,
  dir: SortDirection
): Album[] {
  const factor = dir === "asc" ? 1 : -1;
  return [...albums].sort((a, b) => {
    if (field === "title") {
      return (
        naturalCollator.compare(a.title, b.title) * factor ||
        naturalCollator.compare(a.artistName, b.artistName)
      );
    }
    if (field === "artist") {
      return (
        naturalCollator.compare(a.artistName, b.artistName) * factor ||
        naturalCollator.compare(a.title, b.title)
      );
    }
    // field === "year": albums without a recording year always go to the end
    const aYear = a.year;
    const bYear = b.year;
    if (aYear === null && bYear === null) {
      return naturalCollator.compare(a.title, b.title);
    }
    if (aYear === null) return 1;
    if (bYear === null) return -1;
    return (aYear - bYear) * factor || naturalCollator.compare(a.title, b.title);
  });
}

function formatScanSummary(res: ScanResult): string {
  const parts: string[] = [];
  if (res.added > 0) parts.push(`+${res.added} доб.`);
  if (res.updated > 0) parts.push(`${res.updated} обн.`);
  if (res.missing > 0) parts.push(`${res.missing} недост.`);
  if (res.failed > 0) parts.push(`${res.failed} ош.`);
  if (parts.length === 0) return `Без изменений (${res.total})`;
  return `${parts.join(", ")} · всего ${res.total}`;
}

/**
 * Default cover resolver: converts backend cover cache paths (guaranteed to live
 * inside app_data_dir()/covers) into asset:// URLs via the Tauri asset protocol.
 * Null in browser/test mode — the mapper then keeps its procedural SVG covers.
 */
function defaultCoverUrlResolver(): ((path: string) => string | null) | null {
  if (!isTauriRuntime()) return null;
  return (path: string) => convertFileSrc(path);
}

export class LibraryStore {
  tracks = $state<Track[]>(isTauriRuntime() ? [] : [...INITIAL_TRACKS]);
  albums = $state<Album[]>(isTauriRuntime() ? [] : [...INITIAL_ALBUMS]);
  artists = $state<Artist[]>(isTauriRuntime() ? [] : [...INITIAL_ARTISTS]);
  mixes = $state<Mix[]>(isTauriRuntime() ? [] : [...INITIAL_MIXES]);
  playlists = $state<Playlist[]>(isTauriRuntime() ? [] : [...INITIAL_PLAYLISTS]);
  folders = $state<MediaFolder[]>(isTauriRuntime() ? [] : [...INITIAL_FOLDERS]);

  loading = $state<boolean>(false);
  error = $state<string | null>(null);

  activeSection = $state<LibrarySection>("home");
  sidebarExpanded = $state<boolean>(false);
  searchQuery = $state<string>("");

  /** Matching track IDs returned by Rust FTS5 (`search_tracks`) when active. */
  ftsMatchIds = $state<Set<number> | null>(null);

  tracksViewMode = $state<LibraryViewMode>("list");
  albumsViewMode = $state<LibraryViewMode>("grid");
  artistsViewMode = $state<LibraryViewMode>("grid");

  trackSortField = $state<TrackSortField>("default");
  trackSortDir = $state<SortDirection>("asc");

  albumSortField = $state<AlbumSortField>("title");
  albumSortDir = $state<SortDirection>("asc");

  private unlistenScan: (() => void) | null = null;
  private searchTimer: ReturnType<typeof setTimeout> | null = null;
  private searchSeq = 0;

  recentAlbums = $derived<Album[]>(
    [...this.albums]
      .sort((a, b) => b.addedAt.localeCompare(a.addedAt))
      .slice(0, 7)
  );

  visiblePlaylists = $derived<Playlist[]>(this.playlists.slice(0, 7));

  filteredTracks = $derived<Track[]>(this.computeFilteredTracks());
  filteredAlbums = $derived<Album[]>(this.computeFilteredAlbums());
  filteredArtists = $derived<Artist[]>(this.computeFilteredArtists());

  async init(): Promise<void> {
    if (!isTauriRuntime()) return;

    try {
      this.unlistenScan = await onScanProgress((progress) => {
        this.folders = this.folders.map((f) =>
          f.id === progress.folderId
            ? {
                ...f,
                status: f.status === "reindexing" ? "reindexing" : "scanning",
                scanProgress: {
                  processed: progress.processed,
                  total: progress.total,
                },
              }
            : f
        );
      });
    } catch (err) {
      this.error = err instanceof Error ? err.message : String(err);
    }

    await this.refreshFromBackend();
  }

  destroy(): void {
    this.unlistenScan?.();
    this.unlistenScan = null;
    if (this.searchTimer !== null) {
      clearTimeout(this.searchTimer);
      this.searchTimer = null;
    }
  }

  async refreshFromBackend(): Promise<void> {
    if (!isTauriRuntime()) return;
    this.loading = true;
    this.error = null;
    try {
      const [rawFolders, rawTracks] = await Promise.all([
        ipcListFolders(),
        ipcListTracks(),
      ]);

      const favTrackIds = new Set(
        this.tracks.filter((t) => t.isFavorite).map((t) => t.id)
      );
      const favAlbumIds = new Set(
        this.albums.filter((a) => a.isFavorite).map((a) => a.id)
      );

      const built = buildLibraryFromTrackItems(
        rawTracks,
        favTrackIds,
        favAlbumIds,
        defaultCoverUrlResolver()
      );
      this.tracks = built.tracks;
      this.albums = built.albums;
      this.artists = built.artists;
      this.mixes = built.mixes;

      const prevFolderById = new Map(this.folders.map((f) => [f.id, f]));
      this.folders = rawFolders.map((f) => {
        const prev = prevFolderById.get(f.id);
        const normPrefix = f.path.toLowerCase();
        const folderTrackCount = built.tracks.filter((t) =>
          (t.path ?? "").toLowerCase().startsWith(normPrefix)
        ).length;
        return {
          id: f.id,
          path: f.path,
          recursive: f.recursive,
          trackCount: folderTrackCount,
          lastScanAt: f.lastScanAt,
          status: prev?.status ?? "idle",
          scanProgress: prev?.scanProgress ?? null,
          lastScanSummary: prev?.lastScanSummary ?? null,
        };
      });
    } catch (err) {
      this.error = err instanceof Error ? err.message : String(err);
    } finally {
      this.loading = false;
    }
  }

  /**
   * Triggers debounced FTS5 search in Rust when running inside Tauri.
   */
  scheduleFtsSearch(query: string): void {
    if (!isTauriRuntime()) return;

    if (this.searchTimer !== null) {
      clearTimeout(this.searchTimer);
      this.searchTimer = null;
    }

    const trimmed = query.trim();
    if (!trimmed) {
      this.searchSeq += 1;
      this.ftsMatchIds = null;
      return;
    }

    const seq = ++this.searchSeq;
    this.searchTimer = setTimeout(async () => {
      try {
        const results = await ipcSearchTracks(trimmed);
        if (seq === this.searchSeq) {
          this.ftsMatchIds = new Set(results.map((r) => r.id));
        }
      } catch {
        if (seq === this.searchSeq) {
          this.ftsMatchIds = null;
        }
      }
    }, 200);
  }

  private computeFilteredTracks(): Track[] {
    const q = this.searchQuery.trim().toLowerCase();
    let list: Track[];

    if (!q) {
      list = [...this.tracks];
    } else if (this.ftsMatchIds !== null) {
      const ids = this.ftsMatchIds;
      list = this.tracks.filter((t) => ids.has(t.id));
    } else {
      list = this.tracks.filter(
        (t) =>
          t.title.toLowerCase().includes(q) ||
          t.artistName.toLowerCase().includes(q) ||
          t.albumTitle.toLowerCase().includes(q) ||
          t.genre.toLowerCase().includes(q)
      );
    }

    if (this.trackSortField !== "default") {
      const dir = this.trackSortDir === "asc" ? 1 : -1;
      const field = this.trackSortField;
      list.sort((a, b) => {
        if (field === "year") {
          return ((a.year ?? 0) - (b.year ?? 0)) * dir;
        }
        if (field === "durationMs") {
          return (a.durationMs - b.durationMs) * dir;
        }
        return a[field].localeCompare(b[field], "ru") * dir;
      });
    }
    return list;
  }

  private computeFilteredAlbums(): Album[] {
    const q = this.searchQuery.trim().toLowerCase();
    const list = !q
      ? this.albums
      : this.albums.filter(
          (a) =>
            a.title.toLowerCase().includes(q) ||
            a.artistName.toLowerCase().includes(q) ||
            String(a.year ?? "").includes(q)
        );
    return sortAlbums(list, this.albumSortField, this.albumSortDir);
  }

  private computeFilteredArtists(): Artist[] {
    const q = this.searchQuery.trim().toLowerCase();
    if (!q) return this.artists;
    return this.artists.filter((a) => a.name.toLowerCase().includes(q));
  }

  setSection(section: LibrarySection): void {
    this.activeSection = section;
  }

  toggleSidebar(): void {
    this.sidebarExpanded = !this.sidebarExpanded;
  }

  toggleTrackSort(field: TrackSortField): void {
    if (this.trackSortField === field) {
      this.trackSortDir = this.trackSortDir === "asc" ? "desc" : "asc";
    } else {
      this.trackSortField = field;
      this.trackSortDir = "asc";
    }
  }

  toggleAlbumSort(field: AlbumSortField): void {
    if (this.albumSortField === field) {
      this.albumSortDir = this.albumSortDir === "asc" ? "desc" : "asc";
    } else {
      this.albumSortField = field;
      this.albumSortDir = field === "year" ? "desc" : "asc";
    }
  }

  getTrackById(id: number): Track | undefined {
    return this.tracks.find((t) => t.id === id);
  }

  getTracksByIds(ids: number[]): Track[] {
    const map = new Map(this.tracks.map((t) => [t.id, t]));
    return ids.map((id) => map.get(id)).filter((t): t is Track => Boolean(t));
  }

  getAlbumTracks(albumId: number): Track[] {
    return this.tracks
      .filter((t) => t.albumId === albumId)
      .sort(
        (a, b) => a.discNumber - b.discNumber || a.trackNumber - b.trackNumber
      );
  }

  getArtistById(artistId: number): Artist | undefined {
    return this.artists.find((a) => a.id === artistId);
  }

  getArtistTracks(artistId: number): Track[] {
    return this.tracks.filter((t) => t.artistId === artistId);
  }

  getArtistAlbums(artistId: number): Album[] {
    return this.albums
      .filter((a) => a.artistId === artistId)
      .sort((a, b) => (b.year ?? 0) - (a.year ?? 0));
  }

  getReleaseView(releaseId: string, kind: ReleaseKind): ReleaseView | null {
    if (kind === "album") {
      const album = this.albums.find((a) => String(a.id) === releaseId);
      if (!album) return null;
      return {
        id: String(album.id),
        kind: "album",
        title: album.title,
        subtitle: album.artistName,
        artistId: album.artistId,
        year: album.year,
        coverUrl: album.coverUrl,
        accentColor: album.accentColor,
        isFavorite: album.isFavorite,
        tracks: this.getAlbumTracks(album.id),
      };
    }

    if (kind === "mix") {
      const mix = this.mixes.find((m) => m.id === releaseId);
      if (!mix) return null;
      return {
        id: mix.id,
        kind: "mix",
        title: mix.title,
        subtitle: mix.subtitle,
        artistId: null,
        year: null,
        coverUrl: mix.coverUrl,
        accentColor: mix.accentColor,
        isFavorite: mix.isFavorite,
        tracks: this.getTracksByIds(mix.trackIds),
      };
    }

    const playlist = this.playlists.find((p) => p.id === releaseId);
    if (!playlist) return null;
    return {
      id: playlist.id,
      kind: "playlist",
      title: playlist.name,
      subtitle: playlist.subtitle,
      artistId: null,
      year: null,
      coverUrl: playlist.coverUrl,
      accentColor: playlist.accentColor,
      isFavorite: playlist.isFavorite,
      tracks: this.getTracksByIds(playlist.trackIds),
    };
  }

  toggleTrackFavorite(trackId: number): void {
    this.tracks = this.tracks.map((t) =>
      t.id === trackId ? { ...t, isFavorite: !t.isFavorite } : t
    );
  }

  toggleReleaseFavorite(releaseId: string, kind: ReleaseKind): void {
    if (kind === "album") {
      this.albums = this.albums.map((a) =>
        String(a.id) === releaseId ? { ...a, isFavorite: !a.isFavorite } : a
      );
    } else if (kind === "mix") {
      this.mixes = this.mixes.map((m) =>
        m.id === releaseId ? { ...m, isFavorite: !m.isFavorite } : m
      );
    } else {
      this.playlists = this.playlists.map((p) =>
        p.id === releaseId ? { ...p, isFavorite: !p.isFavorite } : p
      );
    }
  }

  addTrackToPlaylist(playlistId: string, trackId: number): boolean {
    let added = false;
    this.playlists = this.playlists.map((p) => {
      if (p.id !== playlistId) return p;
      if (p.trackIds.includes(trackId)) return p;
      added = true;
      return { ...p, trackIds: [...p.trackIds, trackId] };
    });
    return added;
  }

  createPlaylist(name: string, initialTrackId?: number): Playlist | null {
    const trimmed = name.trim();
    if (!trimmed) return null;
    const id = `pl-${Date.now()}`;
    const track = initialTrackId ? this.getTrackById(initialTrackId) : undefined;
    const created: Playlist = {
      id,
      name: trimmed,
      subtitle: "Локальный плейлист",
      coverUrl: track?.albumCoverUrl ?? null,
      accentColor: track?.albumAccentColor ?? "#8C7AE6",
      trackIds: initialTrackId ? [initialTrackId] : [],
      isFavorite: false,
      createdAt: new Date().toISOString(),
    };
    this.playlists = [created, ...this.playlists];
    return created;
  }

  async addFolder(): Promise<void> {
    this.error = null;
    const path = await api.pickFolderPath();
    if (!path) return;

    if (isTauriRuntime()) {
      try {
        const added = await ipcAddFolder(path);
        const mediaFolder: MediaFolder = {
          id: added.id,
          path: added.path,
          recursive: added.recursive,
          trackCount: 0,
          lastScanAt: added.lastScanAt,
          status: "scanning",
          scanProgress: null,
          lastScanSummary: null,
        };
        if (!this.folders.some((f) => f.id === added.id)) {
          this.folders = [...this.folders, mediaFolder];
        }
        await this.scanFolder(added.id);
      } catch (err) {
        this.error = err instanceof Error ? err.message : String(err);
      }
      return;
    }

    if (this.folders.some((f) => f.path.toLowerCase() === path.toLowerCase())) {
      return;
    }
    const nextId =
      this.folders.reduce((max, f) => Math.max(max, f.id), 0) + 1;
    const folder: MediaFolder = {
      id: nextId,
      path,
      recursive: true,
      trackCount: 0,
      lastScanAt: null,
      status: "scanning",
    };
    this.folders = [...this.folders, folder];
    await this.scanFolder(nextId);
  }

  async scanFolder(folderId: number): Promise<void> {
    this.error = null;
    this.folders = this.folders.map((f) =>
      f.id === folderId ? { ...f, status: "scanning", scanProgress: null } : f
    );

    if (isTauriRuntime()) {
      try {
        const result = await ipcScanFolder(folderId);
        const summary = formatScanSummary(result);
        this.folders = this.folders.map((f) =>
          f.id === folderId
            ? {
                ...f,
                status: "idle",
                scanProgress: null,
                lastScanAt: new Date().toISOString(),
                lastScanSummary: summary,
              }
            : f
        );
        await this.refreshFromBackend();
      } catch (err) {
        this.error = err instanceof Error ? err.message : String(err);
        this.folders = this.folders.map((f) =>
          f.id === folderId ? { ...f, status: "idle", scanProgress: null } : f
        );
      }
      return;
    }

    setTimeout(() => {
      this.folders = this.folders.map((f) =>
        f.id === folderId
          ? {
              ...f,
              status: "idle",
              lastScanAt: new Date().toISOString(),
              trackCount: f.trackCount || 12,
            }
          : f
      );
    }, 500);
  }

  async reindexFolder(folderId: number): Promise<void> {
    this.error = null;
    this.folders = this.folders.map((f) =>
      f.id === folderId
        ? { ...f, status: "reindexing", scanProgress: null }
        : f
    );

    if (isTauriRuntime()) {
      try {
        const result = await ipcScanFolder(folderId);
        const summary = formatScanSummary(result);
        this.folders = this.folders.map((f) =>
          f.id === folderId
            ? {
                ...f,
                status: "idle",
                scanProgress: null,
                lastScanAt: new Date().toISOString(),
                lastScanSummary: summary,
              }
            : f
        );
        await this.refreshFromBackend();
      } catch (err) {
        this.error = err instanceof Error ? err.message : String(err);
        this.folders = this.folders.map((f) =>
          f.id === folderId ? { ...f, status: "idle", scanProgress: null } : f
        );
      }
      return;
    }

    setTimeout(() => {
      this.folders = this.folders.map((f) =>
        f.id === folderId
          ? { ...f, status: "idle", lastScanAt: new Date().toISOString() }
          : f
      );
    }, 700);
  }

  async removeFolder(folderId: number): Promise<void> {
    this.error = null;
    if (isTauriRuntime()) {
      try {
        await ipcRemoveFolder(folderId);
        this.folders = this.folders.filter((f) => f.id !== folderId);
        await this.refreshFromBackend();
      } catch (err) {
        this.error = err instanceof Error ? err.message : String(err);
      }
      return;
    }
    this.folders = this.folders.filter((f) => f.id !== folderId);
  }
}

export const libraryStore = new LibraryStore();
