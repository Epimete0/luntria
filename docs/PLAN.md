# Plan de Luntria

> Luntria se llamó Fragua durante el desarrollo inicial. Las notas históricas conservan el nombre que tenía la versión probada.

Luntria es una app abierta para usar la gráfica de **tu propia** cuenta de Google Colab: la enciendes con un botón, eliges un modelo, conversas y se apaga sola. Está pensada para quien ya paga Google AI Pro y quiere aprovechar las unidades de Colab que vienen con el plan.

## Qué la hace distinta

1. **Sin túnel público.** Habla con la máquina por la conexión que Google documenta para su API. No abre puertos, no usa Cloudflare y no necesita WSL. Por eso el mismo motor puede servir en el teléfono.
2. **Un solo permiso.** Pide únicamente Colab, y con una llave propia de cada persona. No pide Drive, correo ni el resto de Google Cloud.
3. **Apagado automático.** Si el vigilante no arranca, Luntria solicita la baja y avisa si no puede confirmarla. El control vive en la máquina, así que funciona aunque se cierre la app.
4. **Un agente de IA puede dejar todo listo.** El comando `fragua` hace lo mismo que la app y responde en JSON. Ver [`AGENTS.md`](../AGENTS.md).
5. **Español primero**, con inglés desde el inicio.

## Qué tomamos de cada proyecto

Se revisó el código el 29-12-2026. Hasta ahora no se copió código de ninguno: se tomaron ideas. El plugin de foto a STL descarga TripoSG y BiRefNet (MIT) en la máquina de Colab; tampoco son parte de este repositorio.

