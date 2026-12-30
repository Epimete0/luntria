<p align="center">
  <img src="docs/images/luntria.png" width="100%" alt="Luntria · Una nutria astronauta sostiene la luna">
</p>

<p align="center">
  <strong>Usa la GPU de tu cuenta de Google Colab desde el escritorio.</strong><br>
  Conversa con modelos abiertos, analiza fotos y convierte objetos en piezas 3D.
</p>

<p align="center">
  <a href="https://github.com/Epimete0/luntria/releases/download/v0.1.7/Luntria_0.1.7_x64-setup.exe">Windows x64</a> · <a href="https://github.com/Epimete0/luntria/releases/download/v0.1.7/Luntria_0.1.7_amd64.deb">Linux .deb</a> · <a href="https://github.com/Epimete0/luntria/releases/download/v0.1.7/Luntria_0.1.7_amd64.AppImage">Linux AppImage</a><br>
  <a href="README.en.md">English</a> · <a href="#primeros-pasos">Descargar</a> · <a href="#prueba-en-una-t4">Prueba en una T4</a> · <a href="docs/USO.md">Guía de uso</a> · <a href="docs/PLAN.md">Plan</a>
</p>

<p align="center">
  <img alt="Versión 0.1.7" src="https://img.shields.io/badge/versi%C3%B3n-0.1.7-146963">
  <img alt="Windows y Linux" src="https://img.shields.io/badge/escritorio-Windows%20%7C%20Linux-1f4768">
  <img alt="Prueba real con Tesla T4" src="https://img.shields.io/badge/Colab-Tesla%20T4-e59a36">
  <a href="LICENSE"><img alt="Licencia Apache 2.0" src="https://img.shields.io/badge/licencia-Apache%202.0-33455d"></a>
</p>

Elige una gráfica, un modelo y un límite de tiempo. Luntria prepara la máquina, muestra el gasto estimado y programa el apagado en la propia máquina. Puedes volver a leer tus chats cuando la GPU esté apagada.

![Chat de Luntria con una imagen adjunta, un ejemplo de texto alternativo y el tiempo de sesión restante](docs/images/chat-es.png)

*Capturas de la interfaz con datos de demostración. Las mediciones de Colab se detallan más abajo.*

## Qué puedes hacer

- **Conversar con tus archivos.** Arrastra fotos, código, CSV o PDF con texto. Admite hasta ocho adjuntos por mensaje. Para las fotos, elige un modelo que indique «Ve fotos».
- **Cambiar de modelo sin cambiar de GPU.** Prueba Qwen3.5 9B en una T4 o busca un GGUF en Hugging Face. Revisa la memoria estimada y la licencia antes de cargarlo.
- **Seguir un chat largo.** El modelo resume los mensajes antiguos cuando se acerca al límite de contexto. El historial completo se conserva en tu equipo.
- **Preparar una pieza 3D.** El plugin Foto a STL usa la GPU en lugar del modelo de chat. Elige el alto de la pieza, revisa la malla y comprueba los avisos antes de imprimir.

| Elige la gráfica y limita el tiempo | Gira la pieza y revisa sus medidas |
| :---: | :---: |
| [![Selector de gráfica y modelo con estimación de gasto](docs/images/gpu-es.png)](docs/images/gpu-es.png) | [![Visor 3D con un dinosaurio de 80 mm de alto](docs/images/stl-es.png)](docs/images/stl-es.png) |

## Primeros pasos

Descarga **un archivo para tu sistema**. Los tres paquetes son para procesadores x86-64.

