import { convertFileSrc } from "@tauri-apps/api/core";
import {
  addFolder as ipcAddFolder,
  addTrackToPlaylist as ipcAddTrackToPlaylist,
  createPlaylist as ipcCreatePlaylist,
  clearPlaylistCover as ipcClearPlaylistCover,
  deletePlaylist as ipcDeletePlaylist,
  exportPlaylist as ipcExportPlaylist,
  getMixes as ipcGetMixes,
  importPlaylist as ipcImportPlaylist,
  isTauriRuntime,
  listFavoriteAlbums as ipcListFavoriteAlbums,
  listFolders as ipcListFolders,
  listPlaylists as ipcListPlaylists,
  listTracks as ipcListTracks,
  onScanProgress,
  removeFolder as ipcRemoveFolder,
  removeTrackFromPlaylist as ipcRemoveTrackFromPlaylist,
  renamePlaylist as ipcRenamePlaylist,
  resetLibrary as ipcResetLibrary,
  scanFolder as ipcScanFolder,
  searchTracks as ipcSearchTracks,
  setPlaylistCover as ipcSetPlaylistCover,
  toggleFavoriteAlbum as ipcToggleFavoriteAlbum,
  toggleFavoriteTrack as ipcToggleFavoriteTrack,
  updatePlaylist as ipcUpdatePlaylist,
} from "$lib/api";
import { api } from "$lib/api/client";
import {
  buildLibraryFromTrackItems,
  collectCollageCovers,
  makeFavoritesCover,
  mapMixItemsToMixes,
  resolvePlaylistCover,
} from "$lib/api/libraryMapper";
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
  GenreSortField,
  LibrarySection,
  LibraryViewMode,
  MediaFolder,
  Mix,
  Playlist,
  PlaylistItem,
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

const genreCollator = new Intl.Collator("ru", {
  numeric: true,
  sensitivity: "base",
});

/** Псевдо-жанр для треков без тегов жанра; в списке жанров всегда в конце. */
export const UNTAGGED_GENRE = "Без жанра";

export interface GenreEntry {
  name: string;
  trackCount: number;
  /** Up to 4 unique real album covers of the genre's tracks (2×2 collage, like home mixes). */
  coverUrls: string[];
}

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

function buildInitialMockPlaylists(): Playlist[] {
  const favCover = makeFavoritesCover();
  const favTrackIds = INITIAL_TRACKS.filter((t) => t.isFavorite).map((t) => t.id);
  const trackById = new Map(INITIAL_TRACKS.map((t) => [t.id, t]));
  const favorites: Playlist = {
    id: "favorites",
    name: "Избранное",
    subtitle: "Любимые треки и альбомы",
    coverUrl: favCover.coverUrl,
    accentColor: favCover.accentColor,
    trackIds: favTrackIds,
    isFavorite: false,
    isFavorites: true,
    createdAt: "2026-01-01T00:00:00.000Z",
  };
  const custom = INITIAL_PLAYLISTS.map((p) => {
    const visuals = resolvePlaylistCover(p.id, p.name, p.trackIds, trackById);
    return {
      ...p,
      coverUrl: visuals.coverUrl,
      coverUrls: visuals.coverUrls,
      accentColor: visuals.accentColor,
    };
  });
  return [favorites, ...custom];
}

export class LibraryStore {
  tracks = $state<Track[]>(isTauriRuntime() ? [] : [...INITIAL_TRACKS]);
  albums = $state<Album[]>(isTauriRuntime() ? [] : [...INITIAL_ALBUMS]);
  artists = $state<Artist[]>(isTauriRuntime() ? [] : [...INITIAL_ARTISTS]);
  mixes = $state<Mix[]>(isTauriRuntime() ? [] : [...INITIAL_MIXES]);
  playlists = $state<Playlist[]>(
    isTauriRuntime() ? [] : buildInitialMockPlaylists()
  );
  folders = $state<MediaFolder[]>(isTauriRuntime() ? [] : [...INITIAL_FOLDERS]);
  /** Ordered favorite album keys (dbAlbumId in Tauri, album.id in mock mode), newest first. */
  favoriteAlbumOrder = $state<number[]>(
    isTauriRuntime() ? [] : INITIAL_ALBUMS.filter((a) => a.isFavorite).map((a) => a.id)
  );

