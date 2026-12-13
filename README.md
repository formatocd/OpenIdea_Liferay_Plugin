# Liferay Plugin for OpenIDEA

Plugin nativo (WebAssembly Component / WASI Preview 2 + Rust SDK) para desarrollo con **Liferay DXP / Portal** en [OpenIDEA](https://github.com/l0ng-ai/openidea), inspirado en [Liferay IDE (Eclipse)](https://github.com/liferay/liferay-ide) y [Liferay IntelliJ Plugin](https://github.com/liferay/liferay-intellij-plugin).

## Funcionalidades incluidas

1. **Liferay Workspace y Gradle / Blade CLI**
   - Detección automática de `gradle.properties` (`liferay.workspace.product`, `liferay.workspace.home.dir`, `liferay.workspace.modules.dir`), Gradle Wrapper (`gradlew`) y módulos (`bnd.bnd`, `service.xml`).
   - Comandos y menús contextuales: `Init Bundle`, `Deploy`, `Watch (Hot Deploy)`, `Build Service` y asistente interactivo `Create Module (Blade CLI)`.
   - Integración con **Run Anything** (`blade ...` y `liferay ...`).
2. **Servidor Liferay (Tomcat / WildFly)**
   - Detección automática del bundle bajo `bundles/tomcat-*` o `bundles/wildfly-*`.
   - `ExecutionConfigurations` para **Start**, **Debug (JDWP)** y **Stop**, además de pestaña de logs en streaming (`Tail Server Logs`).
3. **Lenguaje `bnd.bnd` (`languages/bnd.toml`)**
   - Resaltado de sintaxis, vista de estructura (*Outline*) y plegado (*Folding*) de líneas con `\`.
   - Autocompletado, documentación *Hover*, inspecciones en vivo (cabeceras duplicadas, `Bundle-Version` inválido, `Fragment-Host` sin `bundle-version`, cabeceras faltantes) y *Quick Fixes*.
4. **Service Builder (`service.xml`) y XML de Liferay**
   - Inspecciones en vivo (`package-path` ausente, entidad sin clave primaria `primary="true"`, entidades/columnas duplicadas, `<finder-column>` hacia columna inexistente, tipos de columna no reconocidos).
   - Autocompletado de etiquetas, tipos de columna y nombres de columnas en `<finder-column>`.
   - Navegación bidireccional (*Go to Definition* y *Gutter Line Markers*) entre `<entity name="Foo">` en `service.xml` y `FooLocalServiceImpl.java` / `FooServiceImpl.java`.
5. **OSGi `.config` y `Language.properties`**
   - Lenguaje `osgi-config` para archivos Apache Felix `.config`: resaltado, *outline*, *hover* de prefijos de tipo (`B"`, `I"`, `L"`, `F"`, `D"`, `C"`, `S"`), autocompletado y diagnósticos.
   - `Language.properties` / `Language_*.properties`: diagnósticos de claves duplicadas y comillas simples sin escapar junto a `{0}` (`MessageFormat`), además de autocompletado, *hover* y *Go to Definition* desde Java (`LanguageUtil.get(...)`).
   - `gradle.properties`: *hover* y autocompletado para propiedades `liferay.workspace.*`.
6. **Tool Window `Liferay` + Plantillas y Snippets**
   - Panel lateral con árbol interactivo de Workspace, Servidor y Módulos.
   - Plantillas en *New File* (`bnd.bnd`, `service.xml`, `.config`, `Language.properties`, `portal-ext.properties`) y *Live Templates / Snippets* para `bnd`, `xml` y `java`.

## Compilación, pruebas e instalación en OpenIDEA (WSL)

Asegúrate de tener Rust con el target `wasm32-wasip2` y el CLI `openidea-plugin` instalado desde tu clon local de OpenIDEA:

```bash
# 1. Instalar el target WASM (una sola vez)
rustup target add wasm32-wasip2

# 2. Instalar el CLI openidea-plugin desde tu clon local (si aún no lo tienes)
cargo install --path ../openidea/crates/ide-host --bin openidea-plugin

# 3. Ejecutar las pruebas unitarias y de integración (MockHost)
cargo test

# 4. Compilar el componente WASM y validar el paquete completo
openidea-plugin build

# 5. Enlazar el plugin en OpenIDEA para probarlo en caliente
openidea-plugin link
```

Después, en OpenIDEA ve a **Settings › Plugins** y pulsa **Reload** (o instala el `.oiplugin` generado con `openidea-plugin pack`).

## Capabilities & Permissions

In accordance with OpenIDEA's plugin security model, this plugin requests the following capabilities:

| Capability | Required / Optional | Reason |
| --- | --- | --- |
| `project.read` | Required | Reads Liferay Workspace metadata (`gradle.properties`, `settings.gradle`, `pom.xml`), `bnd.bnd`, `service.xml`, `.config`, and `Language.properties` files. |
| `storage` | Required | Remembers the selected Liferay bundle path and workspace preferences. |
| `project.write` | Optional | Creates module configuration files and applies quick-fix edits when requested by the user. |
| `events` | Optional | Refreshes the Liferay Workspace tool window automatically when project files change or tasks finish. |
| `net:releases-cdn.liferay.com` | Optional | Fetches Liferay's official `releases.json` catalog to populate Liferay product versions in the New Project wizard and `gradle.properties` completion (falls back to built-in versions when denied or offline). |
| `process:blade` | Optional | Runs Blade CLI (`blade init`, `blade create`, `blade gw ...`) to create workspaces, scaffold modules, and run workspace tasks. |
| `process:gradle` | Optional | Runs Gradle tasks (`initBundle`, `deploy`, `watch`, `buildService`) when no Gradle wrapper is present. |
| `process:gradlew` | Optional | Runs the Liferay Workspace Gradle wrapper (`./gradlew`). |
| `process:catalina.sh` | Optional | Starts, debugs (JDWP), and stops the Liferay Tomcat bundle. |
| `process:standalone.sh` | Optional | Starts and debugs (JDWP) the Liferay WildFly bundle. |
| `process:tail` | Optional | Streams Liferay server log files into an OpenIDEA log tab. |

### Network use (`releases.json`)

- **When it happens:** When you open the **New Project › Liferay Workspace** wizard or run **Liferay: New Liferay Workspace…**.
- **Destination:** Read-only HTTPS `GET` to `https://releases-cdn.liferay.com/releases.json` (official Liferay releases catalog).
- **If denied or offline:** The plugin falls back cleanly in order to: (1) the locally cached catalog in plugin storage (if previously fetched), (2) `blade init -l` (when `process:blade` is granted), and (3) a built-in static list of Liferay product versions.

### Debugger binding (JDWP)

- **Default (loopback only):** Both the generated **Liferay Tomcat: Debug** run configuration and the **Liferay: Debug Server (JDWP)** command bind `JPDA_ADDRESS` to `127.0.0.1:<debugPort>` (default `127.0.0.1:8000`), so only local clients on your machine can attach.
- **Remote debugging (opt-in):** To listen on all interfaces (`*:<debugPort>`), explicitly enable **Settings › Plugins › Liferay › Allow remote JDWP debugger connections** (`debugAllowRemote = true`). Only enable this on trusted networks.

