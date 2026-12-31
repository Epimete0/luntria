<p align="center">
  <img src="docs/images/luntria.png" width="680" alt="Luntria · Una nutria astronauta sostiene la luna">
</p>

<p align="center">
  <strong>Ejecuta modelos de IA desde tu escritorio con la GPU de tu cuenta de Google Colab.</strong><br>
  Pregunta por tus archivos, analiza imágenes o convierte una foto en una pieza 3D.
</p>

<p align="center">
  <strong>Descarga estable 0.1.7</strong> · <a href="https://github.com/Epimete0/luntria/releases/download/v0.1.7/Luntria_0.1.7_x64-setup.exe">Windows x64</a> · <a href="https://github.com/Epimete0/luntria/releases/download/v0.1.7/Luntria_0.1.7_amd64.deb">Linux .deb</a> · <a href="https://github.com/Epimete0/luntria/releases/download/v0.1.7/Luntria_0.1.7_amd64.AppImage">Linux AppImage</a><br>
  <a href="README.en.md">English</a> · <a href="#qué-puedes-hacer">Ejemplos</a> · <a href="#cómo-evoluciona-luntria">Novedades</a> · <a href="#primeros-pasos">Instalación</a> · <a href="docs/USO.md">Guía de uso</a>
</p>

**Luntria es una aplicación de [código abierto](LICENSE) para Windows y Linux.** Puedes trabajar con un modelo que no cabe en tu PC. El modelo se descarga y se ejecuta en Colab. En tu equipo eliges la gráfica, revisas el gasto estimado y decides cuándo apagarla. Tus conversaciones siguen disponibles después del apagado.

**Vista previa de la nueva interfaz** · Las capturas muestran la aplicación en desarrollo con datos de demostración. La [versión estable 0.1.7](https://github.com/Epimete0/luntria/releases/tag/v0.1.7) conserva [este diseño](docs/images/chat-es.png).

[![Chat con Qwen3.5 9B que describe a Orbi y propone un texto alternativo. Arriba se ven la T4, el tiempo restante y el botón Apagar.](docs/images/preview-chat-es.png)](docs/images/preview-chat-es.png)

## Qué puedes hacer

| Si tienes… | Prueba esto en Luntria |
| --- | --- |
| Un informe en PDF con texto | Arrástralo al chat y pregunta «¿Qué decisiones se tomaron y qué tareas quedaron pendientes?». |
| Una captura de pantalla | Elige un modelo que indique **Ve fotos** y pregunta «¿Qué significa este error y qué debería revisar primero?». |
| Código y un archivo de ejemplo | Adjunta ambos y pide «Encuentra por qué se pierde la primera fila del CSV y propón una prueba». |
| Una foto de un objeto | Abre **Foto a STL**, elige la altura y genera una malla. Gírala, comprueba las medidas y revisa los avisos antes de imprimir. |

Puedes adjuntar hasta ocho archivos por mensaje. Si quieres probar otro modelo, elige uno del catálogo o busca un **GGUF compatible en Hugging Face**. Comprueba su licencia y cuánta memoria necesita. Puedes cambiar de modelo en la misma GPU si tiene memoria suficiente. Foto a STL sustituye al modelo del chat mientras usa la gráfica.

| Prepara el mensaje antes de encender | Revisa la pieza antes de imprimir |
| :---: | :---: |
| [![Inicio con Qwen3.5 9B, T4, límite de una hora y gasto estimado](docs/images/preview-gpu-es.png)](docs/images/preview-gpu-es.png) | [![Visor 3D en modo oscuro con un dinosaurio de 80 mm de alto y su volumen](docs/images/preview-stl-es.png)](docs/images/preview-stl-es.png) |

## Cómo evoluciona Luntria

**Disponible en la 0.1.7.** Puedes conversar sobre documentos y fotos, buscar chats, exportarlos en JSON y volver a leerlos sin encender Colab. Cuando una conversación se acerca al límite del modelo, Luntria resume los mensajes antiguos y conserva el historial completo en tu equipo.

**En desarrollo.** La nueva pantalla de inicio reúne el mensaje, el modelo, la gráfica y el límite de tiempo. Al pulsar el nombre del modelo puedes comparar los perfiles de rapidez, equilibrio y potencia. La barra lateral da acceso al historial de consumo y al cambio entre tema claro y oscuro.

<details>
<summary>Ver la nueva conexión a Colab y el selector de modelos</summary>

| Conecta tu cuenta sin encender una máquina | Compara modelos, memoria y licencia |
| :---: | :---: |
| [![Conexión a Google Colab en dos pasos con un cliente de escritorio](docs/images/preview-connect-es.png)](docs/images/preview-connect-es.png) | [![Perfiles de modelo, compatibilidad con fotos y búsqueda en Hugging Face](docs/images/preview-models-es.png)](docs/images/preview-models-es.png) |

</details>

### Cuánto tarda en arrancar

Con **Qwen3.5 9B y visión** medimos dos mejoras experimentales. Los instaladores de la 0.1.7 todavía usan el motor y la descarga habituales.

| Prueba real en Colab | Método habitual | Experimental | Reducción |
| --- | ---: | ---: | ---: |
| [T4 desde el encendido hasta poder conversar](https://github.com/Epimete0/luntria/blob/dca2f06e664b8b182cb8a7cf88f4bb850723eaf6/docs/MOTOR.md#comparación-en-dos-t4-reales), sin caché CUDA | 7 min 14 s | 2 min 41 s | **62,8 %** |
| [CPU para descargar y verificar el modelo y el proyector](https://github.com/Epimete0/luntria/blob/dca2f06e664b8b182cb8a7cf88f4bb850723eaf6/docs/DESCARGAS.md#comparación-con-archivos-completos-en-cpu-de-colab) | 87,67 s | 71,92 s | **18,0 %** |

El motor precompilado acortó la carga en la T4. En CPU, descargar a la vez el modelo y el archivo que le permite interpretar imágenes redujo la espera. Son ensayos distintos, con una muestra por método. Los ahorros no se suman. El objetivo de arrancar en menos de un minuto sigue abierto.

[Prueba de visión en una T4 con la 0.1.7](#prueba-en-una-t4) · [Código experimental](https://github.com/Epimete0/luntria/tree/dev/arranque-optimizado) · [Plan del proyecto](docs/PLAN.md)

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

En una sesión de Colab con la versión 0.1.7, **Qwen3.5 9B** respondió cinco preguntas con imágenes desde el comando de Windows. Reconoció un gato, situó una cuchara, contó las torres de una plataforma de lanzamiento, leyó una captura y distinguió dos fotos juntas. Describió una taza rojiza como marrón.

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

- Repetir las pruebas de arranque y descarga con más modelos y gráficas.
- Probar más de 16.384 tokens de contexto con visión.
- Ofrecer una API local compatible con OpenAI y herramientas MCP.

[Plan completo](docs/PLAN.md) · [Informar de un problema](https://github.com/Epimete0/luntria/issues)

Proyecto independiente, sin afiliación con Google. Código bajo [Apache 2.0](LICENSE). Cada modelo y componente externo conserva su propia licencia.
