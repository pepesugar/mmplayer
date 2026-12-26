# Релизы и CI MMPlayer

Сборка и релиз автоматизированы workflow-файлом [`.github/workflows/release.yml`](../.github/workflows/release.yml) (GitHub Actions).

**Когда выпускается релиз:** при пуше в `main`, если изменился исходный код приложения — `src/`, `src-tauri/src/`, `src-tauri/capabilities/`, `src-tauri/icons/`, `src-tauri/Cargo.*`, `src-tauri/build.rs`, `src-tauri/tauri.conf.json`, `static/`, а также корневые конфиги (`package.json`, `package-lock.json`, `svelte.config.js`, `vite.config.js`, `tsconfig.json`). Пуши, меняющие только документацию (`docs/`, `mockups/`, `*.md`), релиз не запускают. Ручной запуск доступен через `workflow_dispatch` («Run workflow» на вкладке Actions).

**Как определяется версия и описание:** источник правды — верхняя запись `CHANGELOG.md` (`## X.Y.Z — дата`). Версия пайплайна становится тегом `vX.Y.Z`, а текст записи — описанием релиза (Release Notes). Способ именования версий (что означает каждое из трёх чисел) — в отдельном документе [«Способ именования версий»](versioning.md); правила ведения CHANGELOG — в AGENTS.md.

**Порядок работы пайплайна:**

1. Job `test`: `npm ci`, `svelte-check` (`npm run check`), юнит-тесты (`npm run test`) и Rust-тесты (`cargo test` в `src-tauri/`).
2. Job `release`:
   * версия и описание читаются из верхней записи `CHANGELOG.md`;
   * проверяется, что тег `vX.Y.Z` ещё не существует — если версия не поднята, job падает с ошибкой («поднимите версию»);
   * версии синхронизируются: `package.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` (и `Cargo.lock`) приводятся к версии из CHANGELOG; бот-коммит `chore(release): vX.Y.Z [skip ci]` фиксирует их в `main` и становится тегом релиза;
   * `tauri-apps/tauri-action@v1` собирает приложение на `windows-latest` и публикует GitHub Release «MMPlayer vX.Y.Z» с установщиками NSIS (`.exe`) и MSI (`.msi`);
   * после публикации из релиза скачиваются установщики, по ним считается файл `SHA256SUMS.txt` (формат `<SHA-256>  <имя файла>`, совместим с `sha256sum -c`) и загружается в релиз. Так как приложение не подписано электронной подписью, этот файл — способ проверить подлинность скачанных установщиков (см. раздел «Проверка подлинности» в README).

**Что нужно знать:** никаких секретов, кроме дефолтного `GITHUB_TOKEN`, не требуется; если на `main` включена защита веток, разрешите пуш сервис-токену Actions или подключите PAT-секрет. Параллельные прогоны сериализуются (`concurrency: release`).
