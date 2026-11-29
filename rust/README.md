# Velin 2.0 (Rust)

Reescritura de Velin en Rust con una interfaz propia y muy liviana. **Vive al lado de la versión 1.x en C#**, que sigue intacta:
comparte con ella los idiomas (`Velin/Assets/Lang`), los temas (`Velin/Assets/Themes`) y el formato de los archivos de `data\`
(`settings.json`, `instance.json`, `accounts.json`), así que los datos de un usuario sirven en las dos versiones.

No hace falta compilar nada en la PC: todo se compila y se prueba en GitHub Actions (`.github/workflows/rust.yml`).

## Qué hay

| Carpeta | Qué es |
|---|---|
| `velin-core/` | El núcleo sin pantallas (equivalente a `Velin.Core` en C#). Modelos, ajustes, idiomas, temas, instancias. |
| `proto-slint/` | Prototipo de la ventana principal con **Slint** (renderizador por software), para medir RAM y tamaño antes de elegir el toolkit. |

El núcleo tiene pocas dependencias a propósito (`serde`, `serde_json`, `ureq` para la red y `sha1`): menos tiempo de compilación y un ejecutable más chico.

## Cómo se trabaja

1. Se hace push. Si cambió algo de `rust/` (o los idiomas y temas compartidos), corre el workflow **Rust**:
   `cargo check` (falla rápido, con errores cortos) → `cargo test` del núcleo → compila el prototipo.
2. Si algo falla, se pega el error de la pestaña **Actions** en el chat y se corrige.
3. También se puede correr a mano: pestaña **Actions → Rust → Run workflow**.

## Medir el prototipo

1. Abrí la corrida terminada del workflow **Rust** en Actions y bajá el artefacto **proto-slint** (un zip).
2. Descomprimilo y abrí `proto-slint.exe` (la carpeta `Assets` tiene que quedar al lado).
3. Anotá, en el **Administrador de tareas → Detalles** (columna *Memoria (conjunto de trabajo privado)*), la memoria con la ventana abierta y en reposo.
4. El tamaño del `.exe` figura en el resumen de la corrida (*proto-slint.exe: N KB*).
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
- [ ] Interfaz completa con el toolkit elegido
