# Velin 2.0 (Rust)

Reescritura de Velin en Rust con una interfaz propia y muy liviana. **Vive al lado de la versión 1.x en C#**, que sigue intacta:
comparte con ella los idiomas (`Velin/Assets/Lang`), los temas (`Velin/Assets/Themes`) y el formato de los archivos de `data\`
(`settings.json`, `instance.json`, `accounts.json`), así que los datos de un usuario sirven en las dos versiones.

No hace falta compilar nada en la PC: todo se compila y se prueba en GitHub Actions (`.github/workflows/rust.yml`).

## Qué hay

| Carpeta | Qué es |
|---|---|
| `velin-core/` | El núcleo sin pantallas (equivalente a `Velin.Core` en C#). Modelos, ajustes, idiomas, temas, instancias. |
| `velin-ui/` | La **interfaz propia** de Velin: colores, formas (bordes redondeados, degradados), texto (`fontdue`) y widgets (botón, lista). No sabe nada del sistema operativo: dibuja sobre un búfer de píxeles y recibe eventos ya traducidos. |
| `proto-propio/` | Prototipo con la interfaz propia: ventana con `winit` y píxeles por software con `softbuffer` (sin GPU), el portapapeles con `arboard` y dos pantallas (principal y Ajustes). Las pantallas son una biblioteca que se prueba sin abrir ventanas. |
| `assets/` | Archivos que solo usa la versión en Rust: `OpenSans-Latin.ttf` (la fuente "normal", recortada a 45 KB) y su licencia. |
| `proto-slint/` | Prototipo con **Slint** (renderizador por software). Quedó como plan B y como punto de comparación (medido: ~1,3 a 7,5 MB de RAM, `.exe` de 7,1 MB). |

**Portabilidad a Linux:** `velin-core` y `velin-ui` no tienen nada de Windows (el workflow las prueba también en Ubuntu). Lo único que cambia entre sistemas es la capa de ventana (`winit` ya cubre Windows, X11 y Wayland) y cosas puntuales como dónde buscar una fuente del sistema o cómo cifrar los tokens.

Todo se dibuja por software en un solo búfer (el de la ventana), así que el consumo de memoria es el mínimo posible.

El núcleo tiene pocas dependencias a propósito (`serde`, `serde_json`, `ureq` para la red y `sha1`): menos tiempo de compilación y un ejecutable más chico.

## Cómo se trabaja

1. Se hace push. Si cambió algo de `rust/` (o los idiomas y temas compartidos), corre el workflow **Rust**:
   `cargo check` (falla rápido, con errores cortos) → `cargo test` del núcleo → compila el prototipo.
2. Si algo falla, se pega el error de la pestaña **Actions** en el chat y se corrige.
3. También se puede correr a mano: pestaña **Actions → Rust → Run workflow**.

## Medir los prototipos


1. Abrí la corrida terminada del workflow **Rust** en Actions y bajá los artefactos **proto-propio** y **proto-slint** (un zip cada uno).
2. Descomprimilos y abrí `proto-propio.exe` / `proto-slint.exe` (la carpeta `Assets` tiene que quedar al lado).
3. Anotá, en el **Administrador de tareas → Detalles**, la memoria con la ventana abierta y en reposo. Conviene mirar *Tamaño de confirmación* además del conjunto de trabajo privado: Windows recorta el segundo y cambia mucho.
4. El tamaño de cada `.exe` figura en el resumen de la corrida (*proto-propio.exe: N KB*).
5. Si ponés una carpeta `data\` al lado del `.exe` (por ejemplo la de tu Velin en C#), el prototipo lee `settings.json`, el tema, el idioma y las instancias reales.

## Estado del port

Núcleo (`velin-core`), lo que ya está:

- [x] Modelos: `AppSettings`, `Instance` (+ `ModLoader`), `Account`/`LaunchSession`, `ThemeDefinition`
- [x] Modelos de contenido: Mojang (`version_manifest`), Modrinth (+ `InstalledModsIndex`), CurseForge y `content` (proyectos, versiones, páginas, filtros)
- [x] Rutas (`Paths`), escritura atómica, `settings.json`
- [x] Idiomas (`LanguageCatalog` + `Localization`) y temas (`ThemeManager`)
- [x] `ArgsParser`, `DpiMath`, fuentes y estilo de interfaz, orden y filtro de mods (`ModListView`)
- [x] Lista de instancias (`InstanceManager.LoadAll`, nombres válidos y únicos)
- [x] Red: `HttpClient` (`ureq` + rustls, con el proxy de los ajustes) y descargas verificadas con reintentos (`FileDownloader`: SHA1, tamaño, `.part`)
- [x] `ModrinthApi` y `CurseForgeApi` (las URLs y la lectura de respuestas se prueban sin internet, con un servidor local de mentira)
- [x] Pruebas que revisan que los 13 idiomas reales tengan las mismas claves y marcadores

Lo que sigue (por tandas, cada una se verifica en Actions antes de pasar a la siguiente):

- [x] Descarga de Minecraft: versiones (con caché), cliente, librerías con reglas por sistema, nativos, assets en 16 hilos, todo verificado (SHA1 y tamaño), con reintentos y cancelación
- [x] Loaders: versiones de Fabric, Quilt, Forge y NeoForge (incluido el esquema viejo de 1.20.1); perfiles de Fabric y Quilt; instalador de Forge y NeoForge corrido con Java 21
- [x] Java: descarga de Temurin (Windows; Linux queda para cuando haya un descompresor de .tar.gz) y búsqueda del ejecutable
- [ ] Mods, modpacks, contenido (`ModManager`, `ContentSources`, `ModpackImporter`...)
- [x] Lanzamiento del juego (tanda 6): `system_info`, `java_info` (JavaScanner), `java_args_builder`, `launch_log`, `custom_jar` y `game_launcher` (`Launcher::prepare` / `launch`, `RunningGame`); cuenta offline por ahora
- [ ] Cuentas y login de Microsoft (cifrado de tokens: DPAPI en Windows)
- [x] Interfaz propia, base: `velin-ui` (colores, formas, texto, botón, lista con scroll) + prototipo `proto-propio`
- [x] Widgets de entrada en `velin-ui`: caja de texto (cursor, selección con teclado y mouse, doble clic, arrastrar, copiar / cortar / pegar, AltGr, solo dígitos, scroll horizontal), casilla, desplegable (con scroll, teclado y rueda) y un `Form` que maneja foco, Tab, listas abiertas y el parpadeo del cursor
- [x] Pantalla de Ajustes de prueba (`proto-propio`): idioma, tema, estilo, usuario, RAM, key de CurseForge y casillas; guarda el mismo `settings.json` que el C#
- [ ] Menús contextuales, diálogos, barra de progreso y las demás ventanas de Velin
- [ ] Idiomas con alfabetos no latinos (coreano, japonés, chino, ruso...): se pueden dejar para después o sacar si complican; con español e inglés alcanza

## velin-cli (arrancar Minecraft sin interfaz)

Ejecutable de consola para probar de punta a punta lo que ya hay en `velin-core`. Actions ya no lo compila ni lo prueba (el código queda en el repo). Usa la
carpeta `data/` de al lado del `.exe` o la de la variable `VELIN_BASE_DIR` (para compartir datos con Velin 1.x).

```
velin-cli ayuda
velin-cli cuenta-offline Notch          # o: velin-cli cuenta-microsoft
velin-cli crear Prueba 1.21.1           # o: crear Prueba 1.21.1 fabric
velin-cli jugar Prueba
velin-cli log Prueba
```

- [x] Cuentas: `account_manager`, `microsoft_auth` (código de dispositivo), `secret_protector` (DPAPI en Windows; en Linux falta el llavero)
- [ ] Login de Microsoft por navegador (PKCE), como en el C#

## Ventana principal (tanda 9)

`proto-propio` ahora es la ventana de Velin 2.0: sin bordes de Windows, con barra de título propia (ícono, minimizar, cerrar), degradé de
fondo, botones con íconos, lista de instancias reales (orden y grupo de `settings.json`), cuenta, barra de progreso, estado y Cancelar.
"Jugar" (o doble clic / Enter) prepara y arranca Minecraft en un hilo aparte, con el mismo núcleo que usa `velin-cli`.
Todavía sin pantalla: crear/borrar instancias, mods, modpacks, contenido, vault y cuentas (el estado lo dice).

## Slint

`proto-slint` se descartó (peso y licencia): ya no está en el workspace ni se compila en Actions.

## Estado al 16-dic-2026

La referencia completa está en `docs/HANDOFF.md` (sección "Velin 2.0 (Rust)"). Resumen:

- [x] Núcleo: instancias, descargas, Java, lanzamiento, cuentas offline y Microsoft, ajustes, temas, idiomas.
- [x] Interfaz propia: ventana principal (estilos New y Legacy), Ajustes de 7 secciones, Nueva instancia, Cuentas, confirmaciones; ventanas hijas no modales.
- [x] Núcleo del sonido de clic (`sound.rs`), renombrar y duplicar instancias (`instances.rs`), tema `future.json` base.
- [x] Menú del clic derecho (tanda 17, falta compilar).
- [x] Ajustes > Sonido (con sonidos guardados y sin silencios en las puntas).
- [x] Rediseño de Ajustes: barra nueva, buscador y grupo Avanzado (faltan la ayuda en pantalla y aplicar todo al instante).
- [ ] rediseño de Ajustes, animaciones, tema Future completo.
- [ ] Mods, Contenido, Modpacks, opciones de lanzamiento, copias de seguridad, importar, Vault, Información, actualizaciones, Java opcional, skins, Linux, instalador.
