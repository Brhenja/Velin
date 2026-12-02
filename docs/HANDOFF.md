# Velin — estado del desarrollo (traspaso a otro chat)

Launcher de Minecraft Java para Windows. C# / .NET 8 / WinForms, repo https://github.com/Brhenja/Velin (rama `main`).
Última versión PUBLICADA: **1.3.0**. **1.4.0** (separación de `Velin.Core` + ventana principal renovada, fuente, Vault, versiones de mods) está terminada y **compilada y probada por el usuario**; falta subirla a GitHub y publicar la release a mano (flujo en `docs/COMPILAR.md`).

## Reglas de trabajo del usuario
- Preguntarle las dudas ANTES de tocar código. Idioma: español rioplatense. Filosofía: liviano, minimalista, sin dependencias nuevas, sin regresiones.
- Entrega: .zip con el proyecto completo + README/CHANGELOG/notas de release actualizados + comandos de PowerShell (build.ps1, git, gh).
- Reparto acordado: 1.2.0 comodidad e infraestructura · 1.3.0 calidad · 1.4.0 separar `Velin.Core` · **2.0 = port a Rust con interfaz propia muy optimizada** (reemplaza al plan anterior de frontend Avalonia/Linux; en Linux harían falta el llavero del sistema para los tokens y apuntar a distros comunes).

