# RustDock

[Español](#español) · [English](#english)

## Español

**RustDock** es un dock ligero desarrollado en **Rust** con **GTK 3**, diseñado para ofrecer acceso rápido a aplicaciones y carpetas, barras secundarias, ocultación automática animada, zoom al pasar el cursor y personalización visual.

### Idioma de la aplicación

* **Disponibilidad actual:** por el momento, la interfaz de **RustDock** está disponible únicamente en **español**.
* **Futuros idiomas:** si los usuarios están interesados, más adelante se podrán agregar más idiomas.

### Estado de distribución y compatibilidad

* **Distribución actual:** por ahora, la distribución oficial y principal de **RustDock** es **exclusivamente para Linux**.

* **Linux Mint Cinnamon (probado y funcional):** el funcionamiento general, el posicionamiento, los menús y las interacciones han sido probados en **Linux Mint Cinnamon**.

* **Linux KDE Plasma (en desarrollo de compatibilidad):** **RustDock** se ejecuta en **KDE Plasma**, pero aún requiere continuar desarrollando y puliendo la compatibilidad con su entorno gráfico y gestor de ventanas (comportamiento de ventanas flotantes, posicionamiento/centrado y acciones del menú).

* **Windows (requiere DLLs de GTK/GLib):** para ejecutar **RustDock** en **Windows** se requieren las librerías dinámicas (`.dll`) correspondientes de GTK 3, GLib/GObject/GIO, GDK-Pixbuf, Cairo y Pango disponibles junto al ejecutable o en el `PATH` del sistema; por el momento no se distribuye un paquete binario listo para Windows ni descarga automática de dependencias.

### Capturas de pantalla

![Captura de RustDock](screenshots/1.png)

### Características principales

* **Dock principal y barra secundaria:** organiza aplicaciones y carpetas en el dock principal y crea o elimina una barra secundaria configurable en posición.

* **Animaciones y personalización:** incluye ocultación automática con transición deslizante, efecto de zoom en íconos al pasar el cursor, opacidad configurable, tamaño de íconos, etiquetas opcionales, insignias de color y contador de elementos en carpetas.

* **Gestión ágil de elementos:** permite agregar aplicaciones o carpetas (desde diálogo o arrastrando y soltando), reordenar íconos mediante *drag and drop*, renombrar, personalizar carpetas, ver contenido rápido y quitar elementos desde el menú contextual.

### Descarga, compilación y uso
- **Descarga (Releases):** [Descargar v0.2.1 desde GitHub Releases](https://github.com/pablootero-cl/RostDock/releases)

### Requisitos y compilación en Linux

* **Sistema operativo:** Linux (probado en **Linux Mint Cinnamon**; en progreso en **KDE Plasma**).

* **Dependencias:** toolchain de Rust (`cargo` y `rustc`), `pkg-config` y librerías de desarrollo de **GTK 3** instaladas en el sistema.

* **Compilación y ejecución:**

```
cargo build --release
./target/release/rustdock

```

## English

**RustDock** is a lightweight dock built in **Rust** with **GTK 3**, designed for quick access to applications and folders, secondary bars, smooth auto-hide animations, hover zoom, and visual customization.

### Application Language

* **Current Availability:** for now, **RustDock**'s interface is available in **Spanish** only.
* **Future Languages:** if users show interest, additional languages can be added in the future.

### Distribution Status & Compatibility

* **Current Distribution:** for now, **RustDock** is distributed **for Linux only**.

* **Linux Mint Cinnamon (Tested & Working):** core behavior, positioning, menus, and interactions have been tested on **Linux Mint Cinnamon**.

* **Linux KDE Plasma (Compatibility in Progress):** **RustDock** launches on **KDE Plasma**, but compatibility with its desktop environment and window manager still needs ongoing development (window placement/centering, floating behavior, and menu actions).

* **Windows (Requires GTK/GLib DLLs):** running **RustDock** on **Windows** requires the corresponding GTK 3, GLib/GObject/GIO, GDK-Pixbuf, Cairo, and Pango `.dll` runtime libraries available alongside the executable or in `PATH`; there is currently no official Windows binary distribution or automatic dependency downloader.

### Screenshots

![RustDock Screenshot](screenshots/1.png)

### Core Features

* **Primary Dock & Secondary Bar:** organize apps and folders in the main dock and create or remove a secondary bar with configurable placement.

* **Animations & Customization:** includes animated auto-hide, icon hover zoom, configurable opacity, icon sizing, optional item labels, color badges, and folder entry counts.

* **Item Management:** add applications or folders (via picker or drag-and-drop), reorder items via drag-and-drop, rename items, customize folders, browse quick folder contents, and remove entries from the context menu.

### Descarga, compilación y uso
- **Descarga (Releases):** [Descargar v0.2.1 desde GitHub Releases](https://github.com/pablootero-cl/RostDock/releases)

### Requirements & Building on Linux

* **Operating System:** Linux (tested on **Linux Mint Cinnamon**; ongoing work on **KDE Plasma**).

* **Dependencies:** Rust toolchain (`cargo` and `rustc`), `pkg-config`, and system **GTK 3** development libraries.

* **Build and Run:**

```
cargo build --release
./target/release/rustdock

```
