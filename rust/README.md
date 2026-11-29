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
| `proto-propio/` | Prototipo de la ventana principal con la interfaz propia: ventana con `winit` y píxeles por software con `softbuffer` (sin GPU). Su pantalla es una biblioteca que se prueba sin abrir ventanas. |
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

`proto-propio.exe --sin-fuente-sistema` arranca sin cargar la fuente del sistema (Segoe UI): sirve para ver cuánto del pico de memoria del arranque viene de ahí.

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

- [ ] Descarga de Minecraft (versiones, librerías, assets), loaders (Fabric, Quilt, Forge, NeoForge) y Java
- [ ] Mods, modpacks, contenido (`ModManager`, `ContentSources`, `ModpackImporter`...)
- [ ] Lanzamiento del juego (`GameLauncher`, argumentos de JVM)
- [ ] Cuentas y login de Microsoft (cifrado de tokens: DPAPI en Windows)
- [x] Interfaz propia, base: `velin-ui` (colores, formas, texto, botón, lista con scroll) + prototipo `proto-propio`
- [ ] Más widgets (caja de texto con edición, desplegable, casilla, menús, diálogos) y las ventanas de Velin
- [ ] Idiomas con alfabetos no latinos (coreano, japonés, chino, ruso...): se pueden dejar para después o sacar si complican; con español e inglés alcanza
