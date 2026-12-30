# Desarrollo

Con Python 3.11 o superior, las dependencias de Foto a STL y los paquetes de Rust y de la interfaz ya instalados, `python dev/verify.py` comprueba la versión, ejecuta las pruebas de Rust y Python, Clippy y la compilación y pruebas de interfaz. Usa una carpeta temporal aislada. Para los binarios históricos de Fragua en Windows, `python dev/verify.py --hashes` imprime las huellas SHA-256 de la copia portátil, el comando y el instalador de la versión del proyecto.

Para medir el tamaño del historial enviado, ejecuta `cargo test -p fragua-core --lib chat_payload_size -- --nocapture`. Para comprobar la recuperación del contexto, usa `cargo test -p fragua-core --test flow sends_full_history`.

Necesitas Rust 1.95 o superior y Node 24. En Windows, también las herramientas de C++ de Visual Studio.

```sh
cd app
npm ci
npm run tauri dev      # abre la app
npm run package        # crea el instalador, con el comando `fragua` adentro
```

En Windows sale un instalador `.exe`. En Linux, un `.deb` y un `.AppImage`; compila en un Ubuntu 22.04 para que sirvan también en sistemas más viejos que el tuyo. Ubuntu pide antes: `build-essential pkg-config libwebkit2gtk-4.1-dev libssl-dev librsvg2-dev libayatana-appindicator3-dev xdg-utils patchelf`.

El comando: `cargo run -p fragua -- estado`.

Compilar deja varios GB en `target/` y `node_modules/`. Si el proyecto está en una carpeta que se sincroniza, como OneDrive, manda `target/` a otro lugar con la variable `CARGO_TARGET_DIR` y compila la app en una copia de `app/` fuera de ahí.

En `app`, ejecuta `npm ci` y después `npm test`. Se compila la pantalla y se ejecutan las pruebas de interfaz con jsdom y un puente de Tauri simulado. No requieren cuenta ni acceso a Colab. Para compilar la pantalla sola usa `npm run build`.

Después, en la raíz, ejecuta `cargo test --workspace`, `cargo clippy --workspace --all-targets`, `python remote/test_engine.py` y las pruebas del plugin ([cómo](PLUGINS.md#probar-sin-gráfica)). Rust necesita que la pantalla ya esté compilada.

## Probar sin gastar unidades

### Medir la carga y el chat en CPU

En Linux con Python 3.12 o superior y libgomp, usa los archivos locales que corresponden a la versión de llama.cpp y al modelo `prueba` del repositorio. La prueba comprueba ambas huellas, trabaja en un directorio temporal y solo abre el servidor en la interfaz local.

```sh
python3 dev/bench.py llama-b13801-bin-ubuntu-x64.tar.gz Qwen3-0.6B-Q8_0.gguf
```

Para comparar con una copia anterior de confianza del motor, añade `--baseline /ruta/al/engine_anterior.py`. Se alternan tres arranques por versión con los archivos ya descargados y tres preguntas por arranque. Las medianas indican segundos hasta estar listo, segundos hasta el primer texto y tokens por segundo. Se mide el motor sin la red de Colab ni la interfaz. Evita compilar o usar otros programas intensivos durante la medición.

### Archivos y fotos

El texto se saca en el equipo: `app/src/attach.tsx` lee texto y código (el comando, con `plain` en `crates/core/src/chats.rs`, que debe aceptar las mismas codificaciones), achica las fotos y abre los PDF con [pdf.js](https://github.com/mozilla/pdf.js) (Apache 2.0, versión fija). `package-lock.json` deja fuera a propósito `@napi-rs/canvas`, que pdf.js solo usa para dibujar páginas en Node. Si `npm install` lo vuelve a agregar, quítalo.

En el chat guardado, cada mensaje lleva `files` (nombre y texto) y `photos` (nombre y huella). La foto queda en `~/.fragua/photos`, con su huella como nombre. Al enviar, `engine::send_photos` pregunta a la máquina cuáles le faltan y sube solo esas.

Un modelo que ve fotos tiene `eyes` en `remote/models.json`: el archivo `mmproj` de su mismo repositorio y revisión. `gigabytes` suma los dos. Al cargar, `engine.py` prueba con una foto en blanco del tamaño máximo. Si esa parte falla, vuelve a arrancar el modelo sin ella y `sees` queda en falso.

### Simular Colab

`dev/fake-colab.mjs` imita la API de Colab y usa un Jupyter tuyo como si fuera la máquina. El programa remoto necesita Linux, así que en Windows ese Jupyter va dentro de WSL.

En Linux o WSL:

```sh
uv venv && uv pip install jupyter-server ipykernel
TBE_RUNTIME_ADDR=127.0.0.1:8790 .venv/bin/jupyter server --no-browser --port 8899 --IdentityProvider.token=devtoken --ServerApp.root_dir=/
```

En otra terminal:

```sh
node dev/fake-colab.mjs http://127.0.0.1:8899 devtoken
```

Y arranca Luntria con `FRAGUA_DEV_SERVER=http://127.0.0.1:8790` y `FRAGUA_HOME` apuntando a una carpeta vacía. Esa variable solo existe en las compilaciones de desarrollo.

`root_dir=/` importa: en Colab, Jupyter ve el disco desde su raíz, y por ahí viajan las fotos y las piezas.

Cada máquina de Colab nace con el disco limpio, y la tuya no. Antes de encender otra vez, detén los programas `engine.py` que sigan corriendo y borra `~/fragua/guard.json`: si no, el vigilante cuenta desde la vez anterior y puede apagarla al instante.

A un Linux recién instalado le puede faltar `libgomp1`, que llama.cpp necesita. Si el modelo no carga por eso, instálalo.

Pide la máquina **sin gráfica** y el modelo `prueba`. Las demás gráficas aparecen en la lista, pero detrás está tu procesador.

## Cómo conversa con la máquina

1. `POST /v1beta/runtimes` crea la máquina, y `connectionInfo` trae su dirección y una clave que dura cerca de una hora.
2. Con esa clave se abre una sesión de Jupyter en la misma dirección, y por WebSocket se le pide ejecutar código.
3. Lo primero que se instala es `remote/engine.py` con su apagado automático. Si no arranca, la máquina se borra.
4. `engine.py` descarga llama.cpp y el modelo, los verifica y los deja escuchando solo dentro de la máquina.
5. Cada mensaje del chat es una llamada a `engine.chat`, que va imprimiendo la respuesta línea a línea. Antes, `engine.fit` cuenta los tokens: si el chat no cabe, pide al modelo un resumen de lo más antiguo, lo agrega al que ya había y lo manda a la app, que lo guarda y lo devuelve en el mensaje siguiente.
6. Cada respuesta lleva un identificador. Por otra sesión de Jupyter, `engine.here` avisa cada 15 s que alguien la escucha y `engine.hush` la termina y confirma que terminó. Sin avisos por 60 s, la máquina la corta sola.