  loading = $state<boolean>(false);
  error = $state<string | null>(null);
  /** Итог последнего импорта M3U8 (для плашки со статистикой в PlaylistsView). */
  lastImport = $state<{ resolved: number; skipped: number } | null>(null);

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

  genreSortField = $state<GenreSortField>("name");
  genreSortDir = $state<SortDirection>("asc");

  private unlistenScan: (() => void) | null = null;
  private searchTimer: ReturnType<typeof setTimeout> | null = null;
  private searchSeq = 0;

  recentAlbums = $derived<Album[]>(
    [...this.albums]
      .sort((a, b) => b.addedAt.localeCompare(a.addedAt))
      .slice(0, 7)
  );

  visiblePlaylists = $derived<Playlist[]>(this.playlists.slice(0, 7));

  favoritesPlaylist = $derived<Playlist | null>(
    this.playlists.find((p) => p.isFavorites) ?? null
  );

  favoriteAlbums = $derived<Album[]>(this.computeFavoriteAlbums());

  filteredTracks = $derived<Track[]>(this.computeFilteredTracks());
  filteredAlbums = $derived<Album[]>(this.computeFilteredAlbums());
  filteredArtists = $derived<Artist[]>(this.computeFilteredArtists());

  /** Жанры фонотеки по алфавиту, «Без жанра» — в конце списка. */
  genreEntries = $derived<GenreEntry[]>(this.computeGenreEntries());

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
    const coverUrlResolver = defaultCoverUrlResolver();
    try {
      const [rawFolders, rawTracks, rawPlaylists, rawFavAlbumIds, rawMixes] =
        await Promise.all([
          ipcListFolders(),
          ipcListTracks(),
          ipcListPlaylists(),
          ipcListFavoriteAlbums(),
          ipcGetMixes(),
        ]);

      const favPlaylistRaw = rawPlaylists.find((p) => p.isFavorites);
      const favTrackIds = new Set<number>(favPlaylistRaw?.trackIds ?? []);
      const favAlbumIds = new Set<number>(rawFavAlbumIds);
      this.favoriteAlbumOrder = rawFavAlbumIds;

      const built = buildLibraryFromTrackItems(
        rawTracks,
        favTrackIds,
        favAlbumIds,
        coverUrlResolver
      );
      this.tracks = built.tracks;
      this.albums = built.albums;
      this.artists = built.artists;
      this.mixes = mapMixItemsToMixes(rawMixes, built.tracks);

      const favCover = makeFavoritesCover();
      this.playlists = rawPlaylists.map((p) => {
        if (p.isFavorites) {
          return {
            id: "favorites",
            dbId: p.id,
            name: p.name,
            subtitle: "Любимые треки и альбомы",
            coverUrl: favCover.coverUrl,
            accentColor: favCover.accentColor,
            trackIds: p.trackIds,
            isFavorite: false,
            isFavorites: true,
            createdAt: p.createdAt,
          };
        }
        // Пользовательская обложка (файл в каталоге covers) перекрывает коллаж.
        return this.mapUserPlaylistItem(p, coverUrlResolver);
      });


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

  private computeFavoriteAlbums(): Album[] {
    const byKey = new Map<number, Album>();
    for (const album of this.albums) {
      if (album.isFavorite) {
        byKey.set(album.dbAlbumId ?? album.id, album);
      }
    }
    const ordered: Album[] = [];
    const seen = new Set<number>();
    for (const key of this.favoriteAlbumOrder) {
      const album = byKey.get(key);
      if (album && !seen.has(album.id)) {
        ordered.push(album);
        seen.add(album.id);
      }
    }
    for (const album of byKey.values()) {
      if (!seen.has(album.id)) {
        ordered.push(album);
      }
    }
    return ordered;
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

  private computeGenreEntries(): GenreEntry[] {
    const counts = new Map<string, number>();
    // До 4 уникальных реальных обложек альбомов жанра — коллаж 2×2, как у миксов на главной.
    const coversByGenre = new Map<string, string[]>();
    const seenCovers = new Map<string, Set<string>>();
    const trackById = new Map(this.tracks.map((t) => [t.id, t]));

    for (const track of this.tracks) {
      const genres = track.genres ?? [];
      const genreKeys = genres.length === 0 ? [UNTAGGED_GENRE] : genres;
      for (const genre of genreKeys) {
        counts.set(genre, (counts.get(genre) ?? 0) + 1);
      }
      // Обложка трека попадает в коллажи всех его жанров (порядок библиотеки).
      const collage = collectCollageCovers([track.id], trackById, 1);
      if (collage.length === 0) continue;
      for (const genre of genreKeys) {
        let covers = coversByGenre.get(genre);
        if (!covers) {
          covers = [];
          coversByGenre.set(genre, covers);
          seenCovers.set(genre, new Set());
        }
        const seen = seenCovers.get(genre)!;
        if (seen.has(collage[0]) || covers.length >= 4) continue;
        seen.add(collage[0]);
        covers.push(collage[0]);
      }
    }

    const entries = Array.from(counts.entries()).map(([name, trackCount]) => ({
      name,
      trackCount,
      coverUrls: coversByGenre.get(name) ?? [],
    }));
    return this.sortGenreEntries(entries);
  }

  /** Сортировка жанров: по названию или по числу треков; «Без жанра» всегда в конце. */
  private sortGenreEntries(entries: GenreEntry[]): GenreEntry[] {
    const untagged = entries.filter((e) => e.name === UNTAGGED_GENRE);
    const rest = entries.filter((e) => e.name !== UNTAGGED_GENRE);
    const dir = this.genreSortDir === "asc" ? 1 : -1;
    rest.sort((a, b) => {
      if (this.genreSortField === "count") {
        return dir * (a.trackCount - b.trackCount || genreCollator.compare(a.name, b.name));
      }
      return dir * genreCollator.compare(a.name, b.name);
    });
    return [...rest, ...untagged];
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

  toggleGenreSort(field: GenreSortField): void {
    if (this.genreSortField === field) {
      this.genreSortDir = this.genreSortDir === "asc" ? "desc" : "asc";
    } else {
      this.genreSortField = field;
      // По названию — А-Я; по числу треков — сначала популярные.
      this.genreSortDir = field === "count" ? "desc" : "asc";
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
    // Треки, где артист основной (artistId) ИЛИ участник коллаборации
    // (junction track_artists → track.artists).
    return this.tracks.filter(
      (t) =>
        t.artistId === artistId || (t.artists ?? []).some((a) => a.id === artistId),
    );
  }

  /** Треки конкретного жанра; UNTAGGED_GENRE возвращает треки без жанров. */
  getGenreTracks(genre: string): Track[] {
    const list =
      genre === UNTAGGED_GENRE
        ? this.tracks.filter((t) => (t.genres ?? []).length === 0)
        : this.tracks.filter((t) => (t.genres ?? []).includes(genre));
    return list.sort((a, b) => naturalCollator.compare(a.title, b.title));
  }

  getArtistAlbums(artistId: number): Album[] {
    // Альбомы, где артист — основной исполнитель альбома ИЛИ участник
    // коллаборации (junction track_artists → artist.albumIds).
    const artist = this.artists.find((a) => a.id === artistId);
    const collabAlbumIds =
      artist?.albumIds !== undefined ? new Set(artist.albumIds) : null;
    return this.albums
      .filter(
        (a) => a.artistId === artistId || (collabAlbumIds?.has(a.id) ?? false),
      )
      .sort((a, b) => (b.year ?? 0) - (a.year ?? 0));
  }

  getReleaseView(releaseId: string, kind: ReleaseKind): ReleaseView | null {
    if (kind === "genre") {
      const tracks = this.getGenreTracks(releaseId);
      const entry = this.genreEntries.find((g) => g.name === releaseId);
      return {
        id: releaseId,
        kind: "genre",
        title: releaseId,
        subtitle: "Жанр",
        artistId: null,
        year: null,
        coverUrl: entry?.coverUrls[0] ?? null,
        coverUrls: entry?.coverUrls,
        accentColor: "",
        isFavorite: false,
        tracks,
      };
    }

    if (kind === "album") {
      const album = this.albums.find((a) => String(a.id) === releaseId);
      if (!album) return null;
      return {
        id: String(album.id),
        kind: "album",
        title: album.title,
        subtitle: album.artistName,
        artistId: album.artistId,
        artists: album.artists,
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
        coverUrls: mix.coverUrls,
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
      coverUrls: playlist.coverUrls,
      accentColor: playlist.accentColor,
      isFavorite: playlist.isFavorite,
      isFavorites: playlist.isFavorites ?? false,
      tracks: this.getTracksByIds(playlist.trackIds),
    };
  }

  private applyTrackFavoriteLocal(trackId: number, isFav: boolean): void {
    this.tracks = this.tracks.map((t) =>
      t.id === trackId ? { ...t, isFavorite: isFav } : t
    );
    this.playlists = this.playlists.map((p) => {
      if (!p.isFavorites) return p;
      const without = p.trackIds.filter((id) => id !== trackId);
      return {
        ...p,
        trackIds: isFav ? [trackId, ...without] : without,
      };
    });
  }

  toggleTrackFavorite(trackId: number): void {
    const current = this.tracks.find((t) => t.id === trackId);
    if (!current) return;
    const prevFav = current.isFavorite;
    const nextFav = !prevFav;
    this.applyTrackFavoriteLocal(trackId, nextFav);

    if (isTauriRuntime()) {
      void ipcToggleFavoriteTrack(trackId)
        .then((actual) => {
          if (actual !== nextFav) {
            this.applyTrackFavoriteLocal(trackId, actual);
          }
        })
        .catch((err) => {
          this.applyTrackFavoriteLocal(trackId, prevFav);
          this.error = err instanceof Error ? err.message : String(err);
        });
    }
  }

  private applyAlbumFavoriteLocal(albumId: number, key: number, isFav: boolean): void {
    this.albums = this.albums.map((a) =>
      a.id === albumId ? { ...a, isFavorite: isFav } : a
    );
    const without = this.favoriteAlbumOrder.filter((id) => id !== key);
    this.favoriteAlbumOrder = isFav ? [key, ...without] : without;
  }

  toggleReleaseFavorite(releaseId: string, kind: ReleaseKind): void {
    if (kind === "album") {
      const album = this.albums.find((a) => String(a.id) === releaseId);
      if (!album) return;
      const prevFav = album.isFavorite;
      const nextFav = !prevFav;
      const key = album.dbAlbumId ?? album.id;
      this.applyAlbumFavoriteLocal(album.id, key, nextFav);

      if (isTauriRuntime() && album.dbAlbumId !== null && album.dbAlbumId !== undefined) {
        const dbAlbumId = album.dbAlbumId;
        void ipcToggleFavoriteAlbum(dbAlbumId)
          .then((actual) => {
            if (actual !== nextFav) {
              this.applyAlbumFavoriteLocal(album.id, key, actual);
            }
          })
          .catch((err) => {
            this.applyAlbumFavoriteLocal(album.id, key, prevFav);
            this.error = err instanceof Error ? err.message : String(err);
          });
      }
    } else if (kind === "mix") {
      this.mixes = this.mixes.map((m) =>
        m.id === releaseId ? { ...m, isFavorite: !m.isFavorite } : m
      );
    } else if (kind === "playlist") {
      this.playlists = this.playlists.map((p) =>
        p.id === releaseId ? { ...p, isFavorite: !p.isFavorite } : p
      );
    }
  }

  private withUpdatedPlaylistTracks(
    playlist: Playlist,
    nextTrackIds: number[]
  ): Playlist {
    if (playlist.isFavorites) {
      return { ...playlist, trackIds: nextTrackIds };
    }
    const trackById = new Map(this.tracks.map((t) => [t.id, t]));
    const visuals = resolvePlaylistCover(
      playlist.dbId !== undefined ? String(playlist.dbId) : playlist.id,
      playlist.name,
      nextTrackIds,
      trackById
    );
    return {
      ...playlist,
      trackIds: nextTrackIds,
      // Пользовательская обложка не сбрасывается при изменении состава треков.
      coverUrl: playlist.customCoverUrl ?? visuals.coverUrl,
      coverUrls: visuals.coverUrls,
      accentColor: visuals.accentColor,
    };
  }

  addTrackToPlaylist(playlistId: string, trackId: number): boolean {
    const target = this.playlists.find((p) => p.id === playlistId);
    if (!target) return false;
    if (target.trackIds.includes(trackId)) return false;

    if (target.isFavorites) {
      this.toggleTrackFavorite(trackId);
      return true;
    }

    const prevPlaylist = target;
    this.playlists = this.playlists.map((p) =>
      p.id === playlistId
        ? this.withUpdatedPlaylistTracks(p, [...p.trackIds, trackId])
        : p
    );

    if (isTauriRuntime() && target.dbId !== undefined) {
      const dbId = target.dbId;
      void ipcAddTrackToPlaylist(dbId, trackId).catch((err) => {
        this.playlists = this.playlists.map((p) =>
          p.id === playlistId ? prevPlaylist : p
        );
        this.error = err instanceof Error ? err.message : String(err);
      });
    }
    return true;
  }

  removeTrackFromPlaylist(playlistId: string, trackId: number): boolean {
    const target = this.playlists.find((p) => p.id === playlistId);
    if (!target) return false;
    if (!target.trackIds.includes(trackId)) return false;

    if (target.isFavorites) {
      this.toggleTrackFavorite(trackId);
      return true;
    }

    const prevPlaylist = target;
    const nextTrackIds = target.trackIds.filter((id) => id !== trackId);
    this.playlists = this.playlists.map((p) =>
      p.id === playlistId
        ? this.withUpdatedPlaylistTracks(p, nextTrackIds)
        : p
    );

    if (isTauriRuntime() && target.dbId !== undefined) {
      const dbId = target.dbId;
      void ipcRemoveTrackFromPlaylist(dbId, trackId).catch((err) => {
        this.playlists = this.playlists.map((p) =>
          p.id === playlistId ? prevPlaylist : p
        );
        this.error = err instanceof Error ? err.message : String(err);
      });
    }
    return true;
  }

  createPlaylist(name: string, initialTrackId?: number): Playlist | null {
    const trimmed = name.trim();
    if (!trimmed) return null;
    const tempId = `pl-${Date.now()}`;
    const initialIds = initialTrackId ? [initialTrackId] : [];
    const trackById = new Map(this.tracks.map((t) => [t.id, t]));
    const visuals = resolvePlaylistCover(tempId, trimmed, initialIds, trackById);
    const created: Playlist = {
      id: tempId,
      name: trimmed,
      subtitle: "Локальный плейлист",
      coverUrl: visuals.coverUrl,
      coverUrls: visuals.coverUrls,
      accentColor: visuals.accentColor,
      trackIds: initialIds,
      isFavorite: false,
      isFavorites: false,
      createdAt: new Date().toISOString(),
    };

    const favIndex = this.playlists.findIndex((p) => p.isFavorites);
    if (favIndex >= 0) {
      this.playlists = [
        ...this.playlists.slice(0, favIndex + 1),
        created,
        ...this.playlists.slice(favIndex + 1),
      ];
    } else {
      this.playlists = [created, ...this.playlists];
    }

    if (isTauriRuntime()) {
      void ipcCreatePlaylist(trimmed, initialTrackId)
        .then((saved) => {
          this.playlists = this.playlists.map((p) =>
            p.id === tempId
              ? {
                  ...p,
                  id: `pl-${saved.id}`,
                  dbId: saved.id,
                  trackIds: saved.trackIds,
                  createdAt: saved.createdAt,
                }
              : p
          );
        })
        .catch((err) => {
          this.playlists = this.playlists.filter((p) => p.id !== tempId);
          this.error = err instanceof Error ? err.message : String(err);
        });
    }
    return created;
  }

  /**
   * Создать плейлист из модального окна редактора (название, описание и
   * опциональная обложка). В Tauri дожидается реального ID из SQLite и
   * копирования обложки, чтобы сразу открыть готовый плейлист и показать
   * валидационные ошибки прямо в форме.
   */
  async createPlaylistWithDetails(input: {
    name: string;
    description?: string;
    coverImagePath?: string | null;
    coverPreviewUrl?: string | null;
  }): Promise<{ playlist: Playlist | null; error: string | null }> {
    const trimmedName = input.name.trim();
    if (!trimmedName) {
      return { playlist: null, error: "Название плейлиста не может быть пустым" };
    }
    const trimmedDesc = (input.description ?? "").trim();

    const duplicate = this.playlists.some(
      (p) => p.name.toLowerCase() === trimmedName.toLowerCase()
    );
    if (duplicate) {
      return {
        playlist: null,
        error: `Плейлист с названием «${trimmedName}» уже существует`,
      };
    }

    const insertPlaylist = (pl: Playlist) => {
      const favIndex = this.playlists.findIndex((p) => p.isFavorites);
      if (favIndex >= 0) {
        this.playlists = [
          ...this.playlists.slice(0, favIndex + 1),
          pl,
          ...this.playlists.slice(favIndex + 1),
        ];
      } else {
        this.playlists = [pl, ...this.playlists];
      }
    };

    if (isTauriRuntime()) {
      try {
        const saved = await ipcCreatePlaylist(trimmedName, undefined, trimmedDesc);
        let coverPath = saved.coverPath;
        if (input.coverImagePath) {
          coverPath = await ipcSetPlaylistCover(saved.id, input.coverImagePath);
        }
        const mapped = this.mapUserPlaylistItem(
          { ...saved, coverPath, description: trimmedDesc },
          defaultCoverUrlResolver()
        );
        if (!this.playlists.some((p) => p.id === mapped.id)) {
          insertPlaylist(mapped);
        }
        this.error = null;
        return { playlist: mapped, error: null };
      } catch (err) {
        const message = err instanceof Error ? err.message : String(err);
        this.error = message;
        return { playlist: null, error: message };
      }
    }

    const tempId = `pl-${Date.now()}-${Math.floor(Math.random() * 1000)}`;
    const trackById = new Map(this.tracks.map((t) => [t.id, t]));
    const visuals = resolvePlaylistCover(tempId, trimmedName, [], trackById);
    const customCoverUrl = input.coverPreviewUrl ?? input.coverImagePath ?? null;
    const created: Playlist = {
      id: tempId,
      name: trimmedName,
      description: trimmedDesc,
      subtitle: "Локальный плейлист",
      coverUrl: customCoverUrl ?? visuals.coverUrl,
      coverUrls: visuals.coverUrls,
      customCoverUrl,
      accentColor: visuals.accentColor,
      trackIds: [],
      isFavorite: false,
      isFavorites: false,
      createdAt: new Date().toISOString(),
    };
    insertPlaylist(created);
    return { playlist: created, error: null };
  }

  /**
   * Обновить название, описание и обложку пользовательского плейлиста из
   * единого модального окна редактирования.
   */
  async updatePlaylistDetails(
    playlistId: string,
    input: {
      name: string;
      description: string;
      coverAction: "keep" | "clear" | { set: string; previewUrl?: string | null };
    }
  ): Promise<{ ok: boolean; error: string | null }> {
    const target = this.playlists.find((p) => p.id === playlistId);
    if (!target || target.isFavorites) {
      return { ok: false, error: "Этот плейлист нельзя редактировать" };
    }
    const trimmedName = input.name.trim();
    if (!trimmedName) {
      return { ok: false, error: "Название плейлиста не может быть пустым" };
    }
    const trimmedDesc = input.description.trim();

    const duplicate = this.playlists.some(
      (p) => p.id !== playlistId && p.name.toLowerCase() === trimmedName.toLowerCase()
    );
    if (duplicate) {
      return {
        ok: false,
        error: `Плейлист с названием «${trimmedName}» уже существует`,
      };
    }

    const trackById = new Map(this.tracks.map((t) => [t.id, t]));
    const fallbackVisuals = resolvePlaylistCover(
      String(target.dbId ?? target.id),
      trimmedName,
      target.trackIds,
      trackById
    );

    if (isTauriRuntime() && target.dbId !== undefined) {
      try {
        await ipcUpdatePlaylist(target.dbId, trimmedName, trimmedDesc);
        let nextCustomCoverUrl = target.customCoverUrl ?? null;

        if (input.coverAction === "clear") {
          if (target.customCoverUrl) {
            await ipcClearPlaylistCover(target.dbId);
          }
          nextCustomCoverUrl = null;
        } else if (typeof input.coverAction === "object") {
          const savedPath = await ipcSetPlaylistCover(target.dbId, input.coverAction.set);
          nextCustomCoverUrl = convertFileSrc(savedPath);
        }

        this.playlists = this.playlists.map((p) =>
          p.id === playlistId
            ? {
                ...p,
                name: trimmedName,
                description: trimmedDesc,
                customCoverUrl: nextCustomCoverUrl,
                coverUrl: nextCustomCoverUrl ?? fallbackVisuals.coverUrl,
                coverUrls: fallbackVisuals.coverUrls,
              }
            : p
        );
        this.error = null;
        return { ok: true, error: null };
      } catch (err) {
        const message = err instanceof Error ? err.message : String(err);
        this.error = message;
        return { ok: false, error: message };
      }
    }

    let nextCustomCoverUrl = target.customCoverUrl ?? null;
    if (input.coverAction === "clear") {
      nextCustomCoverUrl = null;
    } else if (typeof input.coverAction === "object") {
      nextCustomCoverUrl = input.coverAction.previewUrl ?? input.coverAction.set;
    }

    this.playlists = this.playlists.map((p) =>
      p.id === playlistId
        ? {
            ...p,
            name: trimmedName,
            description: trimmedDesc,
            customCoverUrl: nextCustomCoverUrl,
            coverUrl: nextCustomCoverUrl ?? fallbackVisuals.coverUrl,
            coverUrls: fallbackVisuals.coverUrls,
          }
        : p
    );
    return { ok: true, error: null };
  }

  /** Переименовать плейлист (оптимистично; откат при ошибке IPC). */
  renamePlaylist(playlistId: string, newName: string): boolean {
    const target = this.playlists.find((p) => p.id === playlistId);
    if (!target || target.isFavorites) return false;
    const trimmed = newName.trim();
    if (!trimmed) return false;

    const prevPlaylist = target;
    this.playlists = this.playlists.map((p) =>
      p.id === playlistId ? { ...p, name: trimmed } : p
    );

    if (isTauriRuntime() && target.dbId !== undefined) {
      const dbId = target.dbId;
      void ipcRenamePlaylist(dbId, trimmed).catch((err) => {
        this.playlists = this.playlists.map((p) =>
          p.id === playlistId ? prevPlaylist : p
        );
        this.error = err instanceof Error ? err.message : String(err);
      });
    }
    return true;
  }

  /** Удалить плейлист (оптимистично; восстановление при ошибке IPC). */
  deletePlaylist(playlistId: string): boolean {
    const target = this.playlists.find((p) => p.id === playlistId);
    if (!target || target.isFavorites) return false;

    const prevPlaylists = this.playlists;
    this.playlists = this.playlists.filter((p) => p.id !== playlistId);

    if (isTauriRuntime() && target.dbId !== undefined) {
      const dbId = target.dbId;
      void ipcDeletePlaylist(dbId).catch((err) => {
        this.playlists = prevPlaylists;
        this.error = err instanceof Error ? err.message : String(err);
      });
    }
    return true;
  }

  /**
   * Установить пользовательскую обложку плейлиста. Копирование в каталог
   * covers выполняет бэкенд; итоговый asset:// URL приходит в ответе IPC.
   */
  setPlaylistCover(playlistId: string, imagePath: string): boolean {
    const target = this.playlists.find((p) => p.id === playlistId);
    if (!target || target.isFavorites) return false;

    if (isTauriRuntime() && target.dbId !== undefined) {
      const dbId = target.dbId;
      void ipcSetPlaylistCover(dbId, imagePath)
        .then((coverPath) => {
          const customCoverUrl = convertFileSrc(coverPath);
          this.playlists = this.playlists.map((p) =>
            p.id === playlistId
              ? { ...p, coverUrl: customCoverUrl, customCoverUrl }
              : p
          );
        })
        .catch((err) => {
          this.error = err instanceof Error ? err.message : String(err);
        });
      return true;
    }
    return false;
  }

  /**
   * Маппинг PlaylistItem из бэкенда в доменную модель плейлиста (общий для
   * загрузки библиотеки и импорта M3U8): пользовательская обложка перекрывает
   * коллаж из треков.
   */
  private mapUserPlaylistItem(
    p: PlaylistItem,
    coverUrlResolver: ((path: string) => string | null) | null
  ): Playlist {
    const trackById = new Map(this.tracks.map((t) => [t.id, t]));
    const visuals = resolvePlaylistCover(String(p.id), p.name, p.trackIds, trackById);
    const customCoverUrl =
      p.coverPath && coverUrlResolver ? coverUrlResolver(p.coverPath) : null;
    return {
      id: `pl-${p.id}`,
      dbId: p.id,
      name: p.name,
      description: p.description ?? "",
      subtitle: "Локальный плейлист",
      coverUrl: customCoverUrl ?? visuals.coverUrl,
      coverUrls: visuals.coverUrls,
      customCoverUrl,
      accentColor: visuals.accentColor,
      trackIds: p.trackIds,
      isFavorite: false,
      isFavorites: false,
      createdAt: p.createdAt,
    };
  }

  /**
   * Экспортировать плейлист в файл M3U8. Диалог сохранения открывается здесь,
   * чтобы UI не зависел от деталей файловой системы. Возвращает число
   * записанных треков или null (отменённый диалог / плейлист не найден).
   */
  async exportPlaylist(playlistId: string): Promise<number | null> {
    const target = this.playlists.find((p) => p.id === playlistId);
    if (!target) return null;

    let targetPath: string | null;
    try {
      targetPath = await api.pickM3uSavePath(target.name);
    } catch (err) {
      // Диалог может упасть (нет прав плагина, сбой плагина) — показываем
      // ошибку вместо молчаливого необработанного rejection.
      this.error = err instanceof Error ? err.message : String(err);
      return null;
    }
    if (!targetPath || target.dbId === undefined) return null;

    try {
      const count = await ipcExportPlaylist(target.dbId, targetPath);
      this.error = null;
      return count;
    } catch (err) {
      this.error = err instanceof Error ? err.message : String(err);
      return null;
    }
  }

  /**
   * Импортировать плейлист из файла M3U8. Имя плейлиста берётся из имени
   * файла; пути сопоставляются с фонотекой на бэкенде. Возвращает true,
   * если плейлист создан (детали — в lastImport).
   */
  async importPlaylist(): Promise<boolean> {
    if (!isTauriRuntime()) return false;

    const sourcePath = await api.pickM3uOpenPath();
    if (!sourcePath) return false;

    try {
      const result = await ipcImportPlaylist(sourcePath);
      const exists = this.playlists.some((p) => p.dbId === result.playlist.id);
      if (!exists) {
        this.playlists = [
          ...this.playlists,
          this.mapUserPlaylistItem(result.playlist, defaultCoverUrlResolver()),
        ];
      }
      this.lastImport = { resolved: result.resolved, skipped: result.skipped };
      this.error = null;
      return true;
    } catch (err) {
      this.error = err instanceof Error ? err.message : String(err);
      return false;
    }
  }

  /** Убрать пользовательскую обложку — вернуться к коллажу из треков. */
  clearPlaylistCover(playlistId: string): boolean {
    const target = this.playlists.find((p) => p.id === playlistId);
    if (!target || target.isFavorites) return false;

    if (isTauriRuntime() && target.dbId !== undefined) {
      const dbId = target.dbId;
      const prevPlaylist = target;
      const trackById = new Map(this.tracks.map((t) => [t.id, t]));
      const visuals = resolvePlaylistCover(
        String(dbId),
        target.name,
        target.trackIds,
        trackById
      );
      // Оптимистично возвращаем коллаж.
      this.playlists = this.playlists.map((p) =>
        p.id === playlistId
          ? { ...p, coverUrl: visuals.coverUrl, customCoverUrl: null }
          : p
      );
      void ipcClearPlaylistCover(dbId).catch((err) => {
        this.playlists = this.playlists.map((p) =>
          p.id === playlistId ? prevPlaylist : p
        );
        this.error = err instanceof Error ? err.message : String(err);
      });
      return true;
    }
    return false;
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

  /// Полный сброс фонотеки: очистка треков/альбомов/исполнителей/жанров,
  /// истории, избранного и папок (плейлисты остаются пустыми).
  async resetLibrary(): Promise<void> {
    this.error = null;
    if (isTauriRuntime()) {
      try {
        await ipcResetLibrary();
      } catch (err) {
        this.error = err instanceof Error ? err.message : String(err);
        return;
      }
    }
    this.folders = [];
    await this.refreshFromBackend();
  }
}

export const libraryStore = new LibraryStore();