## Estructura (Velin/Velin/)
- `Services/` lógica pura (sin WinForms; el proyecto de pruebas `tests/ServiceTests` compila Services+Models, no UI/Forms). `Models/`, `Forms/`, `UI/` (Theme, Localization, SkinRenderer, ImageCache, ContentTextRenderer...).
- Datos del usuario en `data\` junto al .exe. Temas JSON en `Assets\Themes`, idiomas JSON en `Assets\Lang` (+ `data\lang` del usuario).
- Pruebas: `dotnet run --project tests\ServiceTests -c Release` (script propio con `Check(bool, nombre)`; devuelve código 1 si algo falla).
- Build: `.\build.ps1` (pruebas + publish + zip portable + instalador Inno). Flags: `-SkipTests -SkipInstaller -NoSingleFile`.

## Qué trae 1.1.0 y 1.1.1 (ya publicadas)
Login Microsoft (Client ID aprobado c36a9fb6-4f2a-41ff-90bd-ae7cc92031eb), detalles de mods (RichTextBox nativo, galería, visor), Configuración por secciones,
temas Black & White, Java opcionales (GraalVM 21 / Semeru OpenJ9), paginación en buscadores, gestor de skins (premium + biblioteca local + CustomSkinLoader para offline),
cara de la skin en la ventana principal.

## 1.2.0 — HECHO en este zip (sin compilar)
1. **Empaquetado**: publish en UN solo `Velin.exe` (`-p:PublishSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true`, sin compresión) + carpeta `Assets\`; `build.ps1 -NoSingleFile` vuelve al modo viejo.
   Zip portable ahora trae UNA carpeta `Velin\`. Instalador Inno: `[InstallDelete]` borra las .dll sueltas de versiones viejas. `SHA256SUMS.txt` en `dist\`.
2. **GitHub Actions**: `.github/workflows/ci.yml` (pruebas+build en push/PR) y `release.yml` (al subir tag `vX.Y.Z`: pruebas, build, Inno vía choco, SHA256SUMS, notas desde CHANGELOG, release; paso opcional de firma SignPath si existe el secreto `SIGNPATH_API_TOKEN` y las variables `SIGNPATH_ORGANIZATION_ID/PROJECT_SLUG/POLICY_SLUG`). Verifica que el tag coincida con `<Version>` del csproj.
3. **Aviso de actualización**: `Services/UpdateService.cs` (API de releases de GitHub, hash por `digest` o SHA256SUMS.txt, solo descarga de github.com/Brhenja/Velin/releases/download), `Forms/UpdateForm.cs` (notas, "Descargar último .exe" que baja el instalador, verifica y lo ejecuta cerrando Velin; en portable abre la página), chequeo al iniciar cada 12 h (`CheckUpdatesOnStart`, `LastUpdateCheckUtc`, `SkippedUpdateVersion` en AppSettings), botón manual en Configuración → Acerca de.
4. **Acceso directo / --jugar**: `Services/ShortcutService.cs` (.lnk vía WScript.Shell COM dinámico), `Program.Main(string[] args)` → `MainForm(autoPlayInstance)`; ítem "Crear acceso directo..." en el menú de la instancia.
5. **Primer inicio guiado**: `Forms/FirstRunForm.cs` (idioma detectado por cultura, tema, usuario, avisos) cuando no existe settings.json (`SettingsManager.Exists`).
6. **Sistema de idiomas por JSON**: `Services/LanguageCatalog.cs` + `UI/Localization.cs` (carga `Assets\Lang\<código>.json` + `data\lang`, fallback a inglés, luego clave). Fuente normal para idiomas fuera de {es,en,pt-BR,de,fr,it} (`Theme.UseMedieval`). Selector de idioma de Configuración dinámico. Generados: `es.json` y `en.json` (414 claves; clave `lang.name` = nombre del idioma).
7. **Filtros del buscador**: `Forms/ContentFilterBar.cs` (orden, categoría, versión de MC editable, loader), `ContentFilter/ContentSort/ContentCategory` en Models, `ContentCatalog` (categorías Modrinth/CurseForge y versiones), `SearchPageAsync(..., filter)`.
8. **Actualizar modpacks (solo Modrinth)**: Instance guarda `ModpackSource/ProjectId/VersionId/VersionName` al instalar; `modpack-files.json` por instancia; `Services/ModpackUpdater.cs` (aparta a `modpack-update-trash\` lo que el pack nuevo ya no trae, baja solo lo que cambió por SHA1, overrides sin pisar config existente, `InstanceManager.ChangeVersion`), `Forms/ModpackUpdateForm.cs`, ítem "Actualizar modpack..." en el menú. CurseForge: se registra el origen pero NO hay actualización todavía.
9. **Importadores**: `Services/LauncherImporter.cs` (Prism/MultiMC/PolyMC, app de CurseForge, launcher oficial `.minecraft`; copia archivos, no toca el original; opciones mundos/mods/otros) + `Forms/ImportLaunchersForm.cs`; el botón "Importar..." ahora abre un menú (archivo / otro launcher).
10. Pruebas nuevas en `tests/ServiceTests/Program.cs` (bloque "v1.2.0"), incluida una que valida TODOS los `Assets\Lang\*.json` (mismas claves que es.json, mismos {0}/{1}, sin vacíos, con `lang.name`).
11. Bug corregido durante el desarrollo: choque de claves `btn_check_updates` (botón de mods de la ventana principal) → el botón de Configuración usa `btn_check_launcher_updates`.

## 1.2.0 — cerrada (lo hecho después de la lista de arriba)
- Compila sin errores ni warnings. Traducciones creadas: pt-BR, ru, de, fr, it, zh-CN, ja, tr, pl, uk, ko (13 idiomas; la prueba exige >= 13).
  No las revisó ningún nativo.
- Bug de empaquetado: el publish en un solo archivo NO copiaba a `publish\Assets` las .ttf, `velin.ico` ni `velin_bgmusic.wav`. `build.ps1` ahora copia
  `Velin\Assets` completa después del publish y falla si falta algo imprescindible. Las fuentes siguen como archivos sueltos (el launcher debe consumir poco RAM:
  NO cargarlas desde memoria).
- Fuentes por idioma: es/en/pt-BR/de/fr/it usan las medievales; el resto la normal de Windows; ko/ja/zh usan Malgun Gothic / Yu Gothic UI / Microsoft YaHei UI
  (`LanguageCatalog.CjkFontNames`, `Theme.PlainFont`).
- Primer inicio: ahora también splash, música y click; la barra de título se repinta al cambiar de tema (`RefreshTheme`).
- `release.yml` es manual (workflow_dispatch) y solo deja artefactos; las releases se suben a mano desde la web. SignPath NO fue aprobado (el proyecto todavía no
  tiene la relevancia que piden): el instalador sigue sin firmar.
- Documentación al día: README, README.en, CHANGELOG, docs/COMPILAR.md y docs/RELEASE-1.2.0.md.

## 1.3.0 — hecha (resumen para quien siga)
- Analizador de crashes (`Services/CrashAnalyzer.cs`, causas en `CrashReportForm`; textos `crash_*`). Capas e historial de skins (`MojangSkinService.GetProfileAsync/SetActiveCapeAsync/HideCapeAsync`, `SkinLibrary.AddHistory`, fila de capas en `SkinsForm`).
  Actualizar modpacks de CurseForge (`ModpackUpdater.ApplyCurseForgeAsync`; las instalaciones de CurseForge ahora guardan `modpack-files.json`).
- HiDPI: `VelinFormBase.ApplyLayoutDpi` + `UI/DpiScaler.cs` + `Services/DpiMath.cs` (escala el diseño a 96 DPI por el DPI del monitor; a 100 % no hace nada). Lo que se arma en tiempo de ejecución debe usar `DpiScaler.Px(this, valor)`.
- Consumo: caché de fuentes en `Theme` (las fuentes de `Theme.UiFont/TitleFont/PlainFont` son COMPARTIDAS: no hacerles Dispose), `Services/MemoryTrimmer.cs`, `ConcurrentGarbageCollection=false`, GIF de Flash lazy.
- Java: `JavaArgsBuilder.Build(ram, flavor, optimized, cores, totalRam)` con perfil liviano (`IsWeakMachine`) y `IgnoreUnrecognizedVMOptions`.
- Idioma de Windows: `Services/SystemLanguage.cs` (InvariantGlobalization hace que CurrentUICulture sea invariante).
- Los desplegables/listas/cajas de texto pierden el tema visual con `SetWindowTheme("","")` al crearse el handle (`Theme.DisableVisualStyleGlow`). NO aplicarlo a CheckBox: revienta al dibujar el cuadradito.
- Vault: arrastrar hacia afuera (copia). Descargas: ya eran paralelas; ahora el cliente va junto con las librerías y los assets usan 16.
- Pendientes ideas: botón "configuración mínima" (options.txt) para PCs flojas, firma del instalador (reintentar SignPath cuando el proyecto tenga más relevancia, o certificado de pago).

## 1.4.0 — terminada (compilada y probada por el usuario)
- Estructura: `Velin.Core/` (net8.0: `Models/` y `Services/`, namespaces `Velin.Models` y `Velin.Services` sin cambios), `Velin/` (net8.0-windows: `Forms/`, `UI/`, `Platform/` con SoundManager, MemoryTrimmer y SystemLanguage, que siguen en el namespace `Velin.Services`),
  `tests/ServiceTests` (referencia al núcleo como proyecto; `InternalsVisibleTo` para `Velin` y `ServiceTests`). `Velin.sln` incluye los tres.
- Costuras: `SecretProtector.Current` (DPAPI por defecto, `ISecretProtector`), `SystemInfo.GetMemory()` devuelve null fuera de Windows, `ShortcutService.Create` sólo Windows. `AppInfo.Version` usa el ensamblado de entrada (Velin.exe).
- Prueba nueva que exige que `Velin.Core` no referencie WinForms, System.Drawing ni NAudio.
- Al subirlo al repo hay que BORRAR `Velin/Models` y `Velin/Services` viejos (robocopy /E no borra): ver docs/COMPILAR.md.
- **Extras de la 1.4.0:**
  - Sonido: solo click (`Platform/SoundManager.cs`, mezclador de NAudio, click en memoria, hasta 16 superpuestos, dispositivo abierto solo si el click está activado). Se borraron música y splash sonoro.
  - `AppSettings`: `UiFont`, `UseWindowsFileManager`, `UiStyle` ("new" por defecto / "legacy"). `Velin.Core/Services/FontChoices.cs` (lista segura + `Normalize`) y `UiStyles`.
  - `UI/Theme.cs`: `FontOverride` (prioridad: fuente CJK del idioma > fuente elegida > sistema; con fuente elegida no se usa la medieval; las claves de caché llevan `ovr:`). `Program` lo fija antes de crear ventanas.
  - `UI/Icons.cs`: `IconKind` + `Icons.Draw` (íconos vectoriales por código) e `IconButton` (lo pinta `Theme.ButtonPaintGradient`).
  - `MainForm`: dos disposiciones (`BuildNewLayout` / `BuildLegacyLayout`) que comparten manejadores; botón "Más" eliminado (el menú `_menu` sirve para clic derecho y engranaje); doble clic = Jugar; `ShowNewMenu` (+) y `CreateFromModpack`. Aplicar idioma/fuente/estilo: `SettingsForm` pregunta "¿Reiniciar ahora?" y `MainForm.RestartVelin` reabre el exe sin argumentos.
  - `VaultForm.Open(owner, dir, title)` decide entre el gestor propio y el Explorador (`UseWindowsFileManager`); Vault con renombrar, atajos, resumen de selección y confirmación de borrado.
  - Claves nuevas en los 13 idiomas: `lbl_font`, `font_default`, `lbl_ui_style`, `chk_windows_file_manager`, `new_from_modpack`, `vault_selection`, `vault_confirm_delete_one/many`, `tip_instance_options`, `settings_restart_ask`, `btn_pick_version`, `pick_version_title/hint/none`, `mod_pinned`, `installed_filter_hint`, `sort_mods_az/recent/oldest/enabled/disabled`. `settings_saved` ahora dice solo "Guardado." y `btn_content` pasó a "Contenido" en todos los idiomas. Solo en español, "Configuración" → "Ajustes" (`btn_settings`, `settings_title` y los textos que la nombran). Validador de idiomas: ver sección 8 del traspaso (se recrea en Python).
  - **Fuente "Medieval":** `FontChoices.Medieval` es un valor especial de `UiFont` (no una fuente del sistema): fuerza la fuente medieval de Velin aunque el tema no la use (`Theme.UseMedieval`); el combo la ofrece si existe `Assets/MedievalSharp.ttf`.
  - Decisión: el estilo "legacy" y el "new" son independientes de los temas de color. Tema "Future" (marrones oscuros/negros, transparencia) queda para después; los temas que cambian toda la disposición se diseñarían en el port a Rust.
  - **Versión final de la 1.4.0:** "Elegir versión..." en `ModBrowserForm` (+ `VersionPickerForm`; `ModManager.InstallModWithDependenciesAsync(..., chosenVersion)` instala esa versión y marca `InstalledMod.Pinned`; `CheckUpdatesAsync` salta los fijados). Buscador y orden de mods instalados (`Velin.Core/Services/ModListView.cs`, `AppSettings.ModsSort`). Botones Mods / Modpacks propios en el estilo New (`InstanceContentForm(instance, withModsAndModpacks)` los oculta ahí). Íconos `Folder` y `Head` en `UI/Icons.cs`. En español "Configuración" → "Ajustes" y `btn_content` → "Contenido" en los 13 idiomas. Claves nuevas: `btn_pick_version`, `pick_version_title/hint/none`, `mod_pinned`, `installed_filter_hint`, `sort_mods_*`.
- Pendiente sin fecha: tema de color **"Future"** (marrones oscuros y negros, transparencia/acrílico con fallback, "para usuarios a los que no les gusta lo simple"); los temas que cambian toda la disposición se harían en el port a Rust.
- **Rust (2.0), tanda 1 hecha, SIN compilar (primera compilación en Actions):** carpeta `rust/` (workspace con `velin-core` y `proto-slint`),
  workflow `.github/workflows/rust.yml` (cargo check → cargo test → prototipo Slint como artefacto para medir RAM y tamaño). Detalle y checklist en `rust/README.md`.
  Decisiones: Rust vive en `rust/` del mismo repo; la 1.x en C# sigue en paralelo; se compila solo en Actions (la netbook del usuario no alcanza); dependencias mínimas (`serde`, `serde_json`);
  los archivos de `data\` y los JSON de idiomas/temas son los mismos que los de C# (PascalCase; el loader de la instancia es un número).
- **Interfaz propia (decisión del usuario, 29-nov-2026):** quiere una interfaz propia (no Slint: por licencia y porque sea suya), fácil de portear a Linux; si los idiomas no latinos complican, se sacan (alcanza con español e inglés). Hecho: `rust/velin-ui` (Canvas sobre `&mut [u32]`, colores, formas con bordes suaves, texto con `fontdue`, Button y ListView) y `rust/proto-propio` (winit + softbuffer, pantalla principal probable sin ventana). Slint (`proto-slint`) queda de plan B: midió ~1,3 MB en reposo / ~7,5 MB activo y `.exe` de 7,1 MB. Workflow `rust.yml` suma un job de Linux (portabilidad). Primeras medidas de `proto-propio`: `.exe` 605 KB (Slint: 7,1 MB); memoria 0,1 a 2 MB recortada por Windows, un pico de ~25 MB al abrir; el CPU subía al scrollear la lista (se redibujaba toda la ventana con cuentas de distancia en cada píxel). Con el arreglo: CPU máx. 15 % scrolleando fuerte y 0 % en reposo. El pico de memoria al abrir (~25 MB) venía de cargar Segoe UI (`fontdue` procesa todas las letras de la fuente): sin ella bajó a ~5 MB (mínimo 0,2 MB). Solución definitiva: `rust/assets/OpenSans-Latin.ttf` (Open Sans recortada a latino + cirílico, 45 KB, licencia OFL en `OFL-OpenSans.txt`) como fuente "normal" en vez de una del sistema; además se recorta la memoria tras 2 s de reposo (`SetProcessWorkingSetSize`). Arreglo de CPU: interior de las formas rellenado de corrido, recortes anidados, letras fuera del recorte salteadas y dibujo parcial (daño acumulado en `MainScreen`, `buffer.age() == 1` en softbuffer); una prueba compara el dibujo parcial contra el completo píxel por píxel.
- **Entrada de texto en la interfaz propia (29-nov-2026, sin compilar):** `velin-ui` suma `input` (Key, Modifiers, trait Clipboard), `editor` (TextEditor sobre caracteres), `textbox`, `controls` (Checkbox, Dropdown con lista que hace scroll), `form` (foco, Tab, lista abierta que captura clics, doble clic por reloj inyectado, parpadeo, daño acumulado) y `Canvas::stroke_line`. `proto-propio` suma `settings_screen` (Ajustes General, round trip de `settings.json`) y en `main.rs` la traducción de teclas de winit (AltGr = Ctrl+Alt no es atajo), IME (`Ime::Commit`), cursor "I" sobre cajas y portapapeles con `arboard` (dependencia nueva, abierto de forma perezosa). Pruebas: editor, caja, casilla, desplegable, formulario (incluida la de dibujo parcial == completo) y Ajustes. Idiomas no latinos: se dejan para después (con español e inglés alcanza).
- **Núcleo en Rust, tanda 5 (1-dic-2026, sin compilar):** `velin-core` suma `cancel` (CancelToken), `parallel` (run_parallel con hilos, sin async), `platform` (Os/Arch, reglas de Mojang, rutas de maven), `version_compare`, `loader_versions` (Fabric, Quilt, Forge, NeoForge con su esquema viejo de 1.20.1), `zip_util` (extracción segura contra `..`), `java_manager` (Temurin por Adoptium; solo Windows por ahora) y `minecraft_downloader` (manifest + JSON de versión con caché, `ResolvedProfile`, combinar Fabric/Forge con vainilla, instalador de Forge/NeoForge con Java 21 cancelable, librerías y nativos, assets en 16 hilos, avisos al final en vez de errores silenciosos). `file_downloader` ahora cancela. Dependencia nueva: `zip` (solo deflate). Pruebas con un servidor local con rutas (`test_util::start_router`). Falta: lanzar el juego (`GameLauncher`, `JavaArgsBuilder`), scanner de Java del sistema, modpacks y el resto de `ModManager`.
- Qué sigue: **2.0 = port a Rust con interfaz propia muy optimizada** (decisión del usuario; el usuario habló de 1.5.0 pero quedó en llamarla 2.0 por ser reescritura, con la 1.x en C# en paralelo). Antes: prototipo chico para medir RAM / tamaño / tiempo de compilación en su PC. Ideas descartadas por el usuario por ahora: soporte de Bedrock, "jugar con amigos" propio (Mojang lo agrega nativo en 26.2), pruebas con snapshots 26.x.

## Datos técnicos útiles
- Mojang skins: GET `https://api.minecraftservices.com/minecraft/profile`, POST `.../minecraft/profile/skins` (multipart variant+file), DELETE `.../skins/active`; públicas por UUID en sessionserver (cache 30 min en `data\cache\skins`).
- Modrinth: `/v2/search` (index, offset, total_hits), `/v2/project/{id}` (raw_icon_url, gallery.raw_url), `/v2/tag/category`. CurseForge: `/v1/mods/search` (sortField 2 popularidad, 3 actualizado, 6 descargas, 11 lanzamiento; index+pageSize ≤ 10000), `/v1/categories`.
- Offline + skins: se copia a `<instancia>\minecraft\CustomSkinLoader\LocalSkin\skins\<usuario>.png` (el mod hay que instalarlo aparte).
- WebP/SVG: GDI+ no los decodifica; `ImageCache` prueba la URL alternativa y luego muestra letra/nada.
