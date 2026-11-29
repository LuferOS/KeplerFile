<div align="center">

# KeplerFile

**Organizador automático de carpetas open source para Windows 10 y 11, construido en Rust y Tauri v2.**

Diseño Fluent Design, cero pérdida de datos, consumo mínimo en reposo y organización inteligente local o asistida por IA.

[![Última versión](https://img.shields.io/github/v/release/LuferOS/KeplerFile?style=flat-square&color=2563eb&label=Versi%C3%B3n)](https://github.com/LuferOS/KeplerFile/releases/latest)
[![Release CI](https://img.shields.io/github/actions/workflow/status/LuferOS/KeplerFile/release.yml?style=flat-square&label=Release%20CI)](https://github.com/LuferOS/KeplerFile/actions/workflows/release.yml)
[![Plataforma](https://img.shields.io/badge/Plataforma-Windows%2010%20%7C%2011-0078D6?style=flat-square&logo=windows&logoColor=white)](#instalaci%C3%B3n)
[![Rust](https://img.shields.io/badge/Rust-Workspace-DEA584?style=flat-square&logo=rust&logoColor=black)](#arquitectura-del-workspace)
[![Tauri v2](https://img.shields.io/badge/Tauri-v2-24C8DB?style=flat-square&logo=tauri&logoColor=black)](#arquitectura-del-workspace)
[![Licencia](https://img.shields.io/github/license/LuferOS/KeplerFile?style=flat-square&color=16a34a)](#licencia)

[Descargar instalador](https://github.com/LuferOS/KeplerFile/releases/latest) · [Reportar un error](https://github.com/LuferOS/KeplerFile/issues) · [Arquitectura](#arquitectura-del-workspace) · [Desarrollo](#desarrollo-y-compilaci%C3%B3n)

</div>

---

## Qué resuelve KeplerFile

**KeplerFile** vigila las carpetas que elijas en Windows (como `Descargas`, `Escritorio` o carpetas de trabajo) y ordena tus archivos automáticamente mediante reglas deterministas, clasificación local por contenido o Modo IA (BYOK).

A diferencia de las utilidades construidas sobre Electron que consumen cientos de megabytes en segundo plano, **KeplerFile destruye completamente la ventana WebView2 al cerrarla**, manteniendo activo únicamente el motor nativo en Rust dentro de la bandeja del sistema con un consumo típico de **5 a 10 MB de RAM** y arranque silencioso opcional (`--background`).

---

## Modos de organización

Cada carpeta vigilada puede heredar la estrategia global o definir su propio modo local:

| Modo | Cómo funciona | Uso ideal |
|---|---|---|
| **Reglas manuales** | Condiciones `AND` / `OR` por extensión, texto, glob, regex, tamaño y antigüedad; acciones de Mover, Copiar, Renombrar con plantillas (`{year}`, `{month}`, `{day}`, `{name}`, `{ext}`) y Enviar a Papelera. | Flujos exactos y repetitivos con prioridad ordenada. |
| **Por categorías** | Clasifica automáticamente en categorías editables (Documentos, Finanzas, Estudio, Legal, Imágenes, Video, Audio, Comprimidos, Instaladores, Código) combinando extensión, nombre y contenido interno. | Limpiar `Descargas` sin crear decenas de reglas. |
| **Por fechas** | Organiza en subcarpetas por fecha de modificación o creación (`YYYY`, `YYYY-MM`, `YYYY/MM`, `YYYY/MM/DD`). | Archivos históricos, fotos y respaldos periódicos. |
| **Agrupación por tema (Local)** | Lee el interior de `.txt`, `.md`, `.csv`, `.json`, `.xml`, `.log`, `.docx` y `.pdf` en Rust puro (sin IA ni nube), filtra stopwords (ES/EN) mediante TF-IDF y crea una carpeta de tema únicamente cuando al menos `N` archivos coinciden. | Agrupar documentos dispersos de un mismo proyecto o factura. |
| **Modo IA (BYOK)** | Soporta **Gemini**, **OpenAI** y endpoints compatibles (**Ollama**, OpenRouter, Groq) en **1 etapa** (rápido y económico) o **2 IAs encadenadas** (IA Analista + IA Organizadora) con instrucciones en lenguaje natural. | Lotes complejos que requieren criterio semántico avanzado. |
| **Combinado** | Ejecuta reglas manuales primero y delega lo restante a Categorías, Fechas, Temas o Modo IA. | Control total en archivos clave + orden automático en el resto. |

---

## Seguridad, privacidad y garantías técnicas

KeplerFile está diseñado bajo la premisa de **cero pérdida de datos**:

- **Prohibido el borrado permanente:** Ninguna regla ni respuesta de IA puede eliminar archivos permanentemente; la acción Eliminar envía exclusivamente a la Papelera de Reciclaje de Windows (`trash`).
- **Simulador previo (Dry-Run):** Previsualiza cada movimiento `Antes (Origen) → Después (Destino)`, el motivo exacto y los archivos omitidos antes de tocar un solo byte en disco.
- **Historial transaccional y Deshacer en SQLite (`WAL`):** Registra origen exacto, destino exacto, tamaño, regla/estrategia y lote (`batch_id`), permitiendo revertir movimientos individuales o lotes completos con validación previa, copiar rutas y revelar el archivo en el Explorador de Windows.
- **Protección contra archivos en uso o incompletos:** Ignora descargas activas (`.crdownload`, `.part`, `.tmp`, `.opdownload`, `.download`) y verifica bloqueos en Windows con `OpenOptionsExt::share_mode(0)` en solo lectura con reencolado y backoff exponencial.
- **Barreras de sistema y anti-bucles:** Bloquea rutas críticas (`Windows`, `Program Files`, `AppData`, `ProgramData`, `$Recycle.Bin`, raíces de unidad), ignora symlinks/reparse points, detecta ciclos entre reglas por DFS, impide anidación infinita en modo recursivo, renombra colisiones (`archivo (1).ext`) y realiza respaldo atómico seguro al mover entre particiones distintas.
- **Exclusiones granulares:** Permite excluir archivos exactos, subcarpetas completas y patrones glob a nivel global o por carpeta vigilada; ningún archivo excluido es movido ni leído por el motor o la IA.
- **Claves API fuera de archivos planos:** Las API keys del Modo IA se almacenan exclusivamente en el **Administrador de credenciales de Windows** (`keyring`) y jamás se guardan en `rules.json` ni en `history.db`.
- **Calidad estricta en Rust:** `#![deny(clippy::unwrap_used)]`, `#![deny(clippy::expect_used)]` y supresión de eco del watcher (`EchoSuppressor`).

---

## Instalación y actualizaciones

1. Descarga el instalador `KeplerFile_<version>_x64-setup.exe` desde [GitHub Releases](https://github.com/LuferOS/KeplerFile/releases/latest).
2. Ejecuta el instalador (modo usuario actual `currentUser`, sin requerir permisos de administrador ni Servicios de Windows).
3. Al cerrarse la ventana, KeplerFile permanece activo en la bandeja del sistema. Desde el menú contextual puedes abrir el panel, pausar/reanudar la vigilancia, lanzar una simulación rápida o salir cerrando limpiamente el watcher y SQLite.

### Actualizaciones firmadas y desinstalación limpia
- **Actualizador integrado:** Consulta `latest.json` en GitHub Releases con verificación criptográfica **Ed25519**, permite actualizar in-place sin duplicar programas en Windows, posponer o ignorar una versión específica.
- **Desinstalador nativo (NSIS):** Al desinstalar desde Windows, detiene instancias activas de `KeplerFile.exe` y pregunta de forma interactiva si deseas conservar o eliminar tu configuración e historial en `%APPDATA%\KeplerFile` (durante actualizaciones silenciosas siempre conserva tus datos).

---

## Rutas de datos locales

| Recurso | Ubicación | Descripción |
|---|---|---|
| Configuración y reglas | `%APPDATA%\KeplerFile\rules.json` | Esquema v3 con migración automática desde v1/v2 e importación/exportación JSON. |
| Historial transaccional | `%APPDATA%\KeplerFile\history.db` | Base SQLite embebida (`WAL`, migración v1 → v2) para auditoría y Deshacer. |
| Credenciales de IA | Administrador de credenciales de Windows | Servicio `KeplerFile` (`ai_primary_api_key`, `ai_secondary_api_key`). |

---

## Arquitectura del Workspace

```text
keplerfile/
├── .github/workflows/
│   └── release.yml
├── crates/
│   ├── core/
│   └── engine/
└── apps/
    ├── cli/
    └── desktop/
        ├── src/
        └── src-tauri/
            ├── capabilities/
            ├── icons/
            ├── nsis/hooks.nsh
            └── src/
```

| Paquete | Binario / Tipo | Responsabilidad |
|---|---|---|
| `keplerfile-core` | Librería Rust pura | Modelos v3, reglas `AND`/`OR`, plantillas `OsString`, barreras de seguridad UTF-16, exclusiones, detector de ciclos, clasificación inteligente, sanitización de planes IA y planificador Dry-Run (cero I/O). |
| `keplerfile-engine` | Librería Rust Windows | Watcher (`notify-debouncer-full` + `tokio`), detección `share_mode(0)`, movimiento atómico/cross-volume, Papelera (`trash`), extractor de contenido (`.txt`/`.docx`/`.pdf`), cliente IA, credenciales Windows y SQLite WAL. |
| `keplerfile-desktop` | `KeplerFile.exe` | App Tauri v2 (`org.keplerfile.desktop`), instancia única, bandeja del sistema, destrucción real del WebView, autostart `--background`, actualizador firmado e interfaz Fluent Design (React + TypeScript + Tailwind CSS v4). |
| `keplerfile-cli` | `keplerfile-cli.exe` | Herramienta de consola (`clap`) para validar configuración, ejecutar simulaciones Dry-Run, pasadas únicas, consultar historial y deshacer operaciones. |

---

## Uso de la CLI

```powershell
keplerfile-cli validate
keplerfile-cli dry-run
keplerfile-cli dry-run --json
keplerfile-cli run-once
keplerfile-cli history --limit 20
keplerfile-cli undo --entry 12
keplerfile-cli undo --batch <BATCH_ID>
```

---

## Desarrollo y compilación

### Requisitos previos (Windows 10/11 x64)
- **Rust** (toolchain MSVC estable con `rustfmt` y `clippy`)
- **Node.js 20+** y `npm`
- **Microsoft C++ Build Tools** y **WebView2 Runtime** (incluido en Windows 11)

### Ejecutar en desarrollo

```powershell
git clone [https://github.com/LuferOS/KeplerFile.git](https://github.com/LuferOS/KeplerFile.git)
cd KeplerFile
npm --prefix apps/desktop ci
npm --prefix apps/desktop run tauri dev
```

Para probar el arranque silencioso directo a bandeja sin ventana inicial:

```powershell
.\target\debug\KeplerFile.exe --background
```

### Pruebas y verificaciones de calidad

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm --prefix apps/desktop run build
```

### Compilar release e instalador firmado (NSIS)

Si cuentas con la clave privada local de firma Tauri:

```powershell
$env:TAURI_SIGNING_PRIVATE_KEY = Get-Content -Raw "$env:USERPROFILE\.tauri\keplerfile.key"
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = "TU_CONTRASEÑA"
npm --prefix apps/desktop run tauri build -- --bundles nsis
```

Para publicar un release oficial mediante GitHub Actions (`.github/workflows/release.yml`), asegúrate de tener configurados los secretos `TAURI_SIGNING_PRIVATE_KEY` y `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` en el repositorio y publica una etiqueta versionada:

```powershell
git tag v1.2.0
git push origin v1.2.0
```

---

## Contribución

Se utiliza **GitHub Flow**:

1. Crea una rama corta desde `main` (`feat/nombre-cambio` o `fix/nombre-arreglo`).
2. Verifica que `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test --workspace` y `npm --prefix apps/desktop run build` pasen sin advertencias.
3. Abre un Pull Request claro describiendo el alcance y las pruebas realizadas.

---

## Licencia

Distribuido bajo licencia **MIT**. Consulta el archivo [`LICENSE`](LICENSE) para más detalles.

---

## Créditos

Desarrollado por **Luis Fernando Guzmán Niño** ([`@LuferOS`](https://github.com/LuferOS)) y testeado y mejorado por Calvera Reina ([`@maxifuts`](https://github.com/maxifuts)) .

- Repositorio oficial: [github.com/LuferOS/KeplerFile](https://github.com/LuferOS/KeplerFile)
- Reporte de bugs y sugerencias: [GitHub Issues](https://github.com/LuferOS/KeplerFile/issues)

patreon: https://www.patreon.com/LUFEROSDEV/posts/invitame-un-cafe-176720495?utm_medium=clipboard_copy&utm_source=copyLink&utm_campaign=postshare_creator&utm_content=join_link