| Proyecto | Licencia | Conservamos la idea | No lo seguimos |
| --- | --- | --- | --- |
| [Colab Playground](https://github.com/scarletkc/colab-playground) | MIT | Apagado automático dentro de la máquina, gasto siempre visible, avisar al cerrar, plugins con manifiesto, comando para agentes | Depende del comando de Google, que en Windows exige WSL |
| [Daemon](https://github.com/SickoZack/daemon) | Apache 2.0 | Mismo programa en PC y Android, elegir modelo según la gráfica, historial propio | Túnel de Cloudflare por defecto, y permiso sobre todo Google Cloud |
| [ColabOne](https://github.com/luolongfei/ColabOne) | GPL 3.0 | Verificar cada descarga con su huella | Su licencia obligaría a publicar Fragua bajo GPL: de aquí no se copia código |

No se incluye, porque Colab lo prohíbe: juntar varias cuentas, compartir la máquina con otras personas ni fingir actividad para que no se apague.

## Estado al 30-12-2026

### Descarga de pesos y persistencia

- Se comprobaron los rangos HTTP de Qwen3.5 9B y su proyector con muestras desde el equipo. [Mediciones, fuentes y alternativas](DESCARGAS.md). Sin GPU ni Drive real en esta investigación. Los 6.884.261.664 bytes necesitarían unos 578 MB/s efectivos si se mantienen los demás tiempos del nativo. Incluso con los pesos ya disponibles, la instalación observada dejaría el arranque cerca de 99 s.
- El [experimento local](../dev/bench_weights.py) compara cuatro estrategias con archivos sintéticos y verificación SHA-256. Seis trabajadores compartidos redujeron las peticiones previstas de 290 a 208 al usar bloques mayores en el proyector. La mejora simulada fue del 58,0 % con límite por conexión y del 2,3 % con ancho de banda compartido.
- [Prueba real en CPU de Colab](DESCARGAS.md#comparación-con-archivos-completos-en-cpu-de-colab) con Qwen3.5 9B UD-Q4_K_XL y proyector F16 completos. HTTP actual tardó 87,673 s, HTTP optimizado 71,923 s y Xet 84,225 s más 2,803 s de preparación. Se comprobaron las seis huellas y el apagado. Una pasada por método, sin inferencia ni GPU. El proyector en paralelo ahorró tiempo, el GGUF solo no mejoró. Se mantiene la ruta habitual hasta repetir, medir recursos y comprobar el arranque completo. Drive real sigue pendiente.

### Arranque y entorno precompilado en desarrollo

- En la descarga Linux x64 CUDA 12.8 de llama.cpp b13801 se comprobó con `cuobjdump` que T4 y A100 disponen de PTX y carecen de binarios específicos. L4 ya tiene código nativo. El [análisis y la guía de compilación](MOTOR.md) detallan el alcance, el caso de G4 y la comparación en T4.
- Se construyó un candidato de T4 de 32,01 MiB con 174 módulos nativos `sm_75` y sin PTX. Se verificaron la huella del archivo final, la revisión del servidor y la extracción en Linux. El servidor oficial pesa 233,47 MiB. Con CUDA incluida en la descarga, el conjunto pasaría de 800,31 a 598,85 MiB. Son tamaños de archivo, sin los pesos del modelo.
- La selección del servidor usa la capacidad de cómputo y huellas incluidas en el cliente. Solo se activa el candidato local en modo de desarrollo con `FRAGUA_ENGINE_PREVIEW`. La ruta oficial conserva CPU y GPU. Se pueden evitar 594.379.598 bytes de descarga si hay tres bibliotecas de sistema idénticas, verificadas al copiarlas. Las dos T4 probadas descargaron CUDA.
- `fragua --json cargar` conserva los tiempos anteriores y añade `startup` con los intentos de instalación, obtención y extracción del motor y CUDA, preparación de cada parte del modelo y tiempo de pared del trabajador. La visión sigue incluida en la carga. No se atribuye al JIT el tiempo de carga completo.
- Se comprobó el arranque y el apagado en local con pruebas de Rust, Python y una integración con `dev/fake-colab.mjs`. Pasaron Clippy y la compilación web. Se simularon GGUF externos divididos, proyector, fallo de integridad, cancelación y regreso al servidor oficial. El vigilante dio de baja la máquina simulada al vencer el plazo original después de fallar los dos motores.
- [Comparación en dos T4 reales](MOTOR.md#comparación-en-dos-t4-reales) con Qwen3.5 9B y visión en frío. Desde encender hasta listo se midieron 434,051 s con el oficial y 161,473 s con el nativo (62,8 % menos). Ambos acertaron la suma y reconocieron la foto. Se comprobó el apagado de cada máquina. Una muestra por motor, con subida privada del candidato. Faltan repeticiones, aislar JIT y medir la distribución. El GGUF solo ya superó los 60 s en ambas pruebas.

### Luntria v0.1.7 · Instaladores para Windows y Linux

[Descargas y huellas SHA-256](https://github.com/Epimete0/luntria/releases/tag/v0.1.7). Los tres paquetes x86-64 se generaron desde la misma revisión en entornos de GitHub Actions y se publicaron sin firma de editor. El proceso manual de empaquetado está en [packages.yml](../.github/workflows/packages.yml).

- **Windows x64**. Se extrajeron el programa y el comando del instalador NSIS. Se comprobó que la aplicación abre con un perfil temporal y que `fragua --version` devuelve 0.1.7. Falta validar la actualización de una instalación previa.
- **Linux amd64**. El paquete Debian y el AppImage se generaron en Ubuntu 22.04. Se probó el catálogo y se comprobó que los dos paquetes extraídos arrancan en una pantalla virtual, sin conectar una cuenta. Queda probar una sesión completa de Colab desde un escritorio Linux.
- Se comprobaron las huellas de los tres archivos descargados desde la publicación. La prueba de visión en T4 que figura más abajo se hizo con el comando de Windows antes del cambio de nombre.

### Primera publicación de Luntria

La aplicación de escritorio adopta el nombre Luntria y el icono de Orbi. El comando sigue siendo `fragua`, la carpeta de datos es `~/.fragua` y se mantiene el identificador interno de Tauri. La publicación incluye el código fuente y la presentación en español e inglés. Los instaladores antiguos pertenecen a Fragua y quedan fuera del repositorio.

La interfaz compiló con la nueva marca. Pasaron 52 pruebas de Rust, 51 del motor, 18 del plugin y 35 de interfaz, además de Clippy. Las capturas usan datos de demostración. Las mediciones en T4 corresponden al comando 0.1.7 previo al cambio de nombre.

### Windows 0.1.7 · Archivos y fotos en el chat

- Se adjuntan texto, código, PDF y fotos con un botón, arrastrando o pegando. El comando tiene `--archivo`, para texto, JPG y PNG. [Cómo funciona por dentro](DESARROLLO.md#archivos-y-fotos).
- El PDF se lee en el equipo con pdf.js 6.5.438 (Apache 2.0). Los escaneados, los que tienen clave y los documentos de Word se rechazan con el motivo.
- Ven fotos Qwen3.5 9B, Gemma 4 12B, Qwen3.6 27B y Qwen3.6 35B, y los modelos de Hugging Face que traen su parte de visión y siguen cabiendo en la misma gráfica. Esa parte pesa entre 0,2 y 0,9 GB más.
- Al cargar se prueba una foto. Si la visión falla o no cabe en la gráfica, el modelo queda listo sin ella en vez de fallar.
- **Probado con un modelo real en el procesador** (llama.cpp b13801 y Qwen3.5 0.8B): distinguió un círculo rojo y un cuadrado azul en la misma conversación, y sacó un precio de un CSV adjunto. Con la parte de visión dañada cargó igual. Una foto grande ocupó 1.029 tokens; Fragua reserva 1.100.
- Pasan 52 pruebas de Rust, 51 del motor, 18 de foto a STL y 35 de interfaz, y Clippy con los avisos como errores.
- **Probado en la app instalada** en una carpeta temporal, con una máquina simulada: un PDF de dos páginas, un CSV de Excel y una foto arrastrada salieron bien en el mensaje, sin errores en la ventana. Desinstala sin tocar `~/.fragua`. `programa/` e `instaladores/` ya tienen la 0.1.7. En esa prueba, Linux seguía en la 0.1.0.

#### Quinta prueba real · Visión en T4, 30-12-2026

Desde el comando de Windows 0.1.7, Qwen3.5 9B respondió cinco consultas independientes con imágenes en una Tesla T4. El límite era de 20 minutos. Desde la petición de encendido hasta confirmar el apagado pasaron **7 min 54 s**. Con la tarifa estimada de 1,1–1,2 unidades por hora, son **unas 0,15–0,16 unidades**. El comando apagó una máquina y la consulta final de `estado` devolvió la lista vacía.

- El encendido tardó 9,6 s. Sin caché CUDA previa (`cold`), el motor midió 93,14 s de descarga e instalación, 327,72 s de carga con la prueba de visión y 0,31 s de preparación final. El comando mostró `ready` y `sees: true` a los 7 min 14 s del inicio.
- De 15.360 MiB de memoria de la gráfica, se usaban 7.035 MiB al quedar listo y 7.037 MiB después de las consultas. Faltan mediciones del pico durante una respuesta y del espacio que admite un contexto mayor.
- Los tiempos siguientes van desde el inicio de cada `fragua chat --archivo` hasta el primer texto y el fin del comando. Incluyen la conexión. Se usaron fotos de ejemplo de scikit-image y una captura del proyecto. Las cinco respuestas terminaron sin cortes, a 33,4–33,9 tokens por segundo.

| Imagen | Primer texto | Total | Resultado observado |
| --- | ---: | ---: | --- |
| Gato (`chelsea.png`) | 12,75 s | 13,29 s | Identificó el gato, los ojos amarillo verdosos y la nariz rosada. |
| Café (`coffee.png`) | 4,51 s | 5,16 s | Reconoció el café y situó la cuchara a la derecha. Llamó marrón a la taza rojiza. |
| Cohete (`rocket.jpg`) | 3,91 s | 4,67 s | Contó cuatro torres y reconoció que el cohete seguía en tierra. |
| Captura histórica del selector de Fragua | 4,82 s | 5,43 s | Leyó la fila seleccionada de la captura, L4, 22 GB y 1,5–1,9 unidades por hora. |
| Café y gato juntos | 4,36 s | 5,09 s | Conservó el orden y ubicó la cuchara en la primera imagen. |

Queda probar el envío desde la ventana de escritorio a una T4 real, medir la reutilización de la caché en otra máquina y comprobar si Qwen3.6 27B cabe con visión en una L4.

### Windows 0.1.6 · Que la carga funcione en una gráfica real

- **La 0.1.5 no debe usarse para conversar con una gráfica.** Al terminar de cargar exigía ver `offloaded N layers` en el registro de llama.cpp o, si faltaba, el proceso en `nvidia-smi`. Lo primero no aparece en el registro que guardamos de la T4 real, y lo segundo nunca se vio en Colab. Sin ninguna de las dos, `work()` daba la carga por fallida y la app apagaba la máquina recién encendida.
- **Ahora mira la memoria de la gráfica** (`gpu_active()` en `remote/engine.py`): debe tener ocupada al menos la mitad de lo que pesa el modelo. En la T4 se vieron 5.913 MiB con uno de 6 GB. Un modelo que quedó en el procesador se sigue rechazando. Si no se puede medir tras tres intentos, se acepta: el modelo ya respondió.
- La prueba usa el registro real de la T4; con el código de la 0.1.5 falla.
- Cuatro pruebas dependían de la velocidad del equipo. Tres de interfaz pulsaban un botón aún desactivado y una de Rust daba 0,7 s para tres reintentos. La app no tenía ese problema.
- Pasan 48 pruebas de Rust, 45 del motor, 18 de foto a STL y 30 de interfaz (dos veces, con el equipo compilando), y Clippy con los avisos como errores.
- El instalador se probó en una carpeta temporal: instala, abre, cierra y desinstala sin tocar `~/.fragua`. `programa/` y `instaladores/` ya tienen la 0.1.6. En esa prueba, Linux seguía en la 0.1.0.
- La comprobación de memoria funcionó en la T4 real con la 0.1.7. La prueba figura arriba.

### Windows 0.1.5 · Apagado, consumo y rendimiento

- [Resultados de la revisión, mediciones y asuntos pendientes](RESULTADOS-0.1.5.md). La máquina conserva el plazo original desde la solicitud, se comprueba su baja y el estado sin confirmar bloquea nuevos arranques. Se verificaron fallos de conexión, límites perdidos, arranques simultáneos, vigilancia y sustitución de trabajos con servicios simulados.
- El historial resumido viaja por tramos. Se aprovechan los archivos de modelo verificados, se conserva la caché automática de CUDA y Drive sigue siendo opcional y desactivado de inicio. En la última prueba local de CPU, con modelo pequeño ya descargado, el arranque pasó de 2,38 a 2,15 s. La espera mediana hasta el primer texto apenas varió y la del primer mensaje aumentó.
- Pasaron 48 pruebas de Rust, 45 del motor, 18 de Foto a STL y 29 de interfaz. Pasaron Clippy con avisos tratados como errores y la compilación de producción de la interfaz. Los ejemplos de STL también se comprobaron con el analizador de Anycubic.
- No se consumieron unidades ni se probaron Google, GPU o Drive reales en esta revisión. Las mediciones en T4 descritas bajo versiones anteriores siguen siendo históricas.

### Revisión local de la 0.1.4

La [revisión completa](REVISION-0.1.4.md) distingue los cambios recientes, las pruebas anteriores en T4 y los problemas pendientes. El código, el ejecutable portátil y el comando de Windows indican 0.1.4. Pasaron 31 pruebas de Rust, 35 del motor, 14 de Foto a STL y 13 de interfaz, además de Clippy y la compilación de producción.

- Con servicios simulados se reprodujeron tres situaciones que requieren corrección. El estado mostró una cuenta atrás con el vigilante detenido, la ventana dio por apagada una máquina tras un error del canal y el comando anunció una baja antes de completarse el borrado simulado.
- El comando se recuperó de dos errores 502, pero aceptó como listo otro modelo. La ventana apagó una máquina nueva al perder la primera respuesta de estado después de pedir una carga. El resumen puede perder la parte más reciente cuando se reduce mucho el contexto.
- Las dos piezas de ejemplo tienen dos caras por arista. El verificador final también aceptó un caso sintético con cuatro caras en una arista. Queda pendiente reforzarlo.
- Son resultados de diagnóstico. No se modificó el comportamiento de la aplicación ni se probó con una cuenta real. Los tiempos de T4 indicados más adelante corresponden a ensayos previos.

### Windows 0.1.4 · Dos fallas vistas en la cuarta prueba real

- **El segundo resumen ya no recorta el primero.** `summarize()` en `remote/engine.py` resume solo lo nuevo, hasta 300 palabras por parte, y lo agrega. Lo ya resumido queda igual. Solo cuando todo pasa de un octavo de la memoria del modelo (o de 2.048 tokens) lo reescribe más corto. La forma de agregar se midió en la T4 antes de escribirla aquí: conservó 15 y 17 de 18 datos, los mismos que tras el primer resumen. **No se ha medido** cuántos se pierden al acortar.
- **`fragua cargar` y `fragua usar` ya no se rinden por un silencio.** Siguen preguntando cada 5 s hasta por 3 minutos (`status_in_course()` en `crates/core`), y avisan una vez con «La máquina no responde…», o `{"retrying": …}` en JSON. Si Google dice que la máquina ya no existe, terminan de inmediato. Si pasan los 3 minutos, el error recuerda que puede seguir gastando.
- Se probó el comando completo contra una máquina falsa: muda 24 s y luego dos errores 502 a mitad de la carga. Avisó una vez y llegó a «listo». Cuando la máquina se apagó durante la carga, terminó con `machine_gone` a los pocos segundos. **Falta verlo en una T4 real.**
- Pasan 31 pruebas de Rust, 35 del motor, 14 de foto a STL y 13 de interfaz, y Clippy con los avisos como errores.
- El instalador `Fragua_0.1.4_x64-setup.exe` se instaló y se desinstaló sin dejar restos ni tocar `~/.fragua`. Sigue sin firma. La copia portátil de `programa/` y su comando también son la 0.1.4: abrió, mostró la pantalla inicial y se cerró con la X. En ese momento los paquetes de Linux seguían en 0.1.0.

### Windows 0.1.3 · Carga de modelos y respuesta

- El motor obtiene el programa y las bibliotecas CUDA en paralelo. Para archivos grandes de Hugging Face puede descargar tres bloques de 8 MiB a la vez. Escribe en orden, verifica SHA-256 y retoma la descarga normal si el servidor no acepta los intervalos. Pedir otra vez el mismo modelo no interrumpe una carga en curso ni reinicia un servidor sano.
- Se suprimió la prueba sintética de arranque de [llama.cpp b13801](https://github.com/ggml-org/llama.cpp/blob/b13801/tools/server/README.md). Se conserva una respuesta de prueba antes de declarar el modelo listo. En CPU basta un saludo corto. En GPU se mantiene un lote mayor para preparar las operaciones que se usarán al conversar.
- La app intenta guardar las [instrucciones compiladas por CUDA](https://docs.nvidia.com/cuda/cuda-programming-guide/05-appendices/environment-variables.html) en `~/.fragua/cuda` mientras sigue abierta. Comprueba la compatibilidad por gráfica, arquitectura, controlador y archivos del motor. La copia va en segundo plano, con huella y límites de tamaño. Una transferencia incompleta no bloquea la carga. El comando puede terminar antes de recibir la caché.
- La máquina conserva los GGUF mientras tiene espacio. Drive es opcional por carga y debe estar montado de antemano en la máquina. La copia se verifica antes de usarla y se guarda después de que el modelo responde. Se probó con una carpeta temporal, incluidos archivos dañados. Falta medir con Drive real.
- La sesión de chat se prepara durante la carga y se reutiliza entre mensajes. Al continuar un chat ya resumido se evita volver a contar el historial completo si se mantiene el prefijo y el mismo límite. La interfaz reutiliza mensajes ya dibujados y agrupa los fragmentos de texto que llegan entre dos actualizaciones de pantalla.
- La app muestra los tiempos de descarga e instalación, carga y preparación al abrir un chat vacío. Después de una respuesta distingue la espera hasta el primer texto de los tokens por segundo que informa el modelo.
- Pasaron 30 pruebas de Rust, 34 del motor, 14 de foto a STL y 13 de interfaz. También pasaron Clippy con avisos tratados como errores y la compilación de producción. El simulador recorrió encendido, carga, respuesta y apagado. La consulta final devolvió cero máquinas.
- Se abrió la copia portátil de Windows y se verificaron el selector de modelo, la opción de Drive y el estado apagado. Se generó el instalador x64 sin firma. En ese momento los paquetes de Linux seguían en 0.1.0.

**Medición local con Qwen3 0.6B Q8_0 y llama.cpp b13801.** Se usó [la prueba de CPU](DESARROLLO.md#medir-la-carga-y-el-chat-en-cpu) en Ubuntu sobre WSL, con el modelo ya descargado. Se alternaron tres arranques de cada versión, con tres mensajes por arranque y un máximo de 48 tokens por respuesta.

| Mediana del motor | 0.1.2 | 0.1.3 |
| --- | ---: | ---: |
| Hasta estar listo | 3,60 s | 1,79 s |
| Primer texto del primer mensaje de cada arranque | 0,44 s | 0,24 s |
| Primer texto de los nueve mensajes | 0,68 s | 0,74 s |
| Tokens por segundo | 11,13 | 13,77 |

La carga bajó aproximadamente a la mitad. El tiempo al primer texto del conjunto empeoró ligeramente. Las velocidades variaron mucho entre rondas, por lo que todavía no se puede afirmar una mejora estable de generación. Una ronda anterior al ajuste del saludo de CPU dio 19,27 y 19,01 tokens por segundo. Estas mediciones excluyen Jupyter, la descarga y la interfaz. No permiten predecir la mejora en la T4.

**Windows 0.1.2: conversaciones largas**

- Antes de cada mensaje, la máquina cuenta con exactitud cuánto ocupa el chat (`fit()` en `remote/engine.py`). Si pasa de tres cuartos de la memoria del modelo, o de la mitad cuando razona, el propio modelo resume la parte más antigua. Los últimos mensajes van palabra por palabra.
- El chat completo sigue guardado en el equipo. El resumen se guarda aparte, en el mismo archivo, y se reutiliza en los mensajes siguientes. La app marca hasta dónde llega y permite leerlo. Si después se carga un modelo con más memoria y todo cabe, vuelve a leer el chat entero.
- Un mensaje que no cabe por sí solo se rechaza al momento, con un aviso claro. Si la memoria se llena a mitad de una respuesta, también se avisa.
- Una respuesta cortada por un error ya no crea un chat duplicado al seguir conversando. Si una herramienta falla en una máquina recién encendida, el motivo se dice en palabras y no con un código interno.
- Pasaron 27 pruebas de Rust, 27 del motor remoto, 14 de foto a STL y 11 de interfaz, además de Clippy.
- Se probó en un procesador, con llama.cpp `b13801` y Qwen3 0.6B de verdad: contar, resumir, seguir conversando con el resumen, detener mientras resume y rechazar lo que no cabe. Así se vio que las instrucciones deben ir **después** del chat, en tercera persona y sin secciones vacías: de otro modo, el modelo obedecía una frase del chat o copiaba las marcas en vez de resumir.
- Ese modelo es diminuto y su resumen pierde detalles: guardó entre 4 y 7 de 10 datos, y olvidó la fecha de entrega las tres veces. Con Qwen3.5 9B conserva bastante más: ver la cuarta prueba real.
- El instalador de Windows se instaló, respondió con su versión y se desinstaló sin dejar restos ni tocar `~/.fragua`. La copia portátil de `programa/` también es la 0.1.2: abrió, mostró un chat resumido de ejemplo y se cerró con la X.

**Windows 0.1.1**. Se abrió la versión portátil y reconoció la sesión existente. Mostró las gráficas disponibles, los modelos y el gasto aproximado con la máquina apagada. Se generó el instalador x64, sin firmar. En ese momento los paquetes de Linux seguían en 0.1.0.

Pasaron 25 pruebas de Rust, 21 del motor remoto, 14 de foto a STL y 8 de interfaz. Clippy y la compilación de la interfaz también pasaron. Las pruebas de encendido y chat de esta versión se hicieron con simuladores.

- La app y el comando verifican las máquinas activas antes de pedir otra. Si la consulta falla o llega dañada, se cancela el arranque. Dos arranques simultáneos en el mismo proceso solo crean una máquina. Una máquina de otro cuaderno se muestra como aviso y queda fuera del apagado de Fragua.
- Si la app enciende para un trabajo y este falla al arrancar, solicita apagar esa máquina. Si el apagado no se confirma, avisa del posible gasto. Al cambiar de modelo en una máquina ya encendida, un fallo de carga la deja disponible para reintentar.
- Se puede cambiar de modelo, leer chats sin sesión y sustituir el archivo de acceso antes de conectar. La interfaz comprueba el tipo y el tamaño de la foto antes de pedir una máquina.
- El motor reintenta la preparación con un saludo breve si el servidor rechaza el mensaje por falta de contexto. También detecta respuestas que se cortan antes de la señal de fin. Se probaron ambos casos con respuestas simuladas. Queda pendiente repetir con el modelo de 128 tokens.
- Con `dev/fake-colab.mjs` y un Jupyter simulado, el comando de desarrollo consultó el estado, encendió sin gráfica, cargó `prueba`, recibió una respuesta simulada y apagó. La consulta final devolvió cero máquinas. Esta prueba no mide la velocidad de un modelo real.

**Probado** en Windows, contra un Colab simulado con un Jupyter real en Linux y un modelo chico corriendo en el procesador:

- Encender, cargar el modelo, conversar, detener una respuesta a la mitad, apagar y retomar un chat guardado, desde la app y desde el comando.
- Apagar a mitad de una respuesta, y una respuesta de más de un minuto sin que se corte.
- El aviso al cerrar con la máquina encendida, y que «Apagar y cerrar» la apaga.
- El vigilante real: con un límite corto pidió el apagado al cumplirse, no antes. Si pierde sus datos, también apaga.
- La versión final compilada abre en Windows y muestra la primera pantalla, en español e inglés. El resto del recorrido se hizo con la versión de desarrollo.
- La descarga se retoma tras un corte y rechaza un archivo alterado.
- Si Fragua se interrumpe al encender, en la siguiente consulta comprueba si falta el programa remoto o la cuenta atrás. En ambos casos intenta reponer el vigilante. Si la reparación falla, pide apagar esa máquina. Las pruebas locales comprobaron que se borró la máquina de Fragua y se conservó la de otro cuaderno.

**Probado en un Colab real** el 29-12-2026, con una T4 durante 18 minutos (≈ 0,33 unidades según las tarifas de `spend.rs`; Google no entrega el gasto exacto):

| Qué | Resultado |
| --- | --- |
| Encender la T4 | 9 s, con su apagado automático contando |
| Primera carga (llama.cpp y Qwen3 0.6B) | 2 min |
| Descargar y cargar Qwen3.5 9B (6 GB) | 3 min 40 s |
| Volver a cargarlo en la misma máquina | 10 s |
| Velocidad en la T4 | 140 tokens/s el de 0.6B, 20 tokens/s el de 9B |
| Memoria de la gráfica con el de 9B | 5,9 de 15 GB |
| La app ya compilada | Reconoce la máquina encendida, muestra el gasto y envía mensajes. No se esperó una respuesta completa en ella; sí en el comando |
| Vigilante real | Se le adelantó la hora límite y apagó la máquina solo, en unos 20 s |

**Segunda prueba real**, el mismo día y también en una T4, para repetir las siete fallas de la primera ya corregidas. Se usó Qwen3.5 9B y la versión final compilada, desde el comando y desde la app. Duró 14 minutos (≈ 0,27 unidades según `spend.rs`), y Google confirmó que la máquina quedó borrada:

| Falla de la primera prueba | Causa | Qué se corrigió | En la T4 |
| --- | --- | --- | --- |
| «Detener» no detenía el modelo | La orden iba sin `Content-Length` y Google responde 411. El programa no miraba la respuesta | Va con su largo, y la máquina confirma que paró. Si no confirma, se avisa | El modelo para en 0,1 a 0,3 s, también mientras razona. La app lo confirma en 0,9 s |
| Decía «listo» antes de tiempo: 118 s de espera en el primer mensaje | La gráfica compila sus instrucciones con el primer mensaje | La carga incluye un mensaje corto y muestra «Preparando la gráfica…» | Primer mensaje en 3,3 s |
| Qwen3.5 razonaba demasiado: 210 s por una frase | Razonar viene activado en el modelo | «Razonar antes de responder», apagado por defecto. En el comando, `--razonar`. gpt-oss no permite apagarlo: usa el nivel bajo | Una frase en 3,4 a 4,1 s |
| Al cortarse el programa, el modelo seguía escribiendo | La máquina no sabía si alguien escuchaba | Fragua da señales cada 15 s mientras hay una respuesta. Sin señales por 60 s, la máquina la corta | Quedó libre 50 s después de matar el programa |
| La app tardaba casi 2 min en notar el apagado | Esperaba a que fallara la conexión con la máquina | Si no responde en 4 s, pregunta a Google | Lo notó unos 41 s después, mejor que antes pero no los 11 s del simulador |
| La ventana no se pudo cerrar | Se reproduce si otro programa cierra una ventana interna de Tauri. Lo más probable es que lo hiciera la herramienta de prueba. Con la X no pasa | Si la ventana no obedece, el programa termina igual | Cerró bien con la X, justo después de que la máquina se apagó sola |
| Llave en otro formato y errores en inglés | Solo se aceptaba el archivo de Google Cloud | También sirve el formato corto (`client_id` y `client_secret`). Los errores del comando están en español; en JSON siguen los códigos | No depende de la máquina: se probó sin ella |

La espera no desapareció, solo se movió a la carga. Desde «Cargar modelo» hasta «Listo» pasaron 6 min 40 s: 1 min 35 s de descargas, 2 min 40 s cargando y 2 min 20 s preparando. En esas dos últimas etapas la gráfica compila (deja al menos 160 MB en `~/.nv`), así que guardar esa carpeta entre máquinas podría ahorrar varios minutos. No se probó.

**El apagado por inactividad funciona en Colab:** con un límite de 5 minutos, la máquina se borró sola a los 5 minutos del último uso.

**Tercera prueba real,** el mismo día, con una T4 durante 19 minutos (≈ 0,38 unidades según `spend.rs`), para el plugin de foto a STL. Google confirmó que la máquina quedó borrada.

| Paso | Tiempo |
| --- | --- |
| Encender | 13 s |
| Descargar 8 GB e instalar, solo la primera vez en cada máquina | 2 min 18 s |
| Recortar el objeto | 8 s, y 23 s la primera vez |
| Abrir TripoSG | 35 s |
| Dar forma | 40 s |
| Sacar la superficie | 1 min a 1 min 15 s |
| Cerrar, asentar y medir la pieza | 20 s |
| **De la foto al STL guardado, con todo ya descargado** | **3 min** |

- Se hicieron dos piezas: una taza con su plato, de una foto real tomada desde arriba (con el comando), y un dinosaurio, de una imagen de ejemplo de TripoSG (con la app). Usaron hasta 6,4 GB de la gráfica.
- **Falló dos veces en la T4 antes de resultar,** y otras dos fallas se encontraron antes, sin gastar. Casi todas vienen de que TripoSG y BiRefNet se hicieron para bibliotecas más antiguas que las de Colab. Lo resuelven `segment()`, `adapt()` y `shape()` en `program.py`, y `test_shape.py` avisa sin gastar si TripoSG vuelve a fallar por eso.
- La taza salió inclinada, como la vio la cámara. Desde entonces el plugin asienta la pieza sobre su cara más plana. Eso se comprobó con la taza ya hecha y con formas inventadas. En la T4 solo corrió con el dinosaurio, que ya venía derecho y quedó igual.
- Las dos mallas se revisaron además con otra biblioteca (trimesh). En la taza encontró 2 aristas compartidas por dos paredes; se corrigió. **Todavía no se imprimió ninguna.**

**Cualquier modelo de Hugging Face,** probado en el simulador contra el Hugging Face real: buscar, elegir la versión que cabe, cargar y conversar, desde la app y el comando; también uno que pide aceptar condiciones y uno que no existe. Uno repartido en tres archivos se descargó y respondió, aunque Fragua lo dio por fallido: ese modelo de juguete admite 128 tokens y el mensaje de preparación usa más. En una gráfica real todavía no se probó con un modelo fuera de la lista.

**Instaladores:** el de Windows (5,8 MB) se instaló, abrió y desinstaló en Windows 11 sin dejar restos ni tocar `~/.fragua`. El `.deb` (11 MB) y el `.AppImage` (88 MB) abrieron en un Ubuntu 24.04 recién creado en Docker, y el `.deb` se desinstaló bien. En Linux solo se llegó a la primera pantalla, sin conectar una cuenta. Ninguno está firmado.

**Correcciones de la segunda prueba, verificadas en local**

1. **Detección del apagado.** Mientras Jupyter guarda silencio, el motor vuelve a consultar a Colab cada 4 s. En el simulador, la primera consulta todavía encontró la máquina y la segunda confirmó el apagado antes de 11 s. El código anterior superó ese límite. Falta volver a medir los 41 s de la T4.
2. **Tiempo de carga.** La app muestra durante la carga y la preparación que ambas tardaron juntas unos 5 minutos con Qwen3.5 9B en una T4, aparte de la descarga. El comando también avisa que pueden ser varios minutos. Esa medición es anterior a la versión 0.1.3.
3. **Detener mientras razona.** Si todavía no hay respuesta, la pregunta vuelve al cuadro de texto junto con lo que se haya escrito mientras tanto. Si ya hay texto de respuesta, se guarda la parte recibida. Se comprobó el historial con pruebas del motor y el reenvío de una pregunta editada con React y Tauri simulado. También se comprobaron los avisos en ambos idiomas con esa simulación.

**Cuarta prueba real,** el mismo día, con una T4 durante 18 minutos (≈ 0,36 unidades según `spend.rs`), para medir la primera carga y los chats largos con Qwen3.5 9B y la 0.1.2. Google confirmó que la máquina quedó borrada; se apagó desde el aviso de la app.

*Primera carga:* 6 min 30 s desde el encendido hasta «Listo».

| Etapa | Tiempo |
| --- | --- |
| Encender | 13 s |
| Descargar llama.cpp y el modelo | 1 min 25 s |
| Cargar y preparar | 4 min 47 s; de ellos, unos 4 min 20 s son la gráfica compilando en un solo núcleo |
| **Cargar y preparar con lo compilado repuesto** | **31 s**, más 2 s de reponerlo |

- **La causa:** el llama.cpp publicado trae código listo para L4 (`sm_89`) y G4 (`sm_120`), pero no para T4 (`sm_75`) ni A100 (`sm_80`). En esas dos, la gráfica lo compila al cargar.
- Lo compilado queda en `~/.nv`: 174 MB, que con `xz -3` bajan a 15 MB en 20 s (con `pigz`, 29 MB en 8 s).
- Se borró y se repuso en la **misma** máquina. Falta comprobar que sirva en otra; depende de la versión del controlador, que era la 580.82.07.
- La otra salida es publicar una versión propia de llama.cpp con código para `sm_75` y `sm_80`.

*Chats largos:* un chat de 13.900 tokens, en una memoria de 16.384, con 18 datos que recordar. Después se alargó hasta forzar un segundo resumen.

| | Primer resumen | Segundo resumen |
| --- | --- | --- |
| Como está en la 0.1.2 (dos vueltas) | 14 y 15 datos, en 53 y 64 s | **11 y 13**, en 43 s |
| Resumir solo lo nuevo y agregarlo (dos vueltas) | 15 y 17 datos, en 47 y 44 s | **15 y 17**, en 41 y 37 s |

- Siempre recordó la fecha corregida y no la antigua. En la app, el recorrido completo tardó 74 s con el aviso «resumiendo» a la vista, y 8 de sus 10 respuestas fueron correctas.
- **Corregido en la 0.1.4:** el resumen anterior ya no se reescribe. A veces el resumen incluye la propia orden de resumir, como si la hubiera pedido la persona; no afecta los datos.
- **Corregida en la 0.1.4:** `fragua cargar` se rindió a los 151 s con `timeout: the machine is silent`, mientras la máquina seguía cargando y terminó bien. En `follow()`, una sola consulta sin respuesta cortaba la espera. Coincidió con un error 502 de Google.

**Sin probar todavía:**

- Las gráficas L4, A100 y G4, y los modelos `gemma-4-12b`, `gpt-oss-20b`, `qwen3.6-27b` y `qwen3.6-35b`.
- La app en un Linux con escritorio de verdad, conectada a una cuenta. En Android no se ha empezado.
- Imprimir una pieza hecha con el plugin.

## Fases

### 1. Encender, conversar y apagar
- [x] Motor: sesión con Google, encender, apagar y conversar
- [x] Apagado automático por inactividad y por tiempo máximo
- [x] Comando `fragua` con respuestas en JSON
- [x] App de escritorio con historial guardado en el equipo
- [x] Prueba en un Colab real (T4), midiendo arranque, velocidad y gasto
- [x] Corregir las fallas de esa prueba
- [x] Repetir la prueba en un Colab real
- [x] Corregir los tres detalles de la segunda prueba y comprobarlos en local
- [x] Instalador para Windows y paquete para Linux

### 2. Que sirva para el día a día
- [x] Acortar la carga en CPU y comprobar en local el intercambio de la caché de compilación
- [x] Medir con una T4 y Qwen3.5 9B la carga inicial sin caché y el primer texto con fotos desde el comando
- [x] Medir la reutilización de la caché CUDA en otra T4
- [x] Comparar el servidor oficial y el nativo en dos T4 nuevas con caché fría, texto y visión
- [x] Comparar en CPU la descarga HTTP actual, la optimizada y Xet con SHA-256 y proyector
- [x] Cualquier modelo GGUF de Hugging Face, además de la lista
- [x] Guardar modelos en una carpeta de Drive ya montada cuando se solicita y comprobar las huellas en local
- [ ] Comparar Drive real con la descarga directa y evaluar el montaje desde la app con permiso aparte
- [x] Conversaciones largas: resumir cuando no caben
- [x] Adjuntar texto, código, PDF y fotos en el chat
- [ ] Probar fotos desde la ventana en una T4 y medir cuánto contexto admite Qwen3.5 9B con visión por encima de los 16.384 tokens actuales
- [ ] Usar Gemini u otro proveedor con tu clave cuando la máquina esté apagada
- [ ] Dirección local compatible con OpenAI, para usar el modelo desde otros programas del mismo equipo

### 3. Plugins
- [x] Formato: un manifiesto y un programa que corre solo en la máquina de Colab ([cómo hacer uno](PLUGINS.md))
- [x] Primer plugin: **foto a STL listo para imprimir**, con malla cerrada, escala y revisión
- [ ] Imprimir una pieza y ajustar lo que haga falta
- [ ] Segundo: imágenes; tercero: renders de Blender

### 4. Tu equipo y tus herramientas
- [ ] Leer archivos de una carpeta elegida; escribir solo con permiso en cada cambio
- [ ] Herramientas MCP

### 5. Teléfono
- [ ] App de Android con el mismo motor (pospuesta por decisión del dueño el 29-12-2026)
- [ ] Historial compartido entre equipos

### 6. Publicar
- [x] Elegir el nombre Luntria y comprobar el nombre del repositorio en GitHub
- [ ] Guía con imágenes para conseguir la llave de Google
- [x] Publicar el código fuente en [GitHub](https://github.com/Epimete0/luntria)
- [x] Generar instaladores en Windows y Linux y probar el arranque en Linux desde GitHub Actions
- [ ] Automatizar la batería completa de pruebas en Windows y Linux

## Riesgos abiertos

- **Reglas de Colab.** Las [restricciones de Google](https://research.google.com/colaboratory/faq.html) incluyen condiciones adicionales para las sesiones gratuitas sin saldo positivo. Revisa las condiciones aplicables antes de pedir una máquina.
- **La llave propia es un trámite.** Cada persona crea la suya en Google Cloud. Una llave común exigiría verificar la app ante Google; sin eso hay un tope de 100 personas.
- **Un hueco de pocos segundos al encender.** Si el equipo se apaga justo antes de poner el vigilante y nadie vuelve a abrir Fragua, esa máquina queda encendida hasta que Colab la corte.
- **El gasto es aproximado.** Google no publica las tarifas ni entrega el saldo por su API. El 30-12-2026 se probó leer el saldo como lo hacen los programas oficiales de Google, sin encender nada: con el permiso que pide Fragua, `colab.research.google.com/tun/m/ccu-info` responde 401 y `colab.pa.googleapis.com/v1/user-info` responde 403 porque es una API privada. El código oficial dice que la primera exige además `userinfo.email`; con ese permiso no se ha probado. El dueño decidió ese día no pedirlo: Fragua sigue solo con el permiso de Colab y el gasto aproximado.
- **Protección de credenciales.** En Windows, DPAPI protege las credenciales al guardarlas desde la 0.1.5. En Linux se usan permisos de archivo restringidos. La integración con el llavero de Linux sigue pendiente.