| Sistema | Descarga directa | Instalación |
| --- | --- | --- |
| Windows | [Instalador .exe](https://github.com/Epimete0/luntria/releases/download/v0.1.7/Luntria_0.1.7_x64-setup.exe) | Ejecuta el instalador. Funciona sin WSL. |
| Ubuntu y derivados compatibles | [Paquete .deb](https://github.com/Epimete0/luntria/releases/download/v0.1.7/Luntria_0.1.7_amd64.deb) | Ejecuta `sudo apt install ./Luntria_0.1.7_amd64.deb` en la carpeta de descarga. |
| Linux | [AppImage](https://github.com/Epimete0/luntria/releases/download/v0.1.7/Luntria_0.1.7_amd64.AppImage) | Usa `chmod +x Luntria_0.1.7_amd64.AppImage` y después `./Luntria_0.1.7_amd64.AppImage`. |

Los paquetes se distribuyen sin firma de editor. Puedes comprobar la [huella SHA-256](https://github.com/Epimete0/luntria/releases/download/v0.1.7/SHA256SUMS.txt) con `Get-FileHash` en PowerShell o `sha256sum` en Linux. [Notas de la versión 0.1.7](https://github.com/Epimete0/luntria/releases/tag/v0.1.7).

<details>
<summary>Compilar desde el código fuente</summary>

Necesitas Rust 1.95 o superior, Node.js 24 y los [requisitos de Tauri 2](https://v2.tauri.app/es/start/prerequisites/) para tu sistema.

```sh
git clone https://github.com/Epimete0/luntria.git
cd luntria/app
npm ci
npm run tauri dev
```

</details>

### Conecta tu cuenta una vez

1. Crea un proyecto en Google Cloud y activa la [API de Google Colab](https://console.cloud.google.com/apis/library/colaboratory.googleapis.com).
2. Configura [Google Auth Platform](https://console.cloud.google.com/auth/overview) para uso personal y crea un [cliente OAuth de escritorio](https://console.cloud.google.com/auth/clients).
3. Descarga el JSON, ábrelo desde Luntria y acepta tú mismo el permiso en el navegador. Mantén ese archivo fuera del repositorio.

### Enciende y apaga tu primera máquina

Selecciona la T4 si está disponible, elige Qwen3.5 9B y revisa la estimación antes de encender. Espera a que termine la carga. Cuando acabes, pulsa **Apagar** y espera la confirmación.

> [!IMPORTANT]
> Una máquina encendida puede consumir unidades incluso mientras espera. Cerrar la ventana no equivale a apagarla. Luntria programa el apagado tras 20 minutos de inactividad o al llegar al límite elegido. Si el estado queda sin confirmar, compruébalo en [Colab](https://colab.research.google.com/). El saldo y los cargos reales los determina Google. Consulta las [restricciones de uso y disponibilidad](https://research.google.com/colaboratory/faq.html), especialmente si no tienes saldo positivo.

## Prueba en una T4

En una sesión real de Colab, **Qwen3.5 9B** respondió cinco preguntas con imágenes desde el comando de Windows. Reconoció un gato, situó una cuchara, contó las torres de una plataforma de lanzamiento, leyó una captura y distinguió dos fotos juntas. Describió una taza rojiza como marrón.

| Medición | Resultado |
| --- | ---: |
| Del encendido al modelo listo, sin caché CUDA | 7 min 14 s |
| Primera consulta con foto, hasta terminar | 13,29 s |
| Cuatro consultas siguientes, cada una | 4,67–5,43 s |
| Generación de texto | 33,4–33,9 tokens/s |
| Memoria de GPU tras las consultas | 7.037 de 15.360 MiB |
| Sesión completa, con apagado confirmado | 7 min 54 s |
| Consumo estimado de la sesión | 0,15–0,16 unidades |

Una sola sesión orienta sobre los tiempos posibles. Falta repetir el envío de fotos desde la ventana a una T4 real. [Método, resultados y límites](docs/PLAN.md#estado-al-30-12-2026).

## Terminal y automatización

El comando conserva su nombre anterior, `fragua`, para que sigan funcionando los scripts existentes. Desde la raíz del repositorio puedes consultar el catálogo sin encender una máquina.

```sh
cargo run --locked -p fragua -- --json modelos
cargo run --locked -p fragua -- --json estado
```

Con una máquina ya encendida y un modelo con visión cargado, usa `fragua chat "¿Qué ves?" --archivo foto.jpg`. Las consultas con PDF requieren la ventana. [Referencia del comando](AGENTS.md) · [Compilar y probar sin gastar](docs/DESARROLLO.md) · [Crear plugins](docs/PLUGINS.md).

## Dónde quedan tus datos

Luntria pide solo el permiso de Colab y se comunica con la máquina sin un túnel público. Extrae el texto de los PDF en el equipo y transmite al modelo el contexto y los adjuntos necesarios. Los chats y las fotos se guardan en `~/.fragua`. Los chats, borradores y exportaciones son legibles para quien tenga acceso a esos archivos. En Windows las credenciales se protegen con DPAPI al guardarlas.

## Próximos pasos

- Medir cuánto se ahorra al reutilizar la caché CUDA en otra T4.
- Probar más de 16.384 tokens de contexto con visión.
- Ofrecer una API local compatible con OpenAI y herramientas MCP.

[Plan completo](docs/PLAN.md) · [Informar de un problema](https://github.com/Epimete0/luntria/issues)

Proyecto independiente, sin afiliación con Google. Código bajo [Apache 2.0](LICENSE). Cada modelo y componente externo conserva su propia licencia.
